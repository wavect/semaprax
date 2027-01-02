"""Compare scalar and Copy variant induction models with bounded execution.

Every row is one closed module. The production verifier proves, refutes or leaves
open exactly the bytes that the interpreter and the selected backends then run.
Agreement covers these inputs only. It is not soundness or termination evidence.
"""

import argparse
from dataclasses import dataclass
import json
from pathlib import Path
import re
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import z3  # noqa: E402

import call_eval  # noqa: E402
import call_inventory  # noqa: E402
import exercise_variants  # noqa: E402
import induct_variants  # noqa: E402
import induction  # noqa: E402
import induction_replay  # noqa: E402
import induction_terms  # noqa: E402
import operation_backends as backends  # noqa: E402
import operation_coverage as ops  # noqa: E402
import prove_body  # noqa: E402
import prove_calls  # noqa: E402
import regression  # noqa: E402
import review  # noqa: E402
import variant_calls  # noqa: E402

SCHEMA = "semaprax.operation-induction.v1"
HERE = Path(__file__).resolve().parent
VERA = HERE.parents[1] / "benchmarks/cross-language-v1/vera/recursion"
ENTRY = "app.main"
PROOF_TIMEOUT = 240
# The fixed bound and message of call_eval.Evaluator.tick.
VARIANT_STEPS = 10000
STEP_LIMIT = "execution limit"
# Local code that affects a report but is absent from the verifier's receipt.
RUNNER = (
    "exercise_variants.py",
    "operation_backends.py",
    "operation_coverage.py",
    "operation_induction.py",
)
# Refusals the verifier can only issue before it replays a witness. A message
# that replay shares, such as "expected module graph", must stop the run.
ADMISSION = frozenset(
    (
        "callable count",
        "calls in contracts",
        "expected acyclic monomorphic variant word module or explicit variant induction",
        "integer widths require acyclic scalar contracts",
        "invalid callable count",
        "obligation limit",
        "ordinary recursive module required",
        "recursive Copy variant module required",
        "too many obligations",
    )
)
REQUIRES = ("semaprax.contract.v1", 1)
ENSURES = ("semaprax.contract.v1", 2)
OVERFLOW = ("semaprax.arithmetic.v1", 1)
LIMITS = ("fuel_exhausted", "call_depth_exceeded")
ACCEPTED = ("proved", "conditional")
LAZY = """module probe;
@id("lib.walk")
fn walk(x: i64) -> bool
    requires x >= 0
    ensures result == true
{ x == 0 || walk(x - 1) }
@id("app.main")
fn main() -> i64
    ensures result == 0
{ if walk(2) { 0 } else { 1 } }
"""
FIXTURES = {
    "down": VERA / "good.spx",
    "mutual": VERA / "mutual.spx",
    "reset": VERA / "reset.spx",
    "lazy": None,
    "grid": HERE / "variant-grid.spx",
}


@dataclass(frozen=True)
class Case:
    name: str
    fixture: str
    # A returned i64, a (domain, code) pair, or None for a resource limit.
    expected: int | tuple | None
    covers: frozenset
    proof: str = "proved"
    # Each edit replaces text that occurs exactly once in the fixture.
    body: tuple = ()
    entry: tuple = ()
    # Function and phase that select the failure.
    site: tuple | None = None

    @property
    def profile(self):
        return "variant" if self.fixture == "grid" else "scalar"

    @property
    def key(self):
        return f"{self.profile}:{self.fixture}"

    @property
    def group(self):
        """Rows sharing one set of recursive bodies."""
        return review.digest(review.encode([self.fixture, self.body]))


def case(name, fixture, expected, covers, **options):
    return Case(name, fixture, expected, frozenset(covers.split()), **options)


CELL = "Grid::Cell { rows: 4, mark: true, columns: 3 }"


def cell(rows, columns):
    return ((CELL, f"Grid::Cell {{ rows: {rows}, mark: true, columns: {columns} }}"),)


