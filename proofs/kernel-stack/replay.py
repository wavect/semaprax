"""Rebuild, execute and validate complete scalar Core Wasm modules against Kernel-0."""

import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import artifacts  # noqa: E402
from core import ranks, trace, witness  # noqa: E402
from reify import reify  # noqa: E402

PARTS = [
    HERE.parent / "kernel0-lean/Kernel0.lean",
    HERE.parent / "wasm-arithmetic/Host.lean",
    *(
        HERE / (name + ".lean")
        for name in "Eval Bindings Source Lower Check Encoding Module Execute Render Agreement".split()
    ),
    *(
        HERE / "core" / (name + ".lean")
        for name in "Wire Numeric Inline Machine Depth Decode Raw Fuel Joint Relation Blocks Layout Table Compose Primitives Scope BlockRuns Call Export Simulation Certified Budget DepthSpec Stable StableCall Ranked Domain Admission Finite Allocate Selection Build Total".split()
    ),
]
CASES = "add allcmp calls choice contracts countdown divide ensures entry first lazy locals mixed mul neg ordered rem requires second signed sub".split()
TARGET = ("--target", "wasm", "--certify")
FUEL = 256
LIMIT = 1 << 20


def need(ok, message):
    if not ok:
        raise ValueError(message)


def read(path, maximum=LIMIT):
    need(path.is_file() and not path.is_symlink(), "regular file required")
    with path.open("rb") as stream:
        data = stream.read(maximum + 1)
    need(0 < len(data) <= maximum, "input limit")
    return data


def sha(data):
    return hashlib.sha256(data).hexdigest()


def unique(pairs):
    need(len(dict(pairs)) == len(pairs), "duplicate field")
    return dict(pairs)


def run(work, *argv, timeout=60):
    p = subprocess.run(
        argv,
        cwd=work,
        stdin=subprocess.DEVNULL,
        capture_output=True,
        timeout=timeout,
        env=dict(HOME=str(work), TMPDIR=str(work), PATH="/usr/bin:/bin", LC_ALL="C"),
    )
    if p.returncode or p.stderr:
        detail = p.stderr or p.stdout
        i = max(detail.find(b"error") - 68, 0)
        raise ValueError(f"{Path(argv[0]).name} failed: {detail[i : i + 1000]!r}")
    need(len(p.stdout) <= 8 * LIMIT, "command output limit")
    return p.stdout


def array(items):
    return "[" + ",".join(map(str, items)) + "]"


def term(t):
    kind = t[0]
    if kind == "i":
        return f"(.intLit ({t[1]}))"
    if kind == "b":
        return f"(.boolLit {str(t[1]).lower()})"
    if kind == "var":
        return f"(.var {t[1]})"
    if kind == "call":
        return f"(.call {t[1]} {array(map(term, t[2]))})"
    if kind in ("arith", "cmp"):
        return f"(.{kind} .{t[1]} {term(t[2])} {term(t[3])})"
    need(kind in ("and", "or", "neg", "not", "ite", "letIn"), "unknown expression")
    return f"(.{kind} {' '.join(map(term, t[1:]))})"


def function(fn):
    ty = {"i64": ".int", "bool": ".bool"}
    return (
        "⟨"
        + array(ty[t] for t in fn["params"])
        + ","
        + ty[fn["ret"]]
        + ","
        + ",".join(
            [
                term(fn["body"]),
                array(map(term, fn["requires"])),
                array(map(term, fn["ensures"])),
            ]
        )
        + "⟩"
    )


def alteration(raw, functions):
    # Modify a literal or a comparison without changing the operand types.
    for i, fn in enumerate(functions):
        body = fn["code"]
        pos = raw.rfind(artifacts.PROLOGUE + body)
        need(pos >= 0, "missing framed code")
        for j, byte in enumerate(body):
            if byte not in (0x42, 0x41, 0x46, 0x47, 0x51, 0x52, 0x53, 0x55, 0x57, 0x59):
                continue
            move = int(byte in (0x42, 0x41))
            if j + move >= len(body):
                continue
            index = pos + len(artifacts.PROLOGUE) + j + move
            replacement = (
                raw[index] ^ 1
                if move
                else {70: 71, 71: 70, 81: 82, 82: 81, 83: 85, 85: 83, 87: 89, 89: 87}[
                    byte
                ]
            )
            changed = raw[:index] + bytes([replacement]) + raw[index + 1 :]
            try:
                revised = artifacts.decode(changed)
            except ValueError:
                continue
            if len(revised) == len(functions) and revised[i]["code"] != body:
                return index, replacement
    # Some expressions consist only of local reads and calls. Change an
    # import name in this case, retaining its original signature.
    return raw.index(b"spx_add") + 4, ord("z")


