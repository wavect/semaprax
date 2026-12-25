"""Check single programs that print literals and `i64` values without texts.

Lean compares the source text, the results and streams of both sides and the bytes
of the module. Node runs the package. The theorem is about one file at a time.
"""

import argparse
import json
from pathlib import Path
import re
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
import artifacts  # noqa: E402
from core import trace  # noqa: E402
from reify import EFFECTS, reify  # noqa: E402
import replay as scalar  # noqa: E402
from replay import array, need, observation, read, run, sha, spelling, term  # noqa: E402

PARTS = [
    HERE.parents[1] / "kernel0-lean/Kernel0.lean",
    HERE.parents[1] / "wasm-arithmetic/Host.lean",
    *(HERE.parent / (n + ".lean") for n in "Eval Bindings Source Render".split()),
    *(
        HERE.parent / "core" / (n + ".lean")
        for n in "Wire Numeric Machine Depth Decode Raw Fuel".split()
    ),
    *(HERE / (n + ".lean") for n in "Say Page Heard".split()),
]
SCRIPT = HERE / "run.mjs"
CASES = "pieces streams nested fault broken".split()
# `semaprax.js` of a package with these two imports, with `@` for the module digest.
RUNTIME_SHA256 = "253392b942ba8f9e37353d91e36d265ca05f5d74c5caa6ad30244d6c041ddcf2"
FUEL = scalar.FUEL
THEOREMS = [
    "KernelStack.silent_eval",
    "KernelStack.say_more",
    "CoreBytes.perform_more",
    "CoreBytes.perform_reset",
    "CoreBytes.hear",
]
PROVED = "certified plainCertified altered countless drift".split()


def message(m):
    if m[0] == "text":
        return f"(.text {array(m[1])})"
    if m[0] == "number":
        return f"(.number {term(m[1])})"
    if m[0] == "join":
        return f"(.join {message(m[1])} {message(m[2])})"
    parts = (
        f".inl {array(p)}" if kind == "text" else f".inr {term(p)}" for kind, p in m[1]
    )
    return f"(.format {array(parts)})"


def talk(body):
    statements, tail = body[1:] if body[0] == "talk" else ([], body)
    text = f"(.done {term(tail)})"
    for s in reversed(statements):
        if s[0] == "print":
            flags = " ".join(str(flag).lower() for flag in s[1:3])
            text = f"(.print {flags} {message(s[3])} {text})"
        else:
            text = f"(.bind {term(s)} {text})"
    return text


def function(fn):
    # Only the body differs from the functions of the other certifier.
    ty = {"i64": ".int", "bool": ".bool"}
    clauses = [array(map(term, fn[k])) for k in ("requires", "ensures")]
    params = array(ty[t] for t in fn["params"])
    return "⟨" + ",".join([params, ty[fn["ret"]], talk(fn["body"]), *clauses]) + "⟩"


def effects(items):
    need(set(items) <= EFFECTS, "effects")
    return array(map(spelling, items))


def label(fn):
    statements = fn["body"].get("statements", [])
    written = [
        s["binding"]["name"]
        for s in statements
        if s["binding"]["type_id"] in ("i64", "bool")
    ]
    params = [p["name"] for p in fn["params"]]
    names = [
        spelling(fn["id"]),
        spelling(fn["name"]),
        *(array(map(spelling, x)) for x in (params, written)),
    ]
    return "⟨⟨" + ",".join(names) + "⟩," + effects(fn["effects"]) + "⟩"


def observe(node, work, module):
    raw = read(module)
    runtime = read(module.with_name("semaprax.js"))
    digest = sha(raw).encode()
    need(
        runtime.count(digest) == 1
        and sha(runtime.replace(digest, b"@")) == RUNTIME_SHA256,
        "emitted runtime drift",
    )
    with tempfile.TemporaryDirectory(dir=work) as scratch:
        directory = Path(scratch)
        for name, data in {
            "app.wasm": raw,
            "exposed.wasm": trace.with_depth(raw),
            "semaprax.mjs": runtime,
            SCRIPT.name: SCRIPT.read_bytes(),
        }.items():
            (directory / name).write_bytes(data)
        row = json.loads(run(directory, node, SCRIPT.name))
    artifacts.outcome(json.dumps(row["outcome"], separators=(",", ":")).encode())
    for event in row["events"]:
        event[1] = [trace.signed(arg) for arg in event[1]]
        if event[2] is not None:
            event[2] = trace.signed(event[2])
    return row


def result(row):
    out = row["outcome"]
    if "value" in out:
        return f".ok (.i ({int(out['value'])}))"
    status = out["status"]
    kind = {
        "semaprax.arithmetic.v1": "arithmetic",
        "semaprax.contract.v1": "contract",
    }.get(status["domain_id"])
    need(kind, "outside the fault model")
    return f".error (.{kind} {int(status['code'])})"


