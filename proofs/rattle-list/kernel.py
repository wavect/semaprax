"""Explicit pinned Lean capability, proof-module policy, documents and certificates.

Lean is invoked only through an absolute executable path supplied by the
caller. The report parser mirrors `src/proof_export/kernel_report.rs`: it starts
from refusal and accepts only one standard-axiom `#print axioms` line per
expected theorem.
"""
from __future__ import annotations

import dataclasses
import os
import pathlib
import re
import subprocess
import tempfile
import time
import unicodedata

import spxlist
from spxlist import NAMESPACE, PROFILE, Refusal, canonical_json, digest

PINNED_TOOLCHAIN = "leanprover/lean4:v4.34.0"
VERSION_LINE = re.compile(r"^Lean \(version 4\.34\.0[,)]")
STANDARD_AXIOMS = ("Classical.choice", "Quot.sound", "propext")
CERTIFICATE_SCHEMA = "semaprax.rattle-list-certificate.v1"
MODULE_SCHEMA = "semaprax.rattle-list-proof-module.v1"
DOC = "Doc.lean"
NONCLAIMS = (
    "no_runtime_or_lowering_proof",
    "no_public_list_abi",
    "runtime_length_capacity_and_call_depth_are_checked_bounded",
    "no_tail_call_elimination_assumed",
    "unreviewed_candidate_has_no_approval",
)
# Rust's list-induction words, plus escape hatches that the generated
# grammar never needs.
FORBIDDEN_WORDS = frozenset({
    "sorry", "admit", "axiom", "unsafe", "run_tac", "run_term_elab_m", "theorem", "def",
    "opaque", "constant", "instance", "import", "namespace", "macro", "syntax", "set_option",
    "elab", "native_decide", "ofreducebool", "implemented_by", "extern", "attribute", "open",
    "export", "notation", "partial", "mutual", "termination_by", "decreasing_by", "variable",
    "universe", "section", "end", "local", "scoped", "lemma", "example", "abbrev",
})


@dataclasses.dataclass(frozen=True)
class Limits:
    timeout_seconds: float = 300.0
    max_output_bytes: int = 1 << 20
    max_processes: int = 48


@dataclasses.dataclass(frozen=True)
class KernelRun:
    returncode: int | None
    output: str
    timed_out: bool
    seconds: float


class Lean:
    """A caller-held capability for one explicitly named Lean 4.34.0 binary."""

    def __init__(self, path: str | os.PathLike, limits: Limits | None = None) -> None:
        p = pathlib.Path(path)
        if not p.is_absolute() or not p.is_file() or not os.access(p, os.X_OK):
            raise Refusal("lean_not_explicit_executable", str(path))
        if "elan" in p.resolve().name:
            raise Refusal("lean_toolchain_proxy", "pass the toolchain's lean binary, not an elan proxy")
        self.path, self.limits = p, limits or Limits()
        self.processes, self.seconds = 0, 0.0
        self.version_line: str | None = None

    def _invoke(self, args: list[str], files: dict[str, str]) -> KernelRun:
        if self.processes >= self.limits.max_processes:
            raise Refusal("kernel_process_cap", str(self.limits.max_processes))
        self.processes += 1
        with tempfile.TemporaryDirectory(prefix="rattle-list-lean-") as work:
            for name, text in files.items():
                (pathlib.Path(work) / name).write_text(text, encoding="utf-8")
            start = time.perf_counter()
            try:
                done = subprocess.run([str(self.path), *args], cwd=work, env={"PATH": os.defpath},
                                      stdin=subprocess.DEVNULL, capture_output=True,
                                      timeout=self.limits.timeout_seconds, check=False)
            except subprocess.TimeoutExpired:
                elapsed = time.perf_counter() - start
                self.seconds += elapsed
                return KernelRun(None, "", True, elapsed)
            elapsed = time.perf_counter() - start
            self.seconds += elapsed
        raw = done.stdout + done.stderr
        if len(raw) > self.limits.max_output_bytes:
            raise Refusal("kernel_output_cap", str(len(raw)))
        return KernelRun(done.returncode, raw.decode("utf-8", "replace"), False, elapsed)

    def ensure_pinned(self) -> None:
        if self.version_line is not None:
            return
        run = self._invoke(["--version"], {})
        line = run.output.strip().splitlines()[0] if run.output.strip() else ""
        if run.timed_out or run.returncode != 0 or not VERSION_LINE.match(line):
            raise Refusal("toolchain_drift", line[:200])
        self.version_line = line

    def check(self, source: str) -> KernelRun:
        self.ensure_pinned()
        return self._invoke([DOC], {DOC: source})


# ------------------------------------------------------------ report parse

_AXIOMS = re.compile(r"'([^']+)' (?:depends on axioms: \[([^\]]*)\]|does not depend on any axioms)")


def _excerpt(line: str) -> str:
    return line.strip()[:200]