def spelling(name):
    need(
        type(name) is str and re.fullmatch(r"(auto:)?[a-zA-Z0-9_.-]+", name),
        "unsupported name",
    )
    return '"' + name + '"'


def names(fn):
    params = array(spelling(p["name"]) for p in fn["params"])
    locals_ = array(spelling(s["binding"]["name"]) for s in fn["body"]["statements"])
    return (
        "⟨"
        + ",".join([spelling(fn["id"]), spelling(fn["name"]), params, locals_])
        + "⟩"
    )


def observation(row):
    def number(n):
        need(type(n) is int, "trace integer")
        return f"({n})"

    def event(slot, args, value):
        result = "none" if value is None else "some " + number(value)
        return "⟨" + ",".join([number(slot), array(map(number, args)), result]) + "⟩"

    out = row["outcome"]
    if "value" in out:
        status = ".returned " + number(int(out["value"]))
    elif out["status"]["domain_id"] == "semaprax.runtime.v1":
        status = ".depthLimit"
    elif out["status"]["domain_id"] == "semaprax.contract.v1":
        status = ".contract " + number(out["status"]["code"])
    else:
        status = ".arithmetic " + number(out["status"]["code"])
    return (
        "⟨"
        + ",".join(
            [status, number(row["depth"]), array(event(*e) for e in row["events"])]
        )
        + "⟩"
    )


def rank_proof(program, main):
    ranked = ranks.witness(program, main)
    if not ranked:
        return ""
    return (
        ranked
        + f"""
theorem beforeMeasurement (r : Result) (ev : Eval program [] (.call {main} []) r) :
    ∃ o, Bridge.MatchesResult r o ∧ ∃ k, ∀ n ≥ k, ∀ d, CoreBytes.runFile file n d = some o :=
  Bridge.ranked_sound structural hasEntry ranked ev
theorem automatic :
    ∃ r o, Eval program [] (.call {main} []) r ∧ Reaches program (.call {main} []) r ∧
      Bridge.MatchesResult r o ∧ ∃ k, ∀ n ≥ k, ∀ d, CoreBytes.runFile file n d = some o :=
  Bridge.Build.totalFile admitted ranked generated
#print axioms beforeMeasurement
#print axioms automatic
"""
    )


def plain_proof(program, main, raw, row, ranked):
    """The same statements for the module of a build without `--certify`."""
    automatic = f"""
theorem plainAutomatic :
    ∃ r o, Eval program [] (.call {main} []) r ∧ Reaches program (.call {main} []) r ∧
      Bridge.MatchesResult r o ∧ ∃ k, ∀ n ≥ k, ∀ d, CoreBytes.runFile plain n d = some o :=
  Bridge.Build.totalFile admitted ranked plainGenerated
#print axioms plainAutomatic
"""
    return f"""
def plain : Bytes := {array(raw)}
theorem plainGenerated :
    CoreBytes.decode plain = some (Bridge.Build.image program {main} true) := by rfl
def plainReport : CoreBytes.Observation := {observation(row)}
theorem plainCertified : CoreBytes.runFile plain {FUEL} 0 = some plainReport ∧
    ∀ r, Eval program [] (.call {main} []) r → Bridge.MatchesResult r plainReport :=
  have seen : CoreBytes.runFile plain {FUEL} 0 = some plainReport := by decide
  ⟨seen, Bridge.measured (Bridge.Build.boundFile admitted plainGenerated) hasEntry seen
    (out := result) (by decide)⟩
#print axioms plainCertified
{automatic if ranked else ""}"""