def literal(raw):
    """The offsets of the word and of the count of the first literal print."""
    # `call 7` directly after `i32.const count` occurs only in a literal print.
    for m in re.finditer(rb"\x41([\x01-\x08\x11-\x18])\x10\x07", raw):
        for size in range(1, 11):
            start = m.start() - size
            if raw[start - 1] == 0x42 and size == next(
                (i + 1 for i, b in enumerate(raw[start : m.start()]) if b < 128), 0
            ):
                return start, m.start() + 1
    raise ValueError("no literal print")


def proof(i, program, main, source, graph, builds):
    labels = array(label(f) for f in graph["nodes"] if f["kind"] == "function")
    module, permits = spelling(graph["module"]), effects(graph["permits"])
    (raw, row), (plain, plain_row) = builds
    word, count = literal(raw)
    output = f"⟨{array(row['stdout'])},{array(row['stderr'])}⟩"

    def heard(name, file, report):
        return f"""
theorem {name} : Heard program {main} {FUEL} {module} {permits} labels source {file} answered output :=
  hear printed (by decide) said
    (show performFile {file} {FUEL} 0 = some {report} by decide)
    (by decide) (by decide) (by decide) (by decide)
#print axioms {name}
"""

    return f"""
namespace PrintCase{i}
open Kernel0 KernelStack CoreBytes
set_option maxRecDepth 8192
set_option maxHeartbeats 5000000
def program : List TalkFun := {array(map(function, program))}
def labels : List Label := {labels}
def source : Bytes := {array(source)}
def file : Bytes := {array(raw)}
def plain : Bytes := {array(plain)}
def answered : Result := {result(row)}
def output : Output := {output}
def report : Observation := {observation(row)}
def plainReport : Observation := {observation(plain_row)}
def written : Written := match say program {FUEL} [] (.call {main} []) with
  | some (_, w) => w
  | none => []
theorem printed : renderPrinting {FUEL} {module} {permits} labels program = some source := by decide
theorem said : say program {FUEL} [] (.call {main} []) = some (answered, written) := by rfl
{heard("certified", "file", "report")}{heard("plainCertified", "plain", "plainReport")}
-- Another character in a literal changes what the module writes.
theorem altered : (performFile (file.set {word} {raw[word] ^ 1}) {FUEL} 0).map (heard ·.events) ≠
    some (heard report.events) := by decide
theorem countless : (decodePrinting (file.set {count} 0)).isNone = true := by decide
theorem drift : renderPrinting {FUEL} {module} {permits} labels program ≠ some (source ++ [10]) := by
  decide
#print axioms altered
#print axioms countless
#print axioms drift
end PrintCase{i}
""".encode()


def build(args, root, i, source):
    work = root / str(i)
    work.mkdir()
    path = work / "case.spx"
    path.write_bytes(source)
    run(work, args.compiler, "fmt", path.name, "--check")
    graph = json.loads(
        run(work, args.compiler, "graph", path.name),
        object_pairs_hook=scalar.unique,
    )
    program = reify(graph, prints=True)
    main = [f["id"] for f in program].index(graph["entrypoint"])
    builds = []
    for out, extra in (("web", ["--certify"]), ("plain", [])):
        target = ("--target", "wasm", *extra, "-o", out)
        run(work, args.compiler, "build", path.name, *target)
        module = work / out / "app.wasm"
        builds.append((read(module), observe(args.node, work, module)))
    (raw, row), (plain, plain_row) = builds
    need(
        all(row[k] == plain_row[k] for k in ("outcome", "stdout", "stderr")),
        "plain and certified builds disagree",
    )
    chunk = proof(i, program, main, source, graph, builds)
    need(read(path) == source, "build drift")
    return chunk, dict(source=sha(source), module=sha(raw), plain=sha(plain), **row)


def audit(output, i):
    wanted = [*THEOREMS, *(f"PrintCase{i}.{name}" for name in PROVED)]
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
    need([k for k in inventory if k in wanted] == wanted, "proof inventory")
    return inventory


def replay(args):
    tools = [args.compiler, args.lean, args.node]
    need(
        all(f.is_absolute() and f.is_file() for f in tools)
        and args.scratch.is_absolute()
        and args.scratch.is_dir(),
        "absolute tools and scratch",
    )
    sources = args.source or [HERE / "cases" / (name + ".spx") for name in CASES]
    common = b"\n".join(map(read, PARTS))
    rows = []
    with tempfile.TemporaryDirectory(dir=args.scratch) as root:
        work = Path(root)
        for i, path in enumerate(sources):
            chunk, row = build(args, work, i, read(path, 65536))
            content = common + b"\n" + chunk
            name = f"Print{i}.lean"
            (work / name).write_bytes(content)
            lean = run(work, args.lean, "-j1", name, timeout=420)
            rows.append(dict(row, proof=sha(content), axioms=audit(lean, i)))
    evidence = dict(
        schema="semaprax.kernel-print.v1", runtime=RUNTIME_SHA256, cases=rows
    )
    return (json.dumps(evidence, sort_keys=True, separators=(",", ":")) + "\n").encode()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "lean", "node", "scratch"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--source", type=Path, action="append")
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