def parse_report(expected: list[str], run: KernelRun) -> list[list]:
    if run.timed_out:
        raise Refusal("timeout", "kernel process exceeded its wall-time cap")
    for line in run.output.splitlines():
        lower = line.lower()
        if "(deterministic) timeout" in lower or "maximum recursion depth has been reached" in lower \
                or "deep recursion was detected" in lower:
            raise Refusal("timeout", _excerpt(line))
        normalized = lower.replace("`", "'")
        if "declaration uses 'sorry'" in normalized or "declaration uses 'admit'" in normalized \
                or "uses sorry" in normalized or "sorryax" in normalized:
            raise Refusal("admitted_hole", _excerpt(line))
        if re.search(r"\berror[:(]", lower):
            raise Refusal("build_error", _excerpt(line))
    if run.returncode != 0:
        raise Refusal("kernel_nonzero_exit", str(run.returncode))
    reported = []
    for line in run.output.splitlines():
        match = _AXIOMS.search(line)
        if match:
            axioms = [a.strip() for a in (match.group(2) or "").split(",") if a.strip()]
            reported.append((match.group(1), axioms))
    if not reported:
        raise Refusal("unrecognized_output")
    out = []
    for name in expected:
        found = [axioms for reported_name, axioms in reported if reported_name == name]
        if not found:
            raise Refusal("missing_theorem", name)
        if len(found) > 1:
            raise Refusal("duplicate_theorem", name)
        for axiom in found[0]:
            if axiom not in STANDARD_AXIOMS:
                raise Refusal("forbidden_axiom", f"{name}: {axiom}")
        out.append([name, sorted(found[0])])
    return out


# ------------------------------------------------------------------ policy

def admissible_tactic(body: str, goal: str, predecessors: list[str], theorem_names: list[str]) -> None:
    """Refuse a tactic body before any kernel run.

    Mirrors the Rust list-induction admission and additionally refuses any
    citation of a fixed theorem that is not a strict predecessor, so a
    circular or forward lemma never reaches Lean.
    """
    if not body or len(body.encode("utf-8")) > 4096 or body.count("\n") >= 64 or "#" in body:
        raise Refusal("tactic_policy", f"{goal}: size or `#`")
    if any(not ch.isascii() or ch in "\t\r" or (unicodedata.category(ch) == "Cc" and ch != "\n")
           for ch in body):
        raise Refusal("tactic_policy", f"{goal}: control or non-ASCII character")
    words = [w for w in re.split(r"[^A-Za-z0-9_]+", body) if w]
    for word in words:
        if word.lower() in FORBIDDEN_WORDS:
            raise Refusal("tactic_policy", f"{goal}: forbidden word `{word}`")
    for word in words:
        if word in theorem_names and word not in predecessors:
            raise Refusal("circular_lemma", f"{goal} cites `{word}`, which is not a checked predecessor")


    # A blacklist is insufficient for Lean syntax. Accept only the two
    # templates emitted by this experiment and fixed, already-known names.
    ident = r"[A-Za-z_][A-Za-z0-9_]*"
    simple = rf"simp(?: \[{ident}(?:, {ident})*\])?"
    induction = (rf"induction (?:input|left|suffix|acc)(?: generalizing acc)? with\n"
                 rf"\| nil => {simple}\n\| cons item rest ih => {simple}")
    if not re.fullmatch(rf"(?:{simple}|{induction})", body):
        raise Refusal("tactic_policy", f"{goal}: outside the closed proof templates")
    permitted = {"append", "reverse", "reverse_onto", "reverse_fast", *predecessors}
    for line in body.splitlines():
        if "[" in line:
            scope = permitted | ({"ih"} if line.startswith("| cons ") else set())
            if not set(line.split("[", 1)[1][:-1].split(", ")) <= scope:
                raise Refusal("tactic_policy", f"{goal}: unknown simplification lemma")


# --------------------------------------------------------------- documents

def document_prefix(definitions: str) -> str:
    return ("import Init\n"
            f"/- {PROFILE}; generated from authenticated checked List<i64> source.\n"
            "   Successful runtime executions are modeled by Lean List Int. The physical 8192\n"
            "   element bound, call depth, lowering, and public ABI are not kernel theorems. -/\n"
            f"namespace {NAMESPACE}\n{definitions}")


def theorem_text(theorem: dict, tactic: str, name: str | None = None) -> str:
    head = f"theorem {name or theorem['name']} {spxlist.params_text(theorem)} : " \
           f"{spxlist.statement_text(theorem)} := by\n"
    return head + "".join(f"  {line}\n" for line in tactic.split("\n")) + "\n"


def render_document(definitions: str, theorems: list[dict], tactics: dict[str, str]) -> str:
    parts = [document_prefix(definitions)]
    parts += [theorem_text(t, tactics[t["name"]]) for t in theorems]
    parts += [f"#print axioms {t['name']}\n" for t in theorems]
    parts.append(f"end {NAMESPACE}\n")
    return "".join(parts)


