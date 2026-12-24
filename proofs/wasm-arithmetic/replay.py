"""Prove checked expression lowering on fresh scalar Wasm artifacts."""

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
import runtime  # noqa: E402

SELECT = HERE.parent / "wasm-select"
KERNEL = HERE.parent / "kernel0-lean" / "Kernel0.lean"
LEAN_FILES = (
    SELECT / "Reachable.lean",
    KERNEL,
    HERE / "Host.lean",
    HERE / "Source.lean",
    HERE / "Machine.lean",
    SELECT / "WasmExpr.lean",
    SELECT / "Stack.lean",
    SELECT / "Module.lean",
    SELECT / "RoundTrip.lean",
    HERE / "Module.lean",
)
OPS = {"+": "add", "-": "sub", "*": "mul", "/": "div", "%": "mod"}
EXPRESSIONS = (
    "x + y",
    "x - y",
    "x * y",
    "x / y",
    "x % y",
    "-x",
    "(x + y) * (x - y) / -y % x",
    "x / y + -x",
    "-x + x / y",
    "x % (y - x) - y * x",
    "x - (y - x)",
    "-(x + y)",
    "--x",
    "x - -y",
    "x % y + -x",
)
TEMPLATE = """module select;

@id("app.select")
fn select(x: i64, y: i64) -> i64
{
    EXPR
}

@id("app.main")
fn main() -> i64
{
    select(4, 9)
}
"""


def need(ok, message):
    if not ok:
        raise ValueError(message)


def digest(data):
    return hashlib.sha256(data).hexdigest()


def read(path, limit=1 << 20):
    need(path.is_file() and not path.is_symlink(), "expected regular input")
    with path.open("rb") as stream:
        raw = stream.read(limit + 1)
    need(0 < len(raw) <= limit, "input size")
    return raw


def unique(pairs):
    need(len(dict(pairs)) == len(pairs), "duplicate keys")
    return dict(pairs)


def command(work, *argv, timeout=60):
    env = dict(PATH="/usr/bin:/bin", LC_ALL="C", HOME=str(work), TMPDIR=str(work))
    proc = subprocess.run(
        argv,
        cwd=work,
        env=env,
        capture_output=True,
        stdin=subprocess.DEVNULL,
        timeout=timeout,
    )
    if proc.returncode or proc.stderr:
        detail = proc.stderr or proc.stdout
        i = max(detail.find(b"error:") - 50, 0)
        raise ValueError(f"{Path(argv[0]).name} failed: {detail[i : i + 900]!r}")
    need(len(proc.stdout) <= 8 << 20, "output limit")
    return proc.stdout


def reify(doc):
    need(doc["schema"] == "semaprax.graph.v10", "graph version")
    funcs = [node for node in doc["nodes"] if node["kind"] == "function"]
    need(
        len(funcs) == 2 and {f["id"] for f in funcs} == {"app.select", "app.main"},
        "function inventory",
    )
    for f in funcs:
        need(
            f["persistent"] is True
            and f["return_type_id"] == "i64"
            and all(f[k] == [] for k in ("effects", "requires_graph", "ensures_graph"))
            and f["body"]["kind"] == "block"
            and f["body"]["statements"] == [],
            "function profile",
        )
    fn = next(f for f in funcs if f["id"] == "app.select")
    main = next(f for f in funcs if f["id"] == "app.main")
    entry = main["body"]["tail"]
    need(
        fn["calls"] == []
        and main["params"] == []
        and entry["kind"] == "call"
        and entry["callee"] == "app.select"
        and len(entry["args"]) == 2,
        "entry call",
    )
    args = []
    for arg in entry["args"]:
        need(
            arg["kind"] == "int"
            and arg["type_id"] == "i64"
            and re.fullmatch(r"0|[1-9][0-9]?", arg["value"])
            and int(arg["value"]) < 64,
            "entry argument",
        )
        args.append(int(arg["value"]))
    params = fn["params"]
    need(
        [p["name"] for p in params] == ["x", "y"]
        and all(
            p["type_id"] == "i64" and p["ownership_mode"] == "value" for p in params
        ),
        "parameters",
    )
    names = {p["id"]: p["name"] for p in params}
    need(len(names) == 2, "parameter identity")
    seen = set(names)

    def visit(e, depth=0):
        need(
            depth < 32
            and len(seen) < 130
            and e["type_id"] == "i64"
            and e["ownership_mode"] == "value"
            and type(e["id"]) is str
            and e["id"]
            and e["id"] not in seen,
            "expression profile",
        )
        seen.add(e["id"])
        if e["kind"] == "place":
            p = e["place"]
            need(p["root"] in names and p["projections"] == [], "parameter place")
            return names[p["root"]]
        if e["kind"] == "unary":
            need(e["op"] == "-", "unary operator")
            return ("neg", visit(e["value"], depth + 1))
        need(e["kind"] == "binary" and e["op"] in OPS, "binary operator")
        return (OPS[e["op"]], visit(e["left"], depth + 1), visit(e["right"], depth + 1))

    return visit(fn["body"]["tail"]), args


