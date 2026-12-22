"""Compare the imported column readers to Python integers on three backends."""

import json
import os
import shutil
import subprocess
from pathlib import Path
from tempfile import TemporaryDirectory

PROJECT = Path(__file__).resolve().parent
REPO = PROJECT.parents[1]
SPX = Path(os.environ["SPX"]).resolve()
LIB = Path(os.environ["SPX_RLIB"]).resolve()
MAX_USIZE = (1 << 64) - 1
PREAMBLE = """module columns.app;
use function @id("columns.packed") from columns as packed;
use function @id("columns.strided") from columns as strided;

"""
MAIN = '@id("columns.app.main")\nfn main() -> i64\n{\n'


def run(*args, cwd=None, status=0):
    p = subprocess.run(args, cwd=cwd, text=True, capture_output=True, timeout=90)
    if p.returncode != status:
        raise AssertionError((args, p.returncode, p.stdout, p.stderr))
    return p.stdout


def check_source(work):
    run(SPX, "fmt", PROJECT, "--check")
    assert run(SPX, "run", PROJECT) == "42\n"
    assert "project tests passed" in run(SPX, "test", PROJECT)
    # File graphs need a main and cannot resolve Project imports. Inline
    # the exact dependency bodies and check against real Project IDs.
    probe = work / "probe.spx"
    readers = (REPO / "std/bytes/src/bytes.spx").read_text().split("\n\n", 1)[1]
    columns = (PROJECT / "src/columns.spx").read_text().split("\n\n", 1)[1]
    probe.write_text(
        "module columns;\n\n"
        + readers
        + "\n"
        + columns
        + '\n@id("probe.main")\nfn main() -> i64\n{\n    0\n}\n'
    )
    run(SPX, "fmt", probe, "--check")
    graph = json.loads(run(SPX, "graph", probe))
    nodes = {n["id"]: n for n in graph["nodes"] if n["kind"] == "function"}
    rows = json.loads(run(SPX, "query", PROJECT, "--id", "columns.", "--json"))
    assert not graph["permits"]
    for name in ("supported", "packed", "strided", "valid", "valid_packed", "word"):
        key = f"columns.{name}"
        assert any(r["id"] == key and r["persistent"] for r in rows["matches"])
        fn = nodes[key]
        assert fn["persistent"] and not fn["effects"]
        if name == "supported":
            continue
        assert fn["params"][0]["ownership_mode"] == "borrow"
        if name in ("packed", "strided"):
            assert fn["requires_graph"] and fn["ensures_graph"]
            assert fn["result"]["ownership_mode"] == "own"
        assert ("core.vec.push" in fn["calls"]) == (name == "strided")


def cases():
    for width, signed in [(2, False), (4, True), (4, False), (8, True)]:
        sign = 1 << (width * 8 - 1)
        patterns = [0, sign - 1, sign, 2 * sign - 1, 0xFEDCBA9876543210 % (2 * sign)]
        for order in ["little", "big"]:
            words = [n.to_bytes(width, order) for n in patterns]
            fmt = f"{width}usize, {str(signed).lower()}, {str(order == 'big').lower()}"
            packed = b"".join(words)
            rows = b"\x91" + b"\xaf".join(words)
            for raw, stride in [(packed, width), (rows, width + 1)]:
                count = len(words)
                args = f"1usize, {stride}usize, {count}usize"
                call = (
                    f"packed(view, {fmt})"
                    if stride == width
                    else f"strided(view, {args}, {fmt})"
                )
                start = 0 if stride == width else 1
                yield (
                    raw,
                    call,
                    [
                        int.from_bytes(raw[i : i + width], order, signed=signed)
                        for i in range(start, len(raw), stride)
                    ],
                )
    yield b"", "packed(view, 8usize, true, true)", []
    yield b"\x01", "strided(view, 1usize, 2usize, 0usize, 2usize, false, false)", []
    yield (
        b"\x01\x12\x34",
        f"strided(view, 1usize, {MAX_USIZE}usize, 1usize, 2usize, false, true)",
        [0x1234],
    )


