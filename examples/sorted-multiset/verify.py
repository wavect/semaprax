"""Independent multiset oracle for the checked Project entry on three backends."""

from collections import Counter
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

PROJECT = Path(__file__).resolve().parent
EMITTER = PROJECT.parents[1] / "benchmarks/cross-language-v1/ailangcore/emit_entry.rs"
SPX = Path(os.environ["SPX"]).resolve()
LIB = Path(os.environ["SPX_RLIB"]).resolve()
MIN, MAX = -(1 << 63), (1 << 63) - 1


def run(*args, status=0):
    proc = subprocess.run(args, capture_output=True, text=True, timeout=90)
    if proc.returncode != status:
        raise AssertionError(
            (args, proc.returncode, proc.stdout[:600], proc.stderr[:600])
        )
    return proc


def literal(n):
    return str(n) if n != MIN else "(-9223372036854775807 - 1)"


def inputs(name, values):
    lines = [f"let mut {name} = vec_with_capacity<i64>({len(values)}usize);"]
    lines.extend(f"{name} = vec_push<i64>({name}, {literal(v)});" for v in values)
    return lines


def check(name, values):
    lines = [f"vec_len<i64>({name}) == {len(values)}usize"]
    lines.extend(
        f"vec_get<i64>({name}, {i}usize) == {literal(v)}" for i, v in enumerate(values)
    )
    return f"let {name}_ok = " + " && ".join(lines) + ";"


def entry(left, right, reject=None):
    lines = inputs("left", left) + inputs("right", right)
    if reject:
        lines += [
            f"let invalid = {reject}(left, right);",
            "i64_from_usize(vec_len<i64>(invalid))",
        ]
        return lines, [len(left), len(right)]
    a, b = Counter(left), Counter(right)
    common = sorted((a & b).elements())
    extra = sorted((a - b).elements())
    joined = sorted((a | b).elements())
    exclusive = sorted(((a - b) + (b - a)).elements())
    lines += [
        "let common = intersection(left, right);",
        "let extra = difference(left, right);",
        "let joined = union(left, right);",
        "let exclusive = symmetric_difference(left, right);",
        check("left", left),
        check("right", right),
        check("common", common),
        check("extra", extra),
        check("joined", joined),
        check("exclusive", exclusive),
        "if left_ok && right_ok && common_ok && extra_ok && joined_ok && exclusive_ok { 0 } else { 1 }",
    ]
    return lines, [
        len(left),
        len(right),
        min(len(left), len(right)),
        len(left),
        len(joined),
        len(exclusive),
    ]


def maximum():
    return [
        "let mut left = vec_with_capacity<i64>(8192usize);",
        "let right = vec_with_capacity<i64>(0usize);",
        "let mut i = 0usize;",
        "while i < 8192usize { left = vec_push<i64>(left, i64_from_usize(i)); i = i + 1usize; 0 }",
        "let extra = difference(left, right);",
        "let mut valid = vec_len<i64>(extra) == 8192usize;",
        "i = 0usize;",
        "while valid && i < 8192usize { valid = vec_get<i64>(extra, i) == i64_from_usize(i); i = i + 1usize; 0 }",
        "if valid && vec_len<i64>(left) == 8192usize { 0 } else { 1 }",
    ], [8192, 0, 8192]


def combined_boundary(op, overflow):
    # 8192 ones plus [1] or [1, 2] overlap enough to fit exactly. Adding
    # a disjoint zero instead makes both results overflow by one element.
    right = [0] if overflow else ([1] if op == "union" else [1, 2])
    lines = [
        "let mut left = vec_with_capacity<i64>(8192usize);",
        "let mut i = 0usize;",
        "while i < 8192usize { left = vec_push<i64>(left, 1); i = i + 1usize; 0 }",
        *inputs("right", right),
        f"let answer = {op}(left, right);",
    ]
    caps = [8192, len(right)]
    if overflow:
        return lines + ["i64_from_usize(vec_len<i64>(answer))"], caps
    last = right[-1]
    lines += [
        "let mut valid = vec_len<i64>(answer) == 8192usize;",
        "i = 0usize;",
        "while valid && i < 8191usize { valid = vec_get<i64>(answer, i) == 1; i = i + 1usize; 0 }",
        f"if valid && vec_get<i64>(answer, 8191usize) == {last} && vec_len<i64>(left) == 8192usize && vec_len<i64>(right) == {len(right)}usize {{ 0 }} else {{ 1 }}",
    ]
    return lines, caps + [8192]