STALL = (("down(x - 1)", "down(x)"),)
CASES = (
    case("down-base", "down", 0, "base skip", entry=(("down(3)", "down(0)"),)),
    case("down-step", "down", 0, "base step"),
    case("mutual-step", "mutual", 0, "base step mutual"),
    case(
        "reset-step",
        "reset",
        0,
        "base step components skip",
        entry=(("reset(2, 1)", "reset(1, 1)"),),
    ),
    case("lazy-skip", "lazy", 0, "base skip lazy", entry=(("walk(2)", "walk(0)"),)),
    case("lazy-step", "lazy", 0, "base step lazy"),
    # Reversing the operands executes the call that the base case skipped.
    case(
        "lazy-order",
        "lazy",
        REQUIRES,
        "requires-failure",
        proof="refuted",
        body=(("x == 0 || walk(x - 1)", "walk(x - 1) || x == 0"),),
        entry=(("walk(2)", "walk(0)"),),
        site=("lib.walk", "requires"),
    ),
    case(
        "down-requires",
        "down",
        REQUIRES,
        "step requires-failure",
        proof="refuted",
        body=(("down(x - 1)", "down(x - 2)"),),
        site=("lib.down", "requires"),
    ),
    case(
        "mutual-ensures",
        "mutual",
        ENSURES,
        "step mutual ensures-failure",
        proof="refuted",
        body=(("{ 0 } else { left(x - 1) }", "{ 1 } else { left(x - 1) }"),),
        entry=(("left(3)", "left(1)"),),
        site=("lib.right", "ensures"),
    ),
    case(
        "down-overflow",
        "down",
        OVERFLOW,
        "step arithmetic-failure",
        proof="refuted",
        body=(("x == 0 { 0 }", "x == 0 { x + 9223372036854775807 + 1 }"),),
        entry=(("down(3)", "down(1)"),),
        site=("lib.down", "body"),
    ),
    # The admitted input returns although right() cannot descend elsewhere.
    case(
        "mutual-stalled",
        "mutual",
        0,
        "base step mutual stalled",
        proof="incomplete",
        body=(("left(x - 1)", "left(x)"),),
        entry=(("left(3)", "left(1)"),),
    ),
    # Interpreter only. A resource limit is not a counterexample.
    case(
        "down-limit",
        "down",
        None,
        "stalled runtime-limit",
        proof="incomplete",
        body=STALL,
    ),
    case("grid-step", "grid", 1, "base step components skip", entry=cell(1, 1)),
    case(
        "grid-empty",
        "grid",
        0,
        "base skip",
        entry=((CELL, "Grid::Empty {}"), ("result == 1", "result == 0")),
    ),
    case(
        "grid-overflow",
        "grid",
        OVERFLOW,
        "step components arithmetic-failure",
        proof="refuted",
        body=(("columns: c } => m,", "columns: c } => r + 9223372036854775807 + 1 > 0 && m,"),),
        entry=cell(0, 1),
        site=("grid.scan", "body"),
    ),
    case(
        "grid-stalled",
        "grid",
        1,
        "base skip stalled",
        proof="incomplete",
        body=(("columns: c - 1", "columns: c"),),
        entry=cell(0, 0),
    ),
)
BY_NAME = {row.name: row for row in CASES}
REPRESENTATIVES = frozenset(r.name for r in CASES if r.expected is not None)
REQUIRED = {
    "scalar": frozenset(
        "base step mutual components skip lazy requires-failure ensures-failure "
        "arithmetic-failure stalled runtime-limit".split()
    ),
    "variant": frozenset(
        "base step components skip arithmetic-failure stalled".split()
    ),
}
EXCLUDED = {
    "no row in this checker": [
        "variant mutual recursion",
        "variant contract-clause failures",
        "explicit rank prefixes",
        "inequality summaries",
        "word builtins in recursive bodies",
        "variant results",
    ],
    "outside both induction profiles": [
        "owned payloads",
        "generic or cross-module recursion",
        "flat record induction",
    ],
}


def render(row):
    """Build the exact bytes used by the proof and by every execution."""
    path = FIXTURES[row.fixture]
    text = LAZY if path is None else path.read_text("utf-8")
    for before, after in (*row.body, *row.entry):
        regression.require(text.count(before) == 1, f"fixture drift in {row.name}")
        text = text.replace(before, after)
    return text.encode()


def check(rows=CASES):
    """Find missing or malformed rows without running a compiler."""
    problems = []
    if len({r.name for r in rows}) != len(rows):
        problems.append("duplicate case name")
    if not any(r.proof == "proved" and {"mutual", "step"} <= r.covers for r in rows):
        problems.append("missing returning mutual cycle")
    for profile, tags in REQUIRED.items():
        found = {t for r in rows if r.profile == profile for t in r.covers}
        problems += [f"missing row {profile}:{t}" for t in sorted(tags - found)]
        problems += [f"stale row {profile}:{t}" for t in sorted(found - tags)]
    for row in rows:
        if (row.site is not None) != (type(row.expected) is tuple):
            problems.append("invalid failure site " + row.name)
        try:
            render(row)
        except (ValueError, OSError) as error:
            problems.append(str(error))
    return dict(
        supported=sorted(f"{p}:{t}" for p, tags in REQUIRED.items() for t in tags),
        unsupported=EXCLUDED,
        problems=problems,
    )