def proof(i, program, main, raw, row, edit, source, graph, plain=None):
    outcome = row["outcome"]
    artifacts.outcome(json.dumps(outcome, separators=(",", ":")).encode())
    if "value" in outcome:
        expected = f".inr (.i ({int(outcome['value'])}))"
    else:
        status = outcome["status"]
        kind = {
            "semaprax.arithmetic.v1": "arithmetic",
            "semaprax.contract.v1": "contract",
        }.get(status["domain_id"])
        need(kind, "outside the fault model")
        expected = f".inl (.{kind} {int(status['code'])})"
    layout = witness.witness(program, main)
    j, replacement = edit
    # Change the unsigned guard comparison to the signed opcode.
    comparison = raw.index(artifacts.PROLOGUE) + artifacts.PROLOGUE.index(0x4B)
    labels = array(names(f) for f in graph["nodes"] if f["kind"] == "function")
    module = spelling(graph["module"])
    return f"""
namespace StackCase{i}
open Kernel0 KernelStack
set_option maxRecDepth 8192
set_option maxHeartbeats 5000000
def program : Prog := {array(map(function, program))}
def labels : List Names := {labels}
def source : Bytes := {array(source)}
def file : Bytes := {array(raw)}
{layout}
theorem admitted : Bridge.admit program {main} = true := by decide
theorem generated : CoreBytes.decode file = some (Bridge.Build.image program {main}) := by rfl
theorem built : Bridge.Build.buildImage program {main} = CoreBytes.decode file := by
  simp [Bridge.Build.buildImage, admitted, generated]
{rank_proof(program, main)}
def result : Sum Fault Val := {expected}
def report : CoreBytes.Observation := {observation(row)}
theorem executed : CoreBytes.runFile file {FUEL} 0 = some report := by decide
theorem consistent : CoreBytes.normalize result = some report.status := by decide
theorem printed : render {FUEL} {module} labels program = some source := by decide
theorem emitted : moduleBytes program {main} {FUEL} (compileProgram program) = some file := by decide
theorem evaluated : evaluateMain program {main} {FUEL} = some result := by decide
theorem ran : executeMain (compileProgram program) {main} {FUEL} = some result := by decide
theorem correct : Agreement program {main} {FUEL} {module} labels source file result :=
  agree (by decide) printed emitted ran evaluated
theorem joint : CoreBytes.Verified program {main} {FUEL} {module} labels source file result report :=
  CoreBytes.confirm correct consistent executed
theorem certified : Bridge.Certified program {main} {FUEL} {module} labels source file result report :=
  Bridge.certify joint structural hasEntry
theorem refused : moduleBytes program {main} {FUEL} (compileProgram program) ≠ some (file.set {j} {replacement}) := by
  decide
theorem drift : render {FUEL} {module} labels program ≠ some (source ++ [10]) := by
  decide
theorem badGuard : (CoreBytes.decode (file.set {comparison} 74)).isNone = true := by decide
theorem wrongLimit : (CoreBytes.decode (file.set {comparison - 2} 129)).isNone = true := by decide
#print axioms correct
#print axioms joint
#print axioms structural
#print axioms built
#print axioms certified
#print axioms refused
#print axioms drift
#print axioms badGuard
#print axioms wrongLimit
{plain_proof(program, main, *plain, bool(ranks.witness(program, main))) if plain else ""}
end StackCase{i}
""".encode()


