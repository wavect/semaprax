"""Cross-check the imported SEMAPRAX deque against collections.deque."""

import json
import os
import shutil
import subprocess
from collections import deque
from pathlib import Path
from tempfile import TemporaryDirectory

PROJECT = Path(__file__).resolve().parent
EMITTER = PROJECT.parents[1] / "benchmarks/cross-language-v1/ailangcore/emit_entry.rs"
SPX = Path(os.environ["SPX"]).resolve()
LIB = Path(os.environ["SPX_RLIB"]).resolve()
MIN, MAX = -(1 << 63), (1 << 63) - 1
WRITES = {"push_front": 3, "push_back": 2, "pop_front": 2, "pop_back": 1}


def run(*args, cwd=None, status=0):
    p = subprocess.run(args, cwd=cwd, text=True, capture_output=True, timeout=90)
    if p.returncode != status:
        raise AssertionError((args, p.returncode, p.stdout, p.stderr))
    return p.stdout


def literal(n):
    return str(n) if n != MIN else "(-9223372036854775807 - 1)"


def trace(cap, steps):
    # Check every logical element before the next operation, including the
    # value about to be removed. Use no physical indices or ring arithmetic.
    expected = deque()
    writes = 0
    body = ["let mut failure = 0;", f"let q0 = new({cap}usize);"]
    for i, (op, *args) in enumerate(steps, 1):
        inputs = [f"q{i - 1}", *map(literal, args)]
        q = f"q{i}"
        body.append(f"let {q} = {op}({', '.join(inputs)});")
        if args and len(expected) < cap:
            add = expected.appendleft if op == "push_front" else expected.append
            add(args[0])
            writes += WRITES[op]
        elif not args and expected:
            remove = expected.popleft if op == "pop_front" else expected.pop
            remove()
            writes += WRITES[op]
        n = len(expected)
        assert n <= 3
        values = ", ".join(map(literal, [*expected, *([0] * (3 - n))]))
        ok = f"matches({q}, {cap}usize, {n}usize, {values})"
        body.append(f"if failure == 0 && !{ok} {{ failure = {i}; }}")
    body.append("failure")
    return "\n".join(body), writes


def cases():
    left, right = ("pop_front",), ("pop_back",)
    limits = [
        left,
        right,
        ("push_back", MIN),
        ("push_front", MAX),
        ("push_back", 0),
        right,
        ("push_front", MAX),
        left,
        left,
        right,
    ]
    yield 0, limits
    yield 1, limits
    # Rotate a full queue through both ends, far enough to wrap repeatedly
    # in both directions. Finish with a FIFO drain and an empty removal.
    mixed = [
        ("push_back", MIN),
        ("push_back", 0),
        ("push_back", MAX),
        ("push_back", -8),
        ("push_front", 5),
    ]
    for n in range(7):
        mixed += [left, ("push_back", n)]
    for n in range(7):
        mixed += [right, ("push_front", -n)]
    yield 3, mixed + [left, left, left, left]
    # At maximum capacity, push_front from head zero uses the very last slot.
    yield 8190, [("push_front", MAX), ("push_back", MIN), left, right]


def maximum(header):
    # Compose acyclic batches of 2 + 4 + ... + 4096 inserts to fill all
    # 8190 slots without an unbounded loop or a huge straight-line program.
    header += """@id("bounded.app.fill1")
fn fill1(q: own Vec<i64>) -> Vec<i64>
{
    let value = i64_from_usize(size(q));
    push_back(q, value)
}

"""
    expr = "new(8190usize)"
    for k in range(1, 13):
        n = 2**k
        header += f"""@id("bounded.app.fill{n}")
fn fill{n}(q: own Vec<i64>) -> Vec<i64>
{{
    fill{n // 2}(fill{n // 2}(q))
}}

"""
        expr = f"fill{n}({expr})"
    header += f"""@id("bounded.app.main")
fn main() -> i64
{{
    let maximal = {expr};
    let intact = push_front(push_back(maximal, -1), -1);
    let ok = size(intact) == 8190usize && full(intact) && front(intact) == 0 && back(intact) == 8189;
    let rotated = push_back(pop_front(intact), 8190);
    if ok && full(rotated) && front(rotated) == 1 && at(rotated, 4095usize) == 4096 && back(rotated) == 8190 {{ 0 }} else {{ 2 }}
}}
"""
    return header