class Refused(ValueError):
    """The production verifier issued no receipt."""


class Unadmitted(Refused):
    """The verifier's profile does not admit this module."""


def refusal(stderr):
    """Classify exit 2. Anything unrecognized can be a real disagreement."""
    text = stderr.decode("utf-8", "replace")
    found = re.fullmatch(r"Contract verification refused\. (.*)\n", text, re.DOTALL)
    reason = found[1] if found else ""
    # Match before truncation, because the command can contain long paths.
    late = re.fullmatch(
        r"Command .* timed out after ([0-9]+(?:\.[0-9]+)?) seconds", reason, re.DOTALL
    )
    if late:
        return subprocess.TimeoutExpired("verify_contracts.py", float(late[1]))
    return (Unadmitted if reason in ADMISSION else Refused)(text[:400])


def prove(compiler, scratch, row, source, prior=None):
    """Run the production command in a fresh process, or replay a receipt."""
    with tempfile.TemporaryDirectory(prefix="induction-proof-", dir=scratch) as work:
        work = Path(work).resolve()
        (work / "probe.spx").write_bytes(source)
        command = [sys.executable, "-I", "-B", HERE / "verify_contracts.py"]
        command += ["--compiler", compiler, "--source", work / "probe.spx"]
        command += ["--scratch", work]
        if row.profile == "variant":
            command.append("--variant-induction")
        if prior is not None:
            (work / "prior.json").write_bytes(prior)
            command += ["--verify", work / "prior.json"]
        done = subprocess.run(
            [str(part) for part in command],
            stdin=subprocess.DEVNULL,
            capture_output=True,
            timeout=PROOF_TIMEOUT,
        )
    if done.returncode == 2 and not done.stdout:
        raise refusal(done.stderr)
    receipt = review.decode(done.stdout, review.MAX_REPORT)
    regression.require(
        not done.stderr and done.returncode == prove_body.EXIT[receipt["status"]],
        "unexpected verifier exit",
    )
    regression.require(prior is None or done.stdout == prior, "stale receipt")
    return done.stdout, receipt


def refuses(compiler, scratch, row, source, receipt):
    """Check that the verifier rejects a receipt with a changed source digest."""
    changed = dict(receipt, input=dict(receipt["input"], source="sha256:" + "0" * 64))
    try:
        prove(compiler, scratch, row, source, review.encode(changed))
    except Refused as error:
        return "stale receipt" in str(error)
    except subprocess.TimeoutExpired:
        # No refusal was observed, so the report stays incomplete.
        return False
    return False


def bind(row, receipt, source, *, graph=None, revision=None, compiler=None):
    """Refuse a receipt for any other source, graph, compiler or engine."""
    engine = "variant_induction" if row.profile == "variant" else "induction"
    wanted = dict(source=review.digest(source))
    for name, value in (("graph", graph), ("revision", revision), ("compiler", compiler)):
        if value is not None:
            wanted[name] = value
    regression.require(
        type(receipt) is dict
        and receipt.get("schema") == "semaprax.graph-contract-check.v1"
        and receipt.get("engine") == engine
        and receipt.get("runtime_limits_proved") is False
        and type(receipt.get("input")) is dict
        and all(receipt["input"].get(k) == v for k, v in wanted.items()),
        "mismatched receipt",
    )


def modeled(nodes, receipt, *, bitwise=False):
    """Join checked call sites to receipt obligations, refusing any gap."""
    sites, components, _ = induction.inventory(nodes, allow_bitwise=bitwise)
    rows = {r["id"]: r for r in receipt["functions"]}
    regression.require(rows.keys() == nodes.keys(), "receipt function coverage")
    found = []
    for key, calls in sites.items():
        regression.require(
            rows[key]["component"] == components[key], "receipt component drift"
        )
        obligations = [
            o for o in rows[key]["obligations"] if o["phase"] in ("decrease", "dependency")
        ]
        wanted = [
            ("decrease" if t in components[key] else "dependency", i, s, t)
            for i, (s, t) in enumerate(calls)
        ]
        regression.require(
            [(o["phase"], o["index"], o["clause"], o["target"]) for o in obligations]
            == wanted,
            "receipt call edge coverage",
        )
        for o in obligations:
            found.append(
                dict(
                    function=key,
                    index=o["index"],
                    site=o["clause"],
                    target=o["target"],
                    recursive=o["phase"] == "decrease",
                    component=components[key],
                    proof=o["status"],
                    reason=o["reason"],
                )
            )
    return found