def literal(n):
    return "(-9223372036854775807 - 1)" if n == -(1 << 63) else str(n)


def exercise(work, app, entry):
    source, calls, counts = PREAMBLE, [], []
    for k, (raw, decode, values) in enumerate(cases()):
        counts.append(str(len(values)))
        calls.append(f"case{k}()")
        data = ", ".join(f"{n}u8" for n in raw) or "0u8; 0"
        checks = [f"vec_len<i64>(column) == {len(values)}usize"]
        checks += [
            f"vec_get<i64>(column, {i}usize) == {literal(n)}"
            for i, n in enumerate(values)
        ]
        source += f"""@id("columns.app.case{k}")
fn case{k}() -> i64
{{
    let data = [{data}];
    let view = array_as_slice(data);
    let column = {decode};
    if {" && ".join(checks)} {{ 0 }} else {{ 1 }}
}}

"""
    entry.write_text(source + MAIN + " + ".join(calls) + "\n}\n")
    run(SPX, "fmt", app)
    run(SPX, "fmt", app, "--check")
    assert run(SPX, "run", app) == "0\n"
    run(work / "emit", cwd=work)
    run("cc", "-std=c11", "-O2", "entry.c", "-lm", "-o", "native", cwd=work)
    assert run(work / "native") == "0\n"
    run("node", PROJECT / "wasm.mjs", work / "entry.wasm", *counts)
    print(f"{len(counts)} integer layouts passed on interpreter, native and Core Wasm")


def main(work):
    check_source(work)
    deps = LIB.parent if LIB.parent.name == "deps" else LIB.parent / "deps"
    run(
        "rustc",
        "--edition=2021",
        "-L",
        f"dependency={deps}",
        "--extern",
        f"semaprax={LIB}",
        REPO / "benchmarks/cross-language-v1/ailangcore/emit_entry.rs",
        "-o",
        work / "emit",
    )
    app = work / "app"
    shutil.copytree(PROJECT / "src", app / "src")
    shutil.copyfile(PROJECT / "semaprax.toml", app / "semaprax.toml")
    entry = app / "src/app.spx"
    exercise(work, app, entry)
    refusals = [
        "packed(view, 4usize, false, true)",
        "packed(view, 0usize, true, true)",
        "strided(view, 0usize, 3usize, 1usize, 4usize, true, true)",
        "strided(view, 0usize, 4usize, 2usize, 4usize, true, true)",
        "strided(view, 0usize, 4usize, 8193usize, 4usize, true, true)",
        f"strided(view, {MAX_USIZE}usize, 4usize, 0usize, 4usize, true, true)",
        f"strided(view, 0usize, {MAX_USIZE}usize, 2usize, 4usize, true, true)",
    ]
    for call in refusals:
        entry.write_text(
            PREAMBLE
            + MAIN
            + "let data = [0u8; 7];\nlet view = array_as_slice(data);\n"
            + f"let col = {call};\ni64_from_usize(vec_len<i64>(col))\n}}\n"
        )
        run(SPX, "fmt", app)
        error = json.loads(run(SPX, "run", app, "--json", status=1))["outcome"][
            "failure"
        ]
        assert error["function"] == f"columns.{call.split('(')[0]}", error
        assert error["phase"] == "requires", error
    print(f"{len(refusals)} invalid inputs rejected by reader preconditions")
    entry.write_text(
        PREAMBLE
        + MAIN
        + "    let data = [0u8; 4];\n"
        + "    let col = strided(array_as_slice(data), -1, 4usize, 1usize, 4usize, true, true);\n"
        + "    i64_from_usize(vec_len<i64>(col))\n}\n"
    )
    error = json.loads(run(SPX, "check", app, "--json", status=1))
    assert error["code"] == "SPX-T205" and "`offset`" in error["message"], error
    print("negative offset rejected at compile time")


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Run this verifier with Python assertions enabled")
    with TemporaryDirectory(dir=os.environ["TMPDIR"]) as scratch:
        main(Path(scratch))