def build(args, root, i, source):
    work = root / str(i)
    work.mkdir()
    path = work / "case.spx"
    path.write_bytes(source)
    run(work, args.compiler, "fmt", path.name, "--check")
    graph = run(work, args.compiler, "graph", path.name)
    parsed = json.loads(graph, object_pairs_hook=unique)
    program = reify(parsed)
    # The source model prints the module that calls the host for all arithmetic.
    # The plain module computes inline and is checked against the same source.
    run(work, args.compiler, "build", path.name, *TARGET, "-o", "web")
    module = work / "web/app.wasm"
    runtime = module.with_name("semaprax.js")
    raw = read(module)
    js = read(runtime)
    run(work, args.compiler, "build", path.name, *TARGET[:2], "-o", "plain")
    plain_module = work / "plain/app.wasm"
    plain = read(plain_module)
    if args.artifact:
        need(read(args.artifact) in (raw, plain), "artifact differs from both builds")
    functions, main = artifacts.parse(raw)
    need(
        len(functions) == len(program) and program[main]["id"] == parsed["entrypoint"],
        "function inventory or entry",
    )
    for f, fn in zip(program, functions, strict=True):
        need(
            f["params"] == fn["params"] and f["ret"] == fn["ret"], "function signature"
        )
    need(len(artifacts.decode(plain)) == len(program), "plain function inventory")
    row = trace.observe(args.node, work, module)
    plain_row = trace.observe(args.node, work, plain_module)
    need(
        all(plain_row[key] == row[key] for key in ("outcome", "depth")),
        "plain and certified builds disagree",
    )
    edit = alteration(raw, functions)
    chunk = proof(i, program, main, raw, row, edit, source, parsed, (plain, plain_row))
    need(
        read(path) == source
        and read(module) == raw
        and read(plain_module) == plain
        and read(runtime) == js,
        "build drift",
    )
    return chunk, dict(
        source=sha(source),
        graph=sha(graph),
        module=sha(raw),
        plain=dict(module=sha(plain), events=plain_row["events"]),
        runtime=sha(js),
        entry=main,
        functions=[f["id"] for f in program],
        ranked=bool(ranks.witness(program, main)),
        **row,
        edit=[edit[0], raw[edit[0]], edit[1]],
    )


def audit(output, n, ranked=(), start=0):
    names = [
        "KernelStack." + x
        for x in (
            "subst_cons",
            "call_lift",
            "call_fault",
            "source_steps",
            "simulate",
            "simulateArgs",
            "validated",
            "eventual",
            "run_unique",
            "eval_unique",
            "agree",
        )
    ]
    names += [
        "CoreBytes." + name
        for name in (
            "imported_binary",
            "imported_unary",
            "Inline.binary",
            "Inline.unary",
            "guard_result",
            "restore",
            "independent",
            "file_reset",
            "moreFuel",
            "confirm",
        )
    ]
    names += [
        "Bridge." + name
        for name in [
            "negateBlock",
            "binaryBlock",
            "Runs.chain",
            "Runs.sticky",
            "pushI",
            "pushB",
            "binary",
            "unary",
            "compareI",
            "compareB",
            "invert",
            "selectArm",
            "localRead",
            "localBind",
            "callFrame",
            "table",
            "simulation",
            "exported",
            "program_sound",
            "measured",
            "certify",
            "graphBudget",
            "stableCall",
            "rankedCall",
            "ranked_sound",
            "typeOfExpr_iff",
            "typesOfArgs_iff",
            "admit_iff",
            "Termination.finite_function",
            "finite_entry",
            "Build.selection",
            "Build.located",
            "Build.aligned",
            "Build.linked",
            "Build.wrapper",
            "Build.accepted",
            "exportedImage",
            "rankedImage",
            "Build.total",
            "Build.boundFile",
            "Build.totalFile",
        ]
    ]
    names += [
        f"StackCase{i}.{name}"
        for i in range(start, start + n)
        for name in (
            *(["beforeMeasurement", "automatic"] if i in ranked else []),
            "correct",
            "joint",
            "structural",
            "built",
            "certified",
            "refused",
            "drift",
            "badGuard",
            "wrongLimit",
            "plainCertified",
            *(["plainAutomatic"] if i in ranked else []),
        )
    ]
    inventory = {}
    for line in output.decode().splitlines():
        m = re.fullmatch(
            r"'([.\w]+)' (?:does not depend on any axioms|depends on axioms: \[([^\]]+)\])",
            line,
        )
        need(m and m[1] not in inventory, "unexpected Lean output: " + line[:120])
        axioms = m[2].split(", ") if m[2] else []
        need(
            set(axioms) <= {"propext", "Classical.choice", "Quot.sound"},
            "unapproved axiom",
        )
        inventory[m[1]] = axioms
    need(
        [
            key
            for key in inventory
            if key.startswith(("KernelStack.", "CoreBytes.", "Bridge.", "StackCase"))
        ]
        == names,
        "proof inventory",
    )
    return inventory