class Recorder:
    """Record each concrete frame and the call sites that it entered."""

    def __init__(self, *args):
        super().__init__(*args)
        self.frames, self.active = [], []

    def call(self, key, args):
        frame = dict(function=key, args=list(args), reached=[], returned=False)
        if self.active:
            self.active[-1]["reached"].append(self.sites[-1])
        frame["depth"] = len(self.active) + 1
        self.frames.append(frame)
        self.active.append(frame)
        try:
            frame["value"] = super().call(key, args)
            frame["returned"] = True
            return frame["value"]
        finally:
            self.active.pop()


class ScalarRecorder(Recorder, induction_replay.BitwiseEvaluator):
    pass


class VariantRecorder(Recorder, variant_calls.WordEvaluator):
    max_active = variant_calls.MAX_ACTIVE


def evaluate(nodes, profile):
    """Run the entry in the solver-free evaluator. None means it hit a bound."""
    worker = (
        ScalarRecorder(nodes) if profile is None else VariantRecorder(nodes, profile.types)
    )
    try:
        result = call_eval.evaluate(nodes, ENTRY, [], worker=worker)
    except (induction_replay.Limit, call_eval.RecursionLimit):
        return None, worker.frames
    except ValueError as error:
        # The variant evaluator has no separate type for an exhausted step bound.
        if str(error) != STEP_LIMIT:
            raise
        return None, worker.frames
    return result, worker.frames


def decide(assumptions):
    solver = z3.Solver()
    solver.set(timeout=ops.SOLVER_TIMEOUT_MS, random_seed=0)
    solver.add(*assumptions)
    state = solver.check()
    if state == z3.unknown:
        why = solver.reason_unknown()
        late = any(word in why for word in ("timeout", "canceled", "resource"))
        raise ops.Inconclusive("timeout" if late else "unknown", why)
    return state == z3.sat


def holds(assumptions, goal):
    return not decide([*assumptions, z3.Not(goal)])


def constants(profile, kind, value):
    """Flatten one concrete argument in the lowerer's slot order."""
    if profile is None or kind not in profile.types:
        regression.require(type(value) in (bool, int), "unsupported concrete value")
        yield z3.BoolVal(value) if kind == "bool" else z3.BitVecVal(value, 64)
        return
    _, cases = profile.types[kind]
    yield z3.BitVecVal(list(cases).index(value.tag), 64)
    for tag, fields in cases.items():
        for field, t in fields.items():
            inactive = False if t == "bool" else 0
            item = value.fields[field] if tag == value.tag else inactive
            yield from constants(profile, t, item)


def compare_steps(nodes, profile, edges, frames, failure, *, bitwise=False):
    """Check every concrete frame against its production one-step lowering."""
    lowered, found, compared, skipped = {}, [], 0, 0
    proofs = {e["site"]: e for e in edges}
    for frame in frames:
        key = frame["function"]
        if key not in lowered:
            try:
                lowered[key] = (
                    induction_terms.lower(nodes, key, allow_bitwise=bitwise)
                    if profile is None
                    else induct_variants.lower(
                        nodes, key, profile.types, allow_bitwise=bitwise
                    )
                )
            except (ValueError, KeyError, TypeError, z3.Z3Exception) as error:
                raise ops.Unsupported(str(error)) from error
        terms, calls = lowered[key]
        actual = [
            c
            for p, v in zip(nodes[key]["params"], frame["args"], strict=True)
            for c in constants(profile, p["type_id"], v)
        ]
        given = [a == b for a, b in zip(terms.args, actual, strict=True)]
        label = f"{key}@{frame['depth']}"
        if not frame["returned"]:
            # Only the selecting step has a local fact. An outer frame saw a
            # callee fail, which its assumed summary excludes.
            depth, phase = len(failure["stack"]), failure["phase"]
            if frame["depth"] == depth:
                pairs = dict(requires=terms.pre, body=[terms.body], ensures=terms.post)
                value, safe = pairs[phase][failure["index"]]
                goal = safe if phase == "body" else z3.And(value, safe)
            elif frame["depth"] == depth - 1 and phase == "requires":
                goal = terms.body[1]
            else:
                skipped += 1
                continue
            compared += 1
            if not holds(given, z3.Not(goal)):
                found.append(f"model.{label}.failure")
            continue
        compared += 1
        reached = [c for c in calls if c["site"] in frame["reached"]]
        given += [c["summary"] for c in reached if "summary" in c]
        for call in calls:
            edge = proofs[call["site"]]
            entered = call["site"] in frame["reached"]
            if not holds(given, call["guard"] == z3.BoolVal(entered)):
                found.append(f"model.{label}.edge{edge['index']}")
            # A rejected descent has no proved claim to contradict.
            if entered and edge["recursive"] and edge["proof"] in ACCEPTED:
                if call["descent"] is None or not holds(given, call["descent"]):
                    found.append(f"model.{label}.descent{edge['index']}")
        facts = [z3.And(v, safe) for v, safe in (*terms.pre, *terms.post)]
        if not holds(given, z3.And(terms.body[1], *facts)):
            found.append(f"model.{label}.safety")
        (value,) = constants(None, nodes[key]["return_type_id"], frame["value"])
        if not decide([*given, terms.body[0] == value]):
            found.append(f"model.{label}.value")
    return dict(differences=found, compared=compared, outer_failures=skipped)