def source_checks():
    run(SPX, "fmt", PROJECT, "--check")
    assert "project tests passed" in run(SPX, "test", PROJECT).stdout
    assert run(SPX, "run", PROJECT).stdout == "42\n"
    query = json.loads(run(SPX, "query", PROJECT, "--id", "multiset.", "--json").stdout)
    rows = {r["id"]: r for r in query["matches"] if r["module"] == "multiset.sorted"}
    library = (PROJECT / "src/sorted.spx").read_text()
    probe = Path("probe.spx")
    probe.write_text(library + '\n@id("probe.main")\nfn main() -> i64\n{\n    0\n}\n')
    run(SPX, "fmt", probe, "--check")
    graph = json.loads(run(SPX, "graph", probe).stdout)
    nodes = {n["id"]: n for n in graph["nodes"] if n["kind"] == "function"}
    assert set(nodes) == set(rows) | {"probe.main"} and graph["permits"] == []
    for name in (
        "multiset.intersection",
        "multiset.difference",
        "multiset.select",
        "multiset.union",
        "multiset.symmetric_difference",
        "multiset.combine",
        "multiset.combined_len",
    ):
        node = nodes[name]
        assert node["persistent"] and rows[name]["persistent"] and node["effects"] == []
        assert [p["ownership_mode"] for p in node["params"][:2]] == ["borrow", "borrow"]
    for name in ("multiset.select", "multiset.combine"):
        kernel = nodes[name]
        assert kernel["requires_graph"] and kernel["ensures_graph"]
        assert (
            "core.vec.push" in kernel["calls"]
            and "core.vec.reserve-exact" not in kernel["calls"]
        )
        assert any(
            slot["field_liveness_shape"].get("lifecycle") == "core.vec.drop"
            for slot in kernel["cleanup"]["slots"]
        )
    assert "multiset.combined_len" in nodes["multiset.combine"]["calls"]
    probe.write_text(
        library
        + """
@id("probe.main")
fn main() -> i64
{
    let left = vec_with_capacity<i64>(1usize);
    let right = vec_with_capacity<i64>(1usize);
    let found = intersection(left, right);
    let moved = vec_push<i64>(found, 1);
    i64_from_usize(vec_len<i64>(found))
}
"""
    )
    error = json.loads(run(SPX, "check", probe, "--json", status=1).stdout)
    assert error["code"] == "SPX-O101", error
    return query["graph_revision"]


def exercise(lines, caps, reject=None, inject=False, *, steps=None):
    header = (PROJECT / "src/app.spx").read_text().split("fn main()")[0]
    Path("app/src/app.spx").write_text(
        header + "fn main() -> i64\n{\n" + "\n".join(lines) + "\n}\n"
    )
    run(SPX, "fmt", "app")
    command = [SPX, "run", "app"]
    if steps is not None:
        command.extend(["--max-steps", str(steps)])
    if reject:
        fail = json.loads(run(*command, "--json", status=1).stdout)["outcome"][
            "failure"
        ]
        assert fail["function"] == reject and fail["phase"] == "requires", fail
    else:
        assert run(*command).stdout == "0\n"
    run("./emit")
    run("cc", "-std=c11", "-O2", "ledger.c", "-lm", "-o", "native")
    calls = str(sum(c > 0 for c in caps))
    native = run("./native", "0", calls, status=70 if reject else 0)
    if reject:
        assert (
            "contract: requires" in native.stderr
            and f"in {reject}" in native.stderr
            and not native.stdout
        )
    else:
        assert native.stdout == "0\n"
    if inject:
        assert int(calls) == 6
        for i in range(1, 7):
            out = run("./native", str(i), str(i), status=73)
            assert "semaprax.vec.v1/3" in out.stderr and not out.stdout
    run(
        "node",
        PROJECT / "wasm.mjs",
        "entry.wasm",
        "reject" if reject else "ok",
        json.dumps(caps),
    )


def main():
    revision = source_checks()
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
        "emit",
    )
    shutil.copyfile(PROJECT / "ledger.c", "ledger.c")
    shutil.copytree(PROJECT / "src", "app/src")
    shutil.copyfile(PROJECT / "semaprax.toml", "app/semaprax.toml")
    cases = [
        ([-1, 0, 0, 3], [-1, 0, 1]),
        ([], []),
        ([], [1]),
        ([1], []),
        ([MIN, MIN, 0, MAX], [MIN, -1, MAX, MAX]),
        ([-8, -7, 4], [0, 2, 9]),
        ([1] * 12, [1] * 4),
        ([1] * 3, [1] * 12),
        ([-5, -2, 0, 0, 7], [-5, -2, 0, 0, 7]),
        ([3, 5, 8], [1, 2, 3, 4, 5, 6, 7, 8, 9]),
    ]
    for i, (left, right) in enumerate(cases):
        exercise(*entry(left, right), inject=i == 0)
    for left, right in [([1, 0], [1]), ([2], [3, 2])]:
        op = "intersection" if left != sorted(left) else "difference"
        exercise(*entry(left, right, op), reject="multiset.select")
        for op in ("union", "symmetric_difference"):
            exercise(*entry(left, right, op), reject="multiset.combine")
    exercise(*maximum())
    for op in ("union", "symmetric_difference"):
        # Charge construction, validated merge and full output traversal.
        exercise(*combined_boundary(op, False), steps=2_000_000)
        exercise(
            *combined_boundary(op, True), reject="multiset.combine", steps=2_000_000
        )
    print(
        json.dumps(
            dict(
                graph=revision,
                accepted=len(cases) + 3,
                rejected=8,
                allocation_failures=6,
            )
        )
    )


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Run with Python assertions enabled")
    with tempfile.TemporaryDirectory(dir=os.environ["TMPDIR"]) as scratch:
        original = Path.cwd()
        try:
            os.chdir(scratch)
            main()
        finally:
            os.chdir(original)