def check_source(work):
    run(SPX, "fmt", PROJECT, "--check")
    assert run(SPX, "run", PROJECT) == "42\n"
    assert "project tests passed" in run(SPX, "test", PROJECT)
    # The file graph route requires a main. Append only a caller to the
    # unchanged library, and compare its identities with the actual Project.
    probe = work / "probe.spx"
    source = (PROJECT / "src/deque.spx").read_text()
    probe.write_text(source + '\n@id("probe.main")\nfn main() -> i64\n{\n    0\n}\n')
    run(SPX, "fmt", probe, "--check")
    graph = json.loads(run(SPX, "graph", probe))
    nodes = {n["id"]: n for n in graph["nodes"] if n["kind"] == "function"}
    rows = json.loads(run(SPX, "query", PROJECT, "--id", "bounded.deque.", "--json"))
    assert set(nodes) == {"probe.main"} | {r["id"] for r in rows["matches"]}
    assert graph["permits"] == []
    for row in rows["matches"]:
        fn = nodes[row["id"]]
        assert row["persistent"] and fn["persistent"] and fn["effects"] == []
        if fn["name"] == "new":
            assert "core.vec.push" in fn["calls"] and fn["requires_graph"]
            continue
        assert '"kind": "while"' not in json.dumps(fn["body"])
        assert "core.vec.push" not in fn["calls"]
        mutates = fn["name"] in WRITES
        assert ("core.vec.set" in fn["calls"]) == mutates
        assert fn["params"][0]["ownership_mode"] == ("own" if mutates else "borrow")
    probe.write_text(
        source
        + """
@id("probe.main")
fn main() -> i64
{
    let q = new(1usize);
    let next = push_back(q, 9);
    front(q)
}
"""
    )
    error = json.loads(run(SPX, "check", probe, "--json", status=1))
    assert error["code"] == "SPX-O101", error


def main(work):
    check_source(work)
    emit = work / "emit"
    deps = LIB.parent if LIB.parent.name == "deps" else LIB.parent / "deps"
    run(
        "rustc",
        "--edition=2021",
        "-L",
        f"dependency={deps}",
        "--extern",
        f"semaprax={LIB}",
        EMITTER,
        "-o",
        emit,
    )
    app = work / "app"
    shutil.copytree(PROJECT / "src", app / "src")
    shutil.copyfile(PROJECT / "semaprax.toml", app / "semaprax.toml")
    entry = app / "src/app.spx"
    imports = (app / "src/tests.spx").read_text().split('@id("bounded.tests.main")')[0]
    preamble = imports.replace("module bounded.tests;", "module bounded.app;")
    header = (
        preamble
        + """@id("bounded.app.matches")
fn matches(q: borrow Vec<i64>, cap: usize, n: usize, x: i64, y: i64, z: i64) -> bool
{
    let shape = capacity(q) == cap && size(q) == n && empty(q) == (n == 0usize) && full(q) == (n == cap);
    let last = if n == 1usize { x } else { if n == 2usize { y } else { z } };
    shape && (n == 0usize || (front(q) == x && back(q) == last && at(q, 0usize) == x)) && (n < 2usize || at(q, 1usize) == y) && (n < 3usize || at(q, 2usize) == z)
}

"""
    )
    header += '@id("bounded.app.main")\nfn main() -> i64\n{\n'

    def exercise(source, cap, writes):
        entry.write_text(source)
        run(SPX, "fmt", app)
        result = run(SPX, "run", app)
        assert result == "0\n", (cap, result)
        run(emit, cwd=work)
        run("cc", "-std=c11", "-O2", "entry.c", "-lm", "-o", "native", cwd=work)
        assert run(work / "native") == "0\n"
        run("node", PROJECT / "wasm.mjs", work / "entry.wasm", str(cap), str(writes))

    for cap, operations in cases():
        body, writes = trace(cap, operations)
        exercise(header + body + "\n}\n", cap, writes)
        print(
            f"capacity {cap}, {len(operations)} operations, {writes} slot writes",
            flush=True,
        )

    exercise(maximum(preamble), 8190, 2 * 8190 + 4)
    print("8190 inserts, both full rejections, one FIFO rotation", flush=True)
    for operation, call in [
        ("new", "let q = new(8191usize); i64_from_usize(size(q))"),
        ("front", "let q = new(1usize); front(q)"),
        ("back", "let q = new(0usize); back(q)"),
        ("at", "let q = push_back(new(1usize), 9); at(q, 1usize)"),
    ]:
        entry.write_text(header + call + "\n}\n")
        run(SPX, "fmt", app)
        outcome = json.loads(run(SPX, "run", app, "--json", status=1))["outcome"]
        assert outcome["failure"]["function"] == f"bounded.deque.{operation}"
        assert outcome["failure"]["phase"] == "requires"


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Run the verifier with Python assertions enabled")
    with TemporaryDirectory(dir=os.environ["TMPDIR"]) as scratch:
        main(Path(scratch))