def lazy_sites(value):
    """List call sites below the right operand of a short-circuit operator."""
    if isinstance(value, list):
        return {s for item in value for s in lazy_sites(item)}
    if not isinstance(value, dict):
        return set()
    found = {s for item in value.values() for s in lazy_sites(item)}
    if value.get("kind") == "binary" and value.get("op") in ("&&", "||"):
        found |= {site for site, _ in induction.calls(value["right"])}
    return found


def rank_width(node, profile):
    """Count the signed components of one function's rank."""
    total = 0
    for param in node["params"]:
        t = param["type_id"]
        if t == "i64":
            total += 1
        elif profile is not None and t in profile.types:
            cases = profile.types[t][1].values()
            total += max([1, *(list(f.values()).count("i64") for f in cases)])
    return total


def observed_tags(nodes, profile, edges, frames, outcome):
    """Derive coverage from execution, independently of a row's labels."""
    tags = set()
    for frame in frames:
        key = frame["function"]
        recursive = [e for e in edges if e["function"] == key and e["recursive"]]
        if not recursive:
            continue
        entered = [e for e in recursive if e["site"] in frame["reached"]]
        missed = {e["site"] for e in recursive} - set(frame["reached"])
        if entered:
            tags.add("step")
            if rank_width(nodes[key], profile) > 1:
                tags.add("components")
            if any(len(e["component"]) > 1 for e in entered):
                tags.add("mutual")
        if frame["returned"]:
            if not entered:
                tags.add("base")
            if missed:
                tags.add("skip")
            if missed & lazy_sites(nodes[key]["body"]):
                tags.add("lazy")
    if any(e["reason"] == "rank rejected" for e in edges):
        tags.add("stalled")
    if outcome is None:
        tags.add("runtime-limit")
    elif outcome["kind"] == "failed":
        status = outcome["domain"], outcome["code"]
        names = {REQUIRES: "requires-failure", ENSURES: "ensures-failure"}
        arithmetic = status[0] == OVERFLOW[0]
        tags.add("arithmetic-failure" if arithmetic else names.get(status, "other"))
    return tags


def project(outcome):
    """Keep the value or exact status shared by all execution targets."""
    if outcome["kind"] == "returned":
        return dict(kind="returned", value=outcome["value"])
    status = outcome["status"]
    return backends.failed(status["domain_id"], status["code"])


def wanted(row):
    if type(row.expected) is tuple:
        return backends.failed(*row.expected)
    return dict(kind="returned", value=row.expected)


def differences(expected, engines):
    """Name each engine that differs from the independent fixed outcome."""
    found = []
    for name, actual in engines.items():
        if actual == expected:
            continue
        if actual["kind"] != expected["kind"]:
            field = "kind"
        else:
            field = "value" if expected["kind"] == "returned" else "status"
        found.append(f"{name}.{field}")
    return found


def proof_differences(row, receipt, failure):
    """Check the verdict and tie a refutation to this exact entry failure."""
    found = [] if receipt["status"] == row.proof else ["proof.status"]
    replays = [r for r in receipt["functions"] if "replay" in r]
    if row.proof != "refuted":
        # A rejected descent or a resource limit alone is no counterexample.
        return found + (["proof.replay"] if replays else [])
    entry = [r["replay"] for r in replays if r["id"] == ENTRY]
    if (
        len(entry) != 1
        or failure is None
        or entry[0]["args"] != []
        or entry[0]["failure"] != failure
        or (entry[0]["status"]["domain_id"], entry[0]["status"]["code"]) != row.expected
    ):
        found.append("proof.replay")
    return found