def qualified(theorems: list[dict]) -> list[str]:
    return [f"{NAMESPACE}.{t['name']}" for t in theorems]


# ------------------------------------------------------------ certificates

def build_module(mode: str, tactics: dict[str, str], provenance: dict[str, str]) -> dict:
    return {"schema": MODULE_SCHEMA, "mode": mode, "tactics": dict(tactics), "provenance": dict(provenance)}


def hand_module(theorems: list[dict]) -> dict:
    """LAW-08's protected module for the five fixed laws plus the authored hand module."""
    doc = spxlist.load_json(spxlist.HAND_MODULE)
    if not isinstance(doc, dict) or set(doc) != {"schema", "tactics"} \
            or doc["schema"] != "semaprax.rattle-list-hand-module.v1":
        raise Refusal("hand_module_shape")
    tactics = spxlist.load_protected_tactics()
    provenance = {name: "protected:law08" for name in tactics}
    for theorem in theorems[len(tactics):]:
        if theorem["name"] not in doc["tactics"]:
            raise Refusal("hand_module_shape", theorem["name"])
        tactics[theorem["name"]] = doc["tactics"][theorem["name"]]
        provenance[theorem["name"]] = "hand"
    if set(doc["tactics"]) != {t["name"] for t in theorems[len(spxlist.PROTECTED_NAMES):]}:
        raise Refusal("hand_module_shape", "extra or missing tactic")
    return build_module("hand", tactics, provenance)


def prepare(source_text: str, theorems: list[dict], module: dict) -> dict:
    """Every deterministic certificate field, derived before any kernel run."""
    defs, coverage = spxlist.admitted(source_text)
    spxlist.check_reference_binding(defs)
    names = [t["name"] for t in theorems]
    if not isinstance(module, dict) or set(module) != {"schema", "mode", "tactics", "provenance"} \
            or not isinstance(module["tactics"], dict) or not isinstance(module["provenance"], dict) \
            or module["schema"] != MODULE_SCHEMA or set(module["tactics"]) != set(names) \
            or set(module["provenance"]) != set(names) or module["mode"] not in ("hand", "auto") \
            or not all(isinstance(v, str) for v in [*module["tactics"].values(), *module["provenance"].values()]):
        raise Refusal("proof_module_shape")
    for index, name in enumerate(names):
        admissible_tactic(module["tactics"][name], name, names[:index], names)
    definitions = spxlist.lean_definitions(defs)
    document = render_document(definitions, theorems, module["tactics"])
    return {
        "schema": CERTIFICATE_SCHEMA,
        "profile": PROFILE,
        "toolchain": PINNED_TOOLCHAIN,
        "source_sha256": digest(source_text.encode("utf-8")),
        "reference_fixture_sha256": digest(spxlist.REFERENCE_FIXTURE.read_bytes()),
        "protected_module_sha256": digest(spxlist.PROTECTED_MODULE.read_bytes()),
        "statements_sha256": digest(canonical_json(theorems)),
        "definitions_sha256": digest(definitions.encode("utf-8")),
        "proof_module": module,
        "proof_module_sha256": digest(canonical_json(module)),
        "lean_source": document,
        "lean_source_sha256": digest(document.encode("utf-8")),
        "theorem_law_ids": [[q, t["law"]] for q, t in zip(qualified(theorems), theorems)],
        "coverage": coverage,
        "review": "unreviewed_candidate",
        "nonclaims": list(NONCLAIMS),
    }


def prove(lean: Lean, source_text: str, theorems: list[dict], module: dict) -> dict:
    certificate = prepare(source_text, theorems, module)
    run = lean.check(certificate["lean_source"])
    certificate["axioms"] = parse_report(qualified(theorems), run)
    return certificate


def verify_before_kernel(certificate: dict, source_text: str, theorems: list[dict],
                         current_module: dict | None = None) -> None:
    """Refuse source, statement, module, binding or document drift without Lean."""
    if not isinstance(certificate, dict) or "proof_module" not in certificate:
        raise Refusal("certificate_shape")
    if current_module is not None and canonical_json(current_module) != canonical_json(certificate["proof_module"]):
        raise Refusal("module_differs_from_certificate", "approval cannot transfer between modules")
    expected = prepare(source_text, theorems, certificate["proof_module"])
    if set(certificate) != set(expected) | {"axioms"}:
        raise Refusal("certificate_shape", "unexpected or missing fields")
    for key, value in expected.items():
        if certificate[key] != value:
            raise Refusal("certificate_drift", key)


def replay(lean: Lean, certificate: dict, source_text: str, theorems: list[dict],
           current_module: dict | None = None) -> None:
    verify_before_kernel(certificate, source_text, theorems, current_module)
    run = lean.check(certificate["lean_source"])
    if parse_report(qualified(theorems), run) != certificate["axioms"]:
        raise Refusal("kernel_replay_drift", "axiom report changed")