def check_groups(lean, work, common, cases, ranked):
    # Reload the same general proofs for each group so Lean can release
    # the reduction caches for large literal modules between processes.
    checked, groups = {}, []
    baseline = None
    for start in range(0, len(cases), 6):
        batch = cases[start : start + 6]
        content = b"\n".join([common, *batch])
        proof_file = work / f"KernelStack{start}.lean"
        proof_file.write_bytes(content)
        output = run(work, lean, "-j1", proof_file.name, timeout=420)
        need(read(proof_file, 8 * LIMIT) == content, "proof drift")
        current = audit(output, len(batch), ranked, start)
        shared = {k: v for k, v in current.items() if not k.startswith("StackCase")}
        if baseline is None:
            baseline = shared
        need(shared == baseline, "inconsistent shared declarations")
        checked.update(current)
        groups.append(dict(start=start, count=len(batch), proof=sha(content)))
    need(groups, "empty proof set")
    return checked, groups


def replay(args):
    tools = [args.compiler, args.lean, args.node, Path(sys.executable)]
    need(
        all(f.is_absolute() and f.is_file() for f in tools)
        and args.scratch.is_absolute()
        and args.scratch.is_dir(),
        "absolute tools and scratch",
    )
    need(not args.artifact or args.source, "artifact requires source")
    sources = (
        [args.source] if args.source else [HERE / "cases" / (k + ".spx") for k in CASES]
    )
    inputs = [
        *tools,
        *PARTS,
        HERE / "replay.py",
        HERE / "artifacts.py",
        HERE / "reify.py",
        HERE / "core/trace.py",
        trace.SCRIPT,
        HERE / "core/witness.py",
        HERE / "core/ranks.py",
        artifacts.RUNTIME,
        *sources,
    ]
    if args.artifact:
        inputs.append(args.artifact)

    def pins():
        result = {}
        for i, path in enumerate(inputs):
            with path.open("rb") as stream:
                result[f"{i}:{path.name}"] = hashlib.file_digest(
                    stream, "sha256"
                ).hexdigest()
        return result

    prior = read(args.verify) if args.verify else None
    ids = pins()
    with tempfile.TemporaryDirectory(dir=args.scratch) as root:
        work = Path(root)
        version = run(work, args.lean, "--version").decode().strip()
        need(version.startswith("Lean (version 4.34.0,"), "unexpected Lean")
        common = b"\n".join(map(read, PARTS))
        chunks = []
        rows = []
        for i, path in enumerate(sources):
            chunk, row = build(args, work, i, read(path, 65536))
            chunks.append(chunk)
            rows.append(row)
        if not args.source:
            codes = {
                (s["domain_id"].split(".")[1], s["code"])
                for s in (r["outcome"].get("status") for r in rows)
                if s
            }
            need(
                codes
                == {("arithmetic", code) for code in range(1, 9)}
                | {("contract", 1), ("contract", 2)},
                "failure coverage",
            )
        ranked = {i for i, row in enumerate(rows) if row["ranked"]}
        if not args.source:
            need(
                ranked == {i for i, name in enumerate(CASES) if name != "countdown"},
                "rank coverage",
            )
        checked, groups = check_groups(args.lean, work, common, chunks, ranked)
        need(pins() == ids, "input drift")
    evidence = dict(
        schema="semaprax.kernel-stack.v5",
        pins=ids,
        cases=rows,
        lean=dict(version=version, groups=groups, axioms=checked),
    )
    wire = (json.dumps(evidence, sort_keys=True, separators=(",", ":")) + "\n").encode()
    need(prior is None or wire == prior == read(args.verify), "stale receipt")
    return wire


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "lean", "node", "scratch", "source", "artifact", "verify"):
        parser.add_argument(
            "--" + name,
            type=Path,
            required=name in ("compiler", "lean", "node", "scratch"),
        )
    try:
        sys.stdout.buffer.write(replay(parser.parse_args()))
    except (
        OSError,
        ValueError,
        KeyError,
        TypeError,
        IndexError,
        RecursionError,
        subprocess.TimeoutExpired,
    ) as exc:
        sys.exit(f"refused: {exc}")