def trace(checker, work, source, revision):
    """Return the bound interpreter outcome and its complete clause events."""
    command = [checker.compiler, "interpret", "probe.spx", "--function", ENTRY]
    code, wire = regression.run(work, [*command, "--contract-trace"])
    if code not in (0, 1) or not wire:
        raise ops.Inconclusive("rejected", f"interpreter exit {code}")
    result = json.loads(wire)
    regression.require(
        result["schema"] == "semaprax.contract-trace.v1"
        and result["source"] == regression.framed(b"semaprax.interpret.source.v1", source)
        and result["revision"] == revision
        and result["function"] == ENTRY
        and result["dropped"] == 0
        and (work / "probe.spx").read_bytes() == source,
        "interpreter trace binding drift",
    )
    outcome = result["outcome"]
    if outcome["kind"] not in ("returned", "failed"):
        raise ops.Inconclusive("timeout", outcome["kind"])
    regression.require(
        code == int(outcome["kind"] == "failed"), "interpreter exit disagrees"
    )
    return outcome, result["events"]


def load(graph, variant):
    """Use the production inventory for the selected induction profile."""
    if variant:
        nodes, profile = exercise_variants.inventory(graph)
        regression.require(profile is not None, "expected variant signatures")
        return nodes, profile
    nodes, templates = call_inventory.inventory(
        graph,
        allow_bitwise=True,
        scalar_matches=graph.get("schema") == "semaprax.graph.v16",
    )
    regression.require(not templates, "expected ordinary scalar functions")
    return nodes, None


def execute(checker, scratch, row, prior=None):
    """Prove and run one trusted row. Record every target separately."""
    source = render(row)

    def record(status, target="interpreter", **extra):
        return dict(
            name=row.name,
            key=row.key,
            profile=row.profile,
            target=target,
            status=status,
            source=review.digest(source),
            **extra,
        )

    try:
        raw, _ = review.compile_snapshot(checker.compiler, source, checker.binary)
    except subprocess.TimeoutExpired:
        return [record("timeout", detail="compiler graph")]
    except ValueError as error:
        if "refused input" not in str(error):
            raise
        return [record("rejected", detail=str(error))]
    graph = review.decode(raw)
    try:
        wire, receipt = prove(checker.compiler, scratch, row, source, prior)
    except subprocess.TimeoutExpired:
        return [record("timeout", detail="verifier")]
    except Unadmitted as error:
        if prior is not None:
            raise
        return [record("unsupported", detail=str(error))]
    bind(
        row,
        receipt,
        source,
        graph=review.digest(raw),
        revision=graph["revision"],
        compiler=checker.binary,
    )
    facts = dict(
        program=source.decode(),
        group=row.group,
        receipt=receipt,
        receipt_digest=review.digest(wire),
    )
    reasons = {
        o["reason"] for r in receipt["functions"] for o in r["obligations"]
    }
    for reason, status in (
        ("unsupported summary or expression", "unsupported"),
        ("solver unknown", "unknown"),
    ):
        if reason in reasons:
            return [record(status, detail=reason, **facts)]
    try:
        nodes, profile = load(graph, row.profile == "variant")
        bitwise = prove_calls.uses_bitwise(nodes)
    except ValueError as error:
        return [record("unsupported", detail=str(error), **facts)]
    edges = modeled(nodes, receipt, bitwise=bitwise)
    execution, frames = evaluate(nodes, profile)
    reached = {site for f in frames for site in f["reached"]}
    facts.update(
        edges=[dict(e, reached=e["site"] in reached) for e in edges],
        frames=len(frames),
        expected=None if row.expected is None else wanted(row),
    )
    with tempfile.TemporaryDirectory(prefix="induction-run-", dir=scratch) as work:
        work = Path(work)
        (work / "probe.spx").write_bytes(source)
        try:
            if row.expected is None or execution is None:
                # Never build a program whose bounded evaluation did not finish.
                limit = regression.evaluate(
                    checker.compiler,
                    work,
                    source,
                    {"revision": graph["revision"]},
                    nodes[ENTRY],
                    [],
                )["outcome"]["kind"]
                found = proof_differences(row, receipt, None)
                if row.expected is not None or execution is not None:
                    found.append("evaluator.limit")
                if limit not in LIMITS:
                    found.append("interpreter.limit")
                tags = observed_tags(nodes, profile, edges, frames, None)
                found += [f"coverage.{t}" for t in sorted(row.covers - tags)]
                return [
                    record(
                        "disagreement" if found else "bounded",
                        differences=found,
                        actual=dict(kind=limit),
                        observed=sorted(tags),
                        **facts,
                    )
                ]
            steps = compare_steps(
                nodes, profile, edges, frames, execution["failure"], bitwise=bitwise
            )
            outcome, events = trace(checker, work, source, graph["revision"])
        except subprocess.TimeoutExpired:
            return [record("timeout", detail="interpreter", **facts)]
        except ops.Inconclusive as error:
            return [record(error.status, detail=error.detail, **facts)]
        except ops.Unsupported as error:
            return [record("unsupported", detail=str(error), **facts)]
    failure = execution["failure"]
    actual = project(outcome)
    evaluator = project(execution["outcome"])
    found = differences(wanted(row), dict(evaluator=evaluator, interpreter=actual))
    found += proof_differences(row, receipt, failure) + steps["differences"]
    if review.encode(events) != review.encode(execution["events"]):
        found.append("interpreter.events")
    if outcome["kind"] == "failed" and review.encode(outcome) != review.encode(
        execution["outcome"]
    ):
        found.append("interpreter.full_status")
    if (failure and (failure["function"], failure["phase"])) != row.site:
        found.append("evaluator.site")
    tags = observed_tags(nodes, profile, edges, frames, evaluator)
    found += [f"coverage.{t}" for t in sorted(row.covers - tags)]
    clauses = [e for e in events if e["outcome"] != "passed"]
    reports = [
        record(
            "disagreement" if found else "agreed",
            differences=found,
            actual=actual,
            observed=sorted(tags),
            steps=steps,
            # A body fault has no clause event, so only its status is observed.
            failure_site=dict(evaluator=failure, interpreter_clauses=clauses),
            **facts,
        )
    ]
    for lane, host in checker.hosts.items():
        ran = backends.execute(lane, checker.compiler, host, source)
        status, extra = ran["kind"], []
        if status in ("returned", "failed"):
            extra = differences(wanted(row), {lane: ran})
            status = "disagreement" if extra else "agreed"
        reports.append(
            record(status, lane, differences=extra, expected=wanted(row), actual=ran)
        )
    return reports