def term(tree):
    if tree in ("x", "y"):
        return "." + tree
    if tree[0] == "neg":
        return f"(.neg {term(tree[1])})"
    need(tree[0] in OPS.values(), "operator")
    return f"(.bin .{tree[0]} {term(tree[1])} {term(tree[2])})"


def array(data):
    return "[" + ",".join(map(str, data)) + "]"


def proof(index, tree, args, src, raw):
    a, b = args
    # Mutate a local index inside the body, preserving the Wasm types.
    start = raw.index(bytes.fromhex("044041121006000b20")) + 9
    need(raw[start] in (0, 1), "first parameter")
    add = raw.index(b"spx_add") + 4
    sub = raw.index(b"spx_sub") + 4
    end = raw.index(bytes.fromhex("2102230041016b240020020b"), start)
    # Keep both the signatures and lengths intact when switching imports.
    edits = [
        [(start, 1 - raw[start])],
        [(add, 122)],
        [(add + i, c) for i, c in enumerate(b"sub")]
        + [(sub + i, c) for i, c in enumerate(b"add")],
        [(start - 19, 2)],  # prologue depth increment
        [(end + 5, 2)],  # epilogue depth decrement
    ]
    need(raw[start - 19] == raw[end + 5] == 1, "frame layout")
    for pos in range(start - 1, end, 2):
        if raw[pos] == 16 and raw[pos + 1] < 5:
            edits.append([(pos + 1, (raw[pos + 1] + 1) % 5)])
            break
    if raw[start - 1 : start + 3] == bytes([32, 0, 32, 1]):
        edits.append([(start, 1), (start + 2, 0)])
    refusals = []
    for changes in edits:
        target = "file"
        for offset, value in changes:
            need(raw[offset] != value, "ineffective control")
            target = f"({target}.set {offset} {value})"
        refusals.append(
            f"example : CheckedModule.accepts src {target} tree {a} {b} = false := by decide"
        )
    return f"""
namespace ArithmeticCase{index}
set_option maxRecDepth 8192
set_option maxHeartbeats 3000000
def file : List Nat := {array(raw)}
def src : List Nat := {array(src)}
def tree : CheckedArith.Tree := {term(tree)}
theorem admitted : CheckedModule.accepts src file tree {a} {b} = true := by decide
theorem exported (x y : BitVec 64) (depth : BitVec 32) :
    src = CheckedModule.render tree {a} {b} ∧
    CheckedModule.Corresponds (CheckedArith.source tree x.toInt y.toInt)
      (CheckedModule.run file x y depth) :=
  CheckedModule.correct src file tree {a} {b} admitted x y depth
#print axioms exported
example : CheckedModule.accepts (src ++ [10]) file tree {a} {b} = false := by decide
{chr(10).join(refusals)}
end ArithmeticCase{index}
"""


def check_inventory(text, count):
    lines = text.splitlines()
    names = [
        "CheckedArith." + n
        for n in (
            "binary_agrees",
            "unary_agrees",
            "binary_range",
            "unary_range",
            "eval_ok",
            "eval_fault",
            "eval_error",
        )
    ]
    names += ["CheckedMachine.simulate", "CheckedModule.correct"] + [
        f"ArithmeticCase{i}.exported" for i in range(count)
    ]
    checked = {}
    for line in lines:
        match = re.fullmatch(
            r"'([.\w]+)' (?:does not depend on any axioms|depends on axioms: \[([^\]]+)\])",
            line,
        )
        need(
            match and match[1] not in checked, "unexpected proof output: " + line[:200]
        )
        axioms = match[2].split(", ") if match[2] else []
        need(
            set(axioms) <= {"propext", "Classical.choice", "Quot.sound"},
            "unexpected axiom",
        )
        checked[match[1]] = axioms
    need(
        [n for n in checked if n.startswith(("Checked", "ArithmeticCase"))] == names,
        "proof inventory",
    )
    return checked


