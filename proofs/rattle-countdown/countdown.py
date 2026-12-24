#!/usr/bin/env python3
"""Source-bound checked countdown proof profile (rattle-countdown.v1).

  pin    bind a profile to exact source bytes and the compiler's graph revision
  check  validate shape through the compiler, discharge obligations, account fuel
  replay refuse drifted evidence, otherwise re-derive and require identical bytes

Exit codes: 0 all obligations proved and observations agree; 1 an obligation is
not proved; 2 input, drift or tool refusal; 3 unsupported profile; 4 the
interpreter, a backend or a replay disagrees with the derived evidence.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import pathlib
import shutil
import subprocess
import sys
import tempfile

import model
from provers import Lean, ToolError, Z3, executable
from provers import run_tool as _run

SCHEMA_PROFILE = "semaprax.rattle-countdown.profile.v1"
SCHEMA_REPORT = "semaprax.rattle-countdown.report.v1"
CONTAINMENT_STEPS = 200_000
MAX_STEPS_LIMIT = 160_000_000
INTERPRET_DEFAULT_STEPS = 1_000_000
COMPILER_TIMEOUT_S = 600
NONCLAIMS = [
    "claims cover source iterations and the separately mirrored interpreter fuel only",
    "no native stack, heap, scheduler fairness, elapsed time or whole-process liveness claim",
    "bounded concrete exploration witnesses failures; it never establishes success",
    "native and Wasm comparisons cover only the terminating main entry of this source",
    "source syntax is unchanged; the profile is an opt-in sidecar, not a language feature",
]
WASM_RUNNER = r"""import { readFile } from "node:fs/promises";
const MIN = -(2n ** 63n), MAX = 2n ** 63n - 1n;
const checked = (v) => { if (v < MIN || v > MAX) throw new RangeError("checked arithmetic"); return v; };
const known = {
  spx_add: (a, b) => checked(a + b), spx_sub: (a, b) => checked(a - b),
  spx_mul: (a, b) => checked(a * b), spx_neg: (a) => checked(-a),
  spx_div: (a, b) => { if (b === 0n || (a === MIN && b === -1n)) throw new RangeError("division"); return a / b; },
  spx_rem: (a, b) => { if (b === 0n || (a === MIN && b === -1n)) throw new RangeError("remainder"); return a % b; },
};
const module = await WebAssembly.compile(await readFile(process.argv[2]));
const imports = {};
for (const { module: m, name, kind } of WebAssembly.Module.imports(module)) {
  if (kind !== "function") throw new Error(`unsupported import ${m}.${name}`);
  (imports[m] ??= {})[name] = known[name] ?? (() => { throw new Error(`host import ${m}.${name}`); });
}
const instance = await WebAssembly.instantiate(module, imports);
process.stdout.write(`${instance.exports.semaprax_main()}\n`);
"""


class Refusal(Exception):
    def __init__(self, code: str, detail: str = "", exit_code: int = 2) -> None:
        super().__init__(f"{code}: {detail}")
        self.code, self.detail, self.exit_code = code, detail, exit_code


def canonical(obj: object) -> bytes:
    return json.dumps(obj, sort_keys=True, separators=(",", ":"), ensure_ascii=False,
                      allow_nan=False).encode("utf-8") + b"\n"


def sha256(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def _strict_json(text: str, code: str) -> object:
    def pairs(items):
        out = {}
        for k, v in items:
            if k in out:
                raise Refusal(code, f"duplicate key {k}")
            out[k] = v
        return out

    def constant(name):
        raise Refusal(code, f"non-finite number {name}")

    try:
        return json.loads(text, object_pairs_hook=pairs, parse_constant=constant)
    except json.JSONDecodeError as exc:
        raise Refusal(code, str(exc)) from None


def read_regular(path: str, code: str) -> bytes:
    p = pathlib.Path(path)
    if not p.is_file() or p.is_symlink():
        raise Refusal(code, str(path))
    return p.read_bytes()


# --------------------------------------------------------------------------
# Profile


def load_profile(path: str, pinned: bool = True) -> dict:
    profile = _strict_json(read_regular(path, "profile_unreadable").decode("utf-8"), "profile_malformed")
    keys = {"schema", "function", "counter", "accumulator", "invariant", "rank"}
    if not isinstance(profile, dict) or set(profile) - {"source"} != keys:
        raise Refusal("profile_fields", f"require exactly {sorted(keys)} plus optional source")
    if profile["schema"] != SCHEMA_PROFILE:
        raise Refusal("profile_schema", str(profile["schema"]))
    for key in ("function", "counter", "accumulator"):
        if not isinstance(profile[key], str) or not profile[key]:
            raise Refusal("profile_fields", key)
    inv = profile["invariant"]
    if not (isinstance(inv, list) and inv and all(
            isinstance(c, dict) and set(c) == {"name", "term"} and isinstance(c["name"], str)
            and model._NAME.match(c["name"]) for c in inv)):
        raise Refusal("profile_invariant", "nonempty list of {name, term}")
    if len({c["name"] for c in inv}) != len(inv):
        raise Refusal("profile_invariant", "duplicate conjunct name")
    if pinned:
        src = profile.get("source")
        if not (isinstance(src, dict) and set(src) == {"sha256", "graph_revision"}
                and all(isinstance(v, str) and v for v in src.values())):
            raise Refusal("profile_unpinned", "run `pin` against the exact source first")
    return profile


def profile_terms(profile: dict, shape: model.Shape) -> tuple[list, tuple]:
    names = {shape.param, shape.counter, shape.acc}
    try:
        invariant = [(c["name"], model.profile_term(c["term"], names, "bool"))
                     for c in profile["invariant"]]
        rank = model.profile_term(profile["rank"], names, "int")
    except model.ProfileError as exc:
        raise Refusal(f"profile_{exc.code}", exc.detail) from None
    return invariant, rank


def binding(profile: dict, source: bytes, graph: dict) -> dict:
    unpinned = {k: v for k, v in profile.items() if k != "source"}
    return {
        "source_sha256": sha256(source),
        "graph_revision": graph["revision"],
        "graph_schema": graph["schema"],
        "profile_sha256": sha256(canonical(unpinned)),
        "invariant_sha256": sha256(canonical(profile["invariant"])),
        "rank_sha256": sha256(canonical(profile["rank"])),
        "cost_model_sha256": sha256(canonical(model.COST_MODEL)),
    }


# --------------------------------------------------------------------------
# Compiler


class Compiler:
    def __init__(self, path: str) -> None:
        self.path = executable(path, "compiler")
        self._scratch = tempfile.TemporaryDirectory(prefix="rattle-countdown-spx-")
        # The compiler refuses a path through a symlink, such as /var on macOS.
        self.workdir = str(pathlib.Path(self._scratch.name).resolve())

    def snapshot(self, data: bytes) -> pathlib.Path:
        path = pathlib.Path(self.workdir) / "checked.spx"
        path.write_bytes(data)
        return path

    def __call__(self, *args: str, timeout: int = COMPILER_TIMEOUT_S) -> subprocess.CompletedProcess:
        return _run([str(self.path), *args], self.workdir, timeout)

    def gate(self, source: pathlib.Path) -> dict:
        checked = self("check", str(source))
        if checked.returncode != 0:
            raise Refusal("compiler_check_failed", (checked.stderr or checked.stdout).strip()[:800])
        fmt = self("fmt", str(source), "--check")
        if fmt.returncode != 0:
            raise Refusal("noncanonical_source", (fmt.stderr or fmt.stdout).strip()[:400])
        graph = self("graph", str(source))
        if graph.returncode != 0:
            raise Refusal("graph_failed", graph.stderr.strip()[:400])
        return _strict_json(graph.stdout, "graph_malformed")

    def _envelope(self, out: subprocess.CompletedProcess, budget: int | None) -> dict:
        if out.returncode not in (0, 1):
            raise Refusal("interpreter_failed", (out.stderr or out.stdout).strip()[:400], 4)
        try:
            payload = json.loads(out.stdout)["payload"]
            fuel, outcome = payload["fuel"], payload["outcome"]
            used, kind = fuel["steps_used"], outcome["kind"]
        except (ValueError, KeyError, TypeError):
            raise Refusal("interpreter_envelope", (out.stdout or out.stderr).strip()[:400], 4) from None
        if budget is not None and fuel["budget"] != budget:
            raise Refusal("interpreter_envelope", "budget echo mismatch", 4)
        fact = {"kind": kind, "steps_used": used, "budget": fuel["budget"]}
        if kind == "returned":
            fact["value"] = outcome["value"]
        if kind == "failed":
            fact["status"] = outcome["status"]
        return fact

    def run_main(self, source: pathlib.Path, budget: int) -> dict:
        return self._envelope(self("run", str(source), "--json", "--max-steps", str(budget)), budget)

    def interpret(self, source: pathlib.Path, function: str, arg: int) -> dict:
        return self._envelope(self("interpret", str(source), "--function", function, "--arg", str(arg)), None)


def mirror_outcome(shape: model.Shape, fn: dict, args: list, budget: int | None) -> dict:
    m = model.Mirror(shape.functions, budget)
    try:
        value = m.call(fn, args)
        fact = {"kind": "returned", "value": str(value)}
    except model.Exhausted:
        fact = {"kind": "fuel_exhausted"}
    except model.LanguageFailure as failure:
        fact = {"kind": "failed", "case": failure.case, "node": failure.node}
    fact.update(steps_used=m.steps, iterations=m.iterations)
    return fact


def _agrees(predicted: dict, observed: dict) -> bool:
    return (predicted["kind"] == observed["kind"] and predicted["steps_used"] == observed["steps_used"]
            and predicted.get("value") == observed.get("value"))


# --------------------------------------------------------------------------
# Check


def check(args: argparse.Namespace) -> tuple[dict, int]:
    profile = load_profile(args.profile)
    source = read_regular(args.source, "source_unreadable")
    if sha256(source) != profile["source"]["sha256"]:
        raise Refusal("source_drift", "source bytes differ from the pinned profile")
    if bool(args.z3) == bool(args.lean):
        raise Refusal("prover_selection", "supply exactly one of --z3 or --lean")
    compiler = Compiler(args.compiler)
    source_path = compiler.snapshot(source)
    graph = compiler.gate(source_path)
    if graph.get("revision") != profile["source"]["graph_revision"]:
        raise Refusal("graph_revision_drift", "compiler graph revision differs from the pin")
    report = {"schema": SCHEMA_REPORT, "binding": binding(profile, source, graph),
              "function": profile["function"], "nonclaims": NONCLAIMS}
    try:
        shape = model.extract_shape(graph, profile["function"], profile["counter"], profile["accumulator"])
        invariant, rank = profile_terms(profile, shape)
        fuel = model.fuel_model(shape)
        rank_max = model.derive_rank_maximum(shape, rank)
        goals, paths = model.obligations(shape, invariant, rank, rank_max)
    except model.Unsupported as exc:
        report.update(verdict="unsupported_profile",
                      unsupported={"reason": exc.reason, "node": exc.node},
                      fuel={"verdict": "unsupported_profile"})
        return report, 3
    prover = Z3(args.z3) if args.z3 else Lean(args.lean)
    results = prover.prove_all(goals)

    obligations, status = [], {}
    for name in model.OBLIGATIONS:
        mine = [(g, r) for g, r in zip(goals, results) if g.obligation == name]
        states = {r["status"] for _, r in mine}
        status[name] = "proved" if states <= {"proved"} else "refuted" if "refuted" in states else "unproved"
        failures = [{"goal": g.name, "path": list(g.branches), **{k: v for k, v in r.items() if k != "status"}}
                    for g, r in mine if r["status"] != "proved"]
        obligations.append({"name": name, "goals": len(mine), "status": status[name],
                            "first_failure": failures[0] if failures else None,
                            "failing_goals": [f["goal"] for f in failures]})
    bound_proved = all(status[o] == "proved" for o in model.TERMINATION)
    all_proved = all(s == "proved" for s in status.values())
    exploration = model.explore(shape, invariant, rank)
    witnesses = exploration["witnesses"]
    verdict = ("proved" if bound_proved else
               "non_progressing" if "cycle" in witnesses else "unproved_bound")
    main_rank = max(0, model.entry_rank(shape, rank, shape.main_arg))
    main_bound = model.fuel_bound(fuel, main_rank, main=True) if bound_proved else None
    report.update(
        prover={"kind": prover.kind, "version": prover.version},
        profile={"parameter": shape.param, "counter": shape.counter, "accumulator": shape.acc,
                 "accumulator_initial": shape.acc_init, "domain": [shape.lo, shape.hi],
                 "main_argument": shape.main_arg, "body_paths": paths},
        obligations=obligations,
        termination={"verdict": verdict, "derived_rank_maximum": rank_max,
                     "max_iterations": rank_max if bound_proved else None},
        arithmetic={"status": status["arithmetic_safety"]},
        exploration=exploration,
    )

    consistent = True
    budget = args.budget if args.budget is not None else (main_bound or CONTAINMENT_STEPS)
    if not 1 <= budget <= MAX_STEPS_LIMIT:
        raise Refusal("budget_out_of_range", str(budget))
    predicted = mirror_outcome(shape, shape.main, [], budget)
    observed = compiler.run_main(source_path, budget)
    consistent &= _agrees(predicted, observed)
    if observed["kind"] == "fuel_exhausted":
        fuel_verdict = "observed_exhaustion"
    elif not bound_proved:
        fuel_verdict = "unproved_bound"
    elif budget >= main_bound:
        fuel_verdict = "sufficient_budget"
    else:
        fuel_verdict = "observed_return_below_static_bound"
    fuel_report = {"cost_model": model.COST_MODEL, "static": fuel, "verdict": fuel_verdict,
                   "bound_status": "proved" if bound_proved else "unproved",
                   "domain_upper_bound": model.fuel_bound(fuel, rank_max) if bound_proved else None,
                   "main": {"budget": budget, "static_bound": main_bound, "predicted": predicted,
                            "observed": observed}}

    entries, differential = [], {"native": "not_requested", "wasm": "not_requested"}
    if all_proved:
        final = mirror_outcome(shape, shape.main, [], main_bound)
        exact, expected = final["steps_used"], final.get("value")
        at, below = compiler.run_main(source_path, exact), compiler.run_main(source_path, exact - 1)
        confirmed = (at["kind"] == "returned" and at["steps_used"] == exact
                     and below["kind"] == "fuel_exhausted" and below["steps_used"] == exact - 1)
        consistent &= confirmed
        fuel_report["exact_boundary"] = {"steps": exact, "at_steps": at, "at_steps_minus_one": below,
                                         "confirmed": confirmed, "bound_is_exact": exact == main_bound}
        for value in sorted({shape.lo, min(shape.lo + 1, shape.hi), shape.hi}):
            want = mirror_outcome(shape, shape.target, [value], None)
            entry = {"input": value, "iterations": want["iterations"], "predicted": want,
                     "static_bound": model.fuel_bound(fuel, max(0, model.entry_rank(shape, rank, value)))}
            if want["steps_used"] > INTERPRET_DEFAULT_STEPS:
                entry["observed"] = "skipped_exceeds_interpret_default_budget"
            else:
                entry["observed"] = compiler.interpret(source_path, shape.target["id"], value)
                consistent &= _agrees(want, entry["observed"])
            consistent &= want["iterations"] <= rank_max and want["steps_used"] <= entry["static_bound"]
            entries.append(entry)
        if args.native:
            native = compiler("run", str(source_path), "--native")
            ok = native.returncode == 0 and native.stdout.strip() == expected
            differential["native"] = {"expected": expected, "stdout": native.stdout.strip(),
                                      "exit": native.returncode, "agrees": ok}
            consistent &= ok
        if args.node:
            differential["wasm"] = wasm_result(compiler, source_path, args.node, expected)
            consistent &= differential["wasm"]["agrees"]
    else:
        differential = {"native": "not_run_unproved", "wasm": "not_run_unproved"}
    report["failed_goals"] = [{"id": profile["function"] + "/" + row["name"],
                               "status": row["status"], "first_failure": row["first_failure"]}
                              for row in obligations if row["status"] != "proved"]
    report.update(fuel=fuel_report, entries=entries, differential=differential,
                  consistent=consistent,
                  verdict="proved" if all_proved else "not_proved")
    return report, (4 if not consistent else 0 if all_proved else 1)


def wasm_result(compiler: Compiler, source: pathlib.Path, node: str, expected: str) -> dict:
    node_path = executable(node, "node")
    out_dir = pathlib.Path(compiler.workdir, "web")
    shutil.rmtree(out_dir, ignore_errors=True)
    built = compiler("build", str(source), "--target", "wasm", "-o", str(out_dir))
    if built.returncode != 0:
        return {"agrees": False, "build_error": built.stderr.strip()[:400]}
    runner = pathlib.Path(compiler.workdir, "runner.mjs")
    runner.write_text(WASM_RUNNER, encoding="utf-8")
    ran = _run([str(node_path), str(runner), str(out_dir / "app.wasm")], compiler.workdir)
    got = ran.stdout.strip()
    return {"expected": expected, "stdout": got, "exit": ran.returncode,
            "agrees": ran.returncode == 0 and got == expected}


# --------------------------------------------------------------------------
# Commands


def cmd_pin(args: argparse.Namespace) -> int:
    profile = load_profile(args.profile, pinned=False)
    source = read_regular(args.source, "source_unreadable")
    compiler = Compiler(args.compiler)
    graph = compiler.gate(compiler.snapshot(source))
    profile["source"] = {"sha256": sha256(source), "graph_revision": graph["revision"]}
    with pathlib.Path(args.out).open("xb") as out:
        out.write(canonical(profile))
    sys.stdout.buffer.write(canonical(profile))
    return 0


def cmd_check(args: argparse.Namespace) -> int:
    report, code = check(args)
    data = canonical(report)
    if args.out:
        with pathlib.Path(args.out).open("xb") as out:
            out.write(data)
    sys.stdout.buffer.write(data)
    return code


def cmd_replay(args: argparse.Namespace) -> int:
    recorded_bytes = read_regular(args.report, "report_unreadable")
    recorded = _strict_json(recorded_bytes.decode("utf-8"), "report_malformed")
    if not isinstance(recorded, dict) or recorded.get("schema") != SCHEMA_REPORT:
        raise Refusal("report_schema")
    profile = load_profile(args.profile)
    source = read_regular(args.source, "source_unreadable")
    # Graph revision drift against the live compiler is refused by `check`.
    pinned_graph = {"revision": profile["source"]["graph_revision"],
                    "schema": recorded["binding"].get("graph_schema") if isinstance(recorded.get("binding"), dict) else None}
    if not isinstance(recorded.get("binding"), dict):
        raise Refusal("report_binding")
    current = binding(profile, source, pinned_graph)
    drift = sorted(k for k, v in current.items() if recorded["binding"].get(k) != v)
    if drift:
        sys.stdout.buffer.write(canonical({"replay": "stale_evidence", "drift": drift}))
        return 2
    report, _ = check(args)
    same = canonical(report) == recorded_bytes
    sys.stdout.buffer.write(canonical({"replay": "replayed" if same else "mismatch"}))
    return 0 if same else 4


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = parser.add_subparsers(dest="command", required=True)
    for name in ("pin", "check", "replay"):
        p = sub.add_parser(name)
        p.add_argument("--profile", required=True)
        p.add_argument("--source", required=True)
        p.add_argument("--compiler", required=True, help="explicit semaprax binary")
        if name == "pin":
            p.add_argument("--out", required=True)
            continue
        p.add_argument("--z3", help="explicit Z3 binary")
        p.add_argument("--lean", help="explicit Lean 4.34.0 binary (not an elan proxy)")
        p.add_argument("--budget", type=int, help="interpreter fuel for the main observation")
        p.add_argument("--native", action="store_true", help="also compare `run --native` (host C toolchain)")
        p.add_argument("--node", help="explicit Node binary for the Wasm comparison")
        if name == "check":
            p.add_argument("--out")
        else:
            p.add_argument("--report", required=True)
    args = parser.parse_args(argv)
    try:
        return {"pin": cmd_pin, "check": cmd_check, "replay": cmd_replay}[args.command](args)
    except (Refusal, ToolError) as exc:
        code = getattr(exc, "exit_code", 2)
        sys.stdout.buffer.write(canonical({"refusal": exc.code, "detail": exc.detail}))
        return code


if __name__ == "__main__":
    sys.exit(main())