def coverage_gaps(records):
    """Require every edge and base case of each proved group to have run."""
    edges, bases = {}, {}
    for r in records:
        if r["target"] != "interpreter" or BY_NAME[r["name"]].proof != "proved":
            continue
        if "edges" not in r:
            continue
        ran = r["status"] == "agreed"
        for e in r["edges"]:
            if e["recursive"]:
                key = (r["group"], f"{r['key']}:{e['function']}:{e['index']}->{e['target']}")
                edges[key] = edges.get(key, False) or (ran and e["reached"])
        bases.setdefault((r["group"], r["key"]), False)
        if ran and "base" in r["observed"]:
            bases[r["group"], r["key"]] = True
    return sorted(
        [f"unreached edge {key}" for (_, key), ran in edges.items() if not ran]
        + [f"unreached base {key}" for (_, key), ran in bases.items() if not ran]
    )


def table(records):
    counts = {}
    for r in records:
        cell = counts.setdefault(r["profile"], {}).setdefault(r["target"], {})
        cell[r["status"]] = cell.get(r["status"], 0) + 1
    return counts


def choose(selected):
    rows = [r for r in CASES if not selected or r.name in selected]
    regression.require(
        rows and set(selected) <= BY_NAME.keys(), "unknown induction case"
    )
    return rows


def host_ids(checker):
    return {lane: regression.file_digest(host) for lane, host in checker.hosts.items()}


def runner_ids():
    return {name: regression.file_digest(HERE / name) for name in RUNNER}


def digests(value, path=()):
    """List every leaf of a nested tool inventory with its key path."""
    if type(value) is not dict:
        yield path, value
        return
    for key, item in value.items():
        yield from digests(item, (*path, key))


def verifier_ids(records):
    """Require one tool set per profile and one digest per shared tool.

    The verifier adds induct_variants.py to variant receipts only, so whole
    inventories from different profiles are not comparable.
    """
    tools, limits, shared = {}, {}, {}
    for r in records:
        profile, receipt = r["profile"], r["receipt"]
        regression.require(
            tools.setdefault(profile, receipt["tools"]) == receipt["tools"]
            and all(
                shared.setdefault(path, value) == value
                for path, value in digests(receipt["tools"])
            ),
            "verifier tool drift",
        )
        regression.require(
            limits.setdefault(profile, receipt["limits"]) == receipt["limits"],
            "verifier limit drift",
        )
    return tools, limits