def build(args, root, i, src):
    work = root / str(i)
    work.mkdir()
    path = work / "source.spx"
    path.write_bytes(src)
    command(work, args.compiler, "fmt", "source.spx", "--check")
    graph = command(work, args.compiler, "graph", "source.spx")
    tree, params = reify(json.loads(graph, object_pairs_hook=unique))
    command(
        work,
        args.compiler,
        "build",
        "source.spx",
        "--target",
        "wasm",
        # The model covers arithmetic as calls of the host imports only.
        "--certify",
        "--export",
        "app.select",
        "-o",
        "web",
    )
    target = work / "web/app.wasm"
    raw = read(target)
    if args.artifact:
        need(read(args.artifact) == raw, "supplied module differs from build")
    chunk = proof(i, tree, params, src, raw)
    observed = runtime.observe(args.node, work, target, tree)
    need(
        read(target) == raw
        and read(path) == src
        and digest(read(work / "web/semaprax.js"))
        == observed["rendered_runtime_sha256"],
        "artifact drift",
    )
    row = dict(
        refusals=chunk.count("= false := by decide"),
        source=digest(src),
        graph=digest(graph),
        module=digest(raw),
        expression=tree,
        entry=params,
        runtime=observed,
    )
    return chunk, row


def replay(args):
    tools = [args.compiler, args.node, args.lean, Path(sys.executable)]
    need(
        all(f.is_absolute() and f.is_file() for f in tools)
        and args.scratch.is_absolute()
        and args.scratch.is_dir(),
        "absolute tools and scratch required",
    )
    need(not args.artifact or args.source, "artifact needs a source")
    inputs = [
        *tools,
        *LEAN_FILES,
        Path(__file__).resolve(),
        Path(runtime.__file__),
        Path(runtime.artifacts.__file__),
        runtime.RUNTIME,
        runtime.SCRIPT,
    ]
    inputs.extend(p for p in (args.source, args.artifact) if p)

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
    sources = (
        [read(args.source, 16384)]
        if args.source
        else [TEMPLATE.replace("EXPR", expr).encode() for expr in EXPRESSIONS]
    )
    with tempfile.TemporaryDirectory(dir=args.scratch) as root:
        work = Path(root)
        version = command(work, args.lean, "--version").decode().strip()
        need(version.startswith("Lean (version 4.34.0,"), "unexpected Lean")
        chunks = [read(f) for f in LEAN_FILES]
        rows = []
        for i, src in enumerate(sources):
            chunk, row = build(args, work, i, src)
            chunks.append(chunk.encode())
            rows.append(row)
        if not args.source:
            codes = {key for row in rows for key in row["runtime"]["failures"]}
            need(codes == set("12345678"), "missing arithmetic status")
        program = b"\n".join(chunks)
        path = work / "Proof.lean"
        path.write_bytes(program)
        output = command(work, args.lean, "-j1", path.name, timeout=420)
        checked = check_inventory(output.decode(), len(rows))
        need(read(path, 8 << 20) == program, "proof drift")
    need(ids == pins(), "tool or source drift")
    wire = (
        json.dumps(
            dict(
                schema="semaprax.wasm-arithmetic.v1",
                inputs=ids,
                cases=rows,
                lean=dict(version=version, proof=digest(program), axioms=checked),
            ),
            sort_keys=True,
            separators=(",", ":"),
        )
        + "\n"
    ).encode()
    need(prior is None or wire == prior == read(args.verify), "stale receipt")
    return wire


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "node", "lean", "scratch", "source", "artifact", "verify"):
        parser.add_argument(
            "--" + name,
            type=Path,
            required=name in ("compiler", "node", "lean", "scratch"),
        )
    try:
        sys.stdout.buffer.write(replay(parser.parse_args()))
    except (
        OSError,
        ValueError,
        TypeError,
        KeyError,
        IndexError,
        RecursionError,
        subprocess.SubprocessError,
    ) as error:
        print(f"arithmetic replay refused: {error}", file=sys.stderr)
        raise SystemExit(2)