def run(checker, scratch, selected=(), priors=None):
    rows = choose(selected)
    inventory = check()
    regression.require(not inventory["problems"], "; ".join(inventory["problems"]))
    hosts, runner = host_ids(checker), runner_ids()
    records = []
    for row in rows:
        records += execute(checker, scratch, row, (priors or {}).get(row.name))
    receipts = [r for r in records if "receipt" in r]
    verifier, limits = verifier_ids(receipts)
    refused = False
    if receipts:
        first = BY_NAME[receipts[0]["name"]]
        refused = refuses(
            checker.compiler, scratch, first, render(first), receipts[0]["receipt"]
        )
    regression.require(
        host_ids(checker) == hosts
        and regression.file_digest(checker.compiler) == checker.binary
        and runner_ids() == runner,
        "tool drift",
    )
    totals = dict.fromkeys((*ops.STATUSES, "bounded"), 0)
    for r in records:
        totals[r["status"]] += 1
    gaps = [] if selected else coverage_gaps(records)
    complete = (
        refused and not gaps and totals["agreed"] + totals["bounded"] == len(records)
    )
    status = "selection_agreed" if selected else "agreed"
    if not complete:
        status = "disagreement" if totals["disagreement"] else "incomplete"
    return dict(
        schema=SCHEMA,
        authority="none",
        status=status,
        runtime_limits_proved=False,
        tools=dict(
            compiler=checker.binary,
            hosts=hosts,
            runner=runner,
            python=sys.version.split()[0],
            solver=z3.get_version_string(),
            # Keyed by profile, like solver_limits below.
            verifier=verifier,
        ),
        solver_limits=limits,
        evaluator_limits=dict(
            scalar_frames=induction_replay.MAX_DEPTH,
            scalar_steps=induction_replay.MAX_STEPS,
            variant_frames_per_function=variant_calls.MAX_ACTIVE,
            variant_steps=VARIANT_STEPS,
        ),
        failure_sites=dict(
            evaluator="function, phase, clause index and call path",
            interpreter="contract clause events; status only for a body fault",
            native="status only",
            wasm="status only",
        ),
        inventory=inventory,
        selection=list(selected),
        targets=["interpreter", *checker.hosts],
        totals=totals,
        coverage=table(records),
        coverage_gaps=gaps,
        mismatched_receipt_refused=refused,
        rows=records,
    )


def replay(checker, scratch, wire):
    """Regenerate a whole report. Recorded programs are compared, never run."""
    report = review.decode(wire)
    regression.require(
        type(report) is dict
        and report.get("schema") == SCHEMA
        and type(report.get("rows")) is list
        and type(report.get("selection")) is list
        and report.get("targets") == ["interpreter", *checker.hosts],
        "expected an induction report for the same targets",
    )
    rows = {r.name: r for r in choose(report["selection"])}
    priors = {}
    for item in report["rows"]:
        row = rows.get(item["name"])
        regression.require(
            row is not None and item["source"] == review.digest(render(row)),
            "recorded source drift",
        )
        if "receipt" in item:
            regression.require(
                row.name not in priors and item["program"].encode() == render(row),
                "recorded source drift",
            )
            bind(row, item["receipt"], render(row), compiler=checker.binary)
            priors[row.name] = review.encode(item["receipt"])
    current = run(checker, scratch, report["selection"], priors)
    regression.require(review.encode(current) == wire, "stale induction report")
    return current


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--compiler", type=Path)
    parser.add_argument("--scratch", type=Path, help="existing private directory")
    parser.add_argument("--native", type=Path, metavar="CLANG")
    parser.add_argument("--wasm", type=Path, metavar="NODE")
    parser.add_argument("--only", action="append", default=[], metavar="CASE")
    parser.add_argument("--inventory", action="store_true")
    parser.add_argument("--replay", type=Path, metavar="REPORT")
    args = parser.parse_args(argv)
    hosts = {
        name: getattr(args, name) for name in backends.LANES if getattr(args, name)
    }
    if args.inventory:
        if args.compiler or args.scratch or args.only or args.replay or hosts:
            parser.error("--inventory runs alone")
        result = check()
        sys.stdout.buffer.write(review.encode(result))
        return 3 if result["problems"] else 0
    if not args.compiler or not all(
        p.is_absolute() and p.is_file() for p in (args.compiler, *hosts.values())
    ):
        parser.error("supply absolute paths to the compiler and any hosts")
    if not args.scratch or not args.scratch.is_absolute() or not args.scratch.is_dir():
        parser.error("supply an existing absolute --scratch directory")
    if args.replay and args.only:
        parser.error("--replay selects its own cases")
    saved = tempfile.tempdir
    try:
        tempfile.tempdir = str(args.scratch)
        checker = ops.Checker(args.compiler, hosts=hosts)
        if args.replay:
            report = replay(
                checker, args.scratch, review.read(args.replay, review.MAX_GRAPH)
            )
        else:
            report = run(checker, args.scratch, args.only)
    except (
        ValueError,
        KeyError,
        TypeError,
        OSError,
        subprocess.SubprocessError,
    ) as error:
        print(f"induction operations: {error}", file=sys.stderr)
        return 2
    finally:
        tempfile.tempdir = saved
    sys.stdout.buffer.write(review.encode(report))
    return {"disagreement": 1, "incomplete": 3}.get(report["status"], 0)


if __name__ == "__main__":
    sys.exit(main())
