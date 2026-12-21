"""Cross-check borrowed JSON numbers with an independent Decimal oracle."""

import hashlib
import json
import os
import shutil
import subprocess
from decimal import Decimal
from pathlib import Path
from tempfile import TemporaryDirectory

PROJECT = Path(__file__).resolve().parents[1]
REPO = PROJECT.parents[1]
SPX = Path(os.environ["SPX"]).resolve()
LIB = Path(os.environ["SPX_RLIB"]).resolve()
MAX_USIZE = (1 << 64) - 1
LOW = -(1 << 63)
HIGH = (1 << 63) - 1
API = ("document_fits", "read_document", "fits", "read")
MAIN = '@id("json.app.main")\nfn main() -> i64\n{\n'


def run(*args, cwd=None, status=0):
    p = subprocess.run(args, cwd=cwd, text=True, capture_output=True, timeout=120)
    if p.returncode != status:
        raise AssertionError((args, p.returncode, p.stdout, p.stderr))
    return p.stdout


def check_source():
    run(SPX, "fmt", PROJECT, "--check")
    assert run(SPX, "run", PROJECT) == "42\n"
    assert "project tests passed" in run(SPX, "test", PROJECT)
    graph = json.loads(run(SPX, "query", PROJECT, "--id", "json.exact.", "--json"))
    assert graph["graph_revision"].startswith("sha256:")
    functions = {row["name"]: row for row in graph["matches"]}
    for name in API + ("byte", "boundary", "token", "exponent", "convert"):
        row = functions[name]
        assert row["id"] == f"json.exact.{name}" and row["persistent"]
        assert row["module"] == "json.exact" and not row["effects"]
        if name != "boundary":
            assert "input: borrow Slice<u8>" in row["signature"]
    assert "requires fits(input, start, end)" in functions["read"]["signature"]
    assert "requires document_fits(input)" in functions["read_document"]["signature"]
    assert "std.data.json.scan.is_document" in functions["document_fits"]["calls"]
    assert "std.data.json.scan.decimal_end" in functions["token"]["calls"]


def oracle(raw):
    try:
        n = json.loads(raw.decode("utf-8"), parse_int=Decimal, parse_float=Decimal)
    except ValueError:
        return None
    if isinstance(n, Decimal) and LOW <= n <= HIGH and n == n.to_integral_value():
        return int(n)
    return None


def matched_cases():
    receipt = (
        REPO / "benchmarks/cross-language-v1/ailang/json/local.json"
    ).read_bytes()
    assert (
        hashlib.sha256(receipt).hexdigest()
        == "1c5d7723d752b4e5cda9e5d6be9a3bfb2163979d995cfffd8adb5d4d66554710"
    )
    cases = json.loads(receipt)["cases"]
    mismatches = {mode: [] for mode in ("default", "bytecode", "strict")}
    errors = {mode: [] for mode in mismatches}
    matched = []
    for token, row in cases.items():
        if "exactInt" not in row:
            continue
        assert row["input"] == '{"n":' + token + "}"
        raw = row["input"].encode("ascii")
        expected = oracle(token.encode("ascii"))
        label = "None" if expected is None else f"Some({expected})"
        assert label == row["exactInt"]
        matched.append((raw, (5, len(raw) - 1), expected))
        for mode, run in row["runs"].items():
            assert run["exit"] == 0 and not run["stderr"]
            if run["decode"] == "Err":
                errors[mode].append(token)
            else:
                assert run["decode"] == "Ok"
                if run["access"] != label:
                    mismatches[mode].append(token)
    assert len(matched) == 25
    for mode in mismatches:
        assert len(mismatches[mode]) == 8 and errors[mode] == ["1e400"]
        print(f"Recorded AILANG {mode}: 16 matches, 8 disagreements, 1 decode error")
    return matched


def cases():
    for raw in (
        b"0",
        b"-0",
        b"-0.00000",
        b"42",
        b"\t -42\r\n",
        b"9e18",
        b"10E-1",
        b"0.00042e+5",
        b"42.00",
        b"4.200e+01",
        b"4200.00e-2",
        b"123.04E2",
        b"9007199254740993",
        b"9007199254740993.0",
        b"-90071992547409930e-1",
        b"9223372036854775807",
        b"-9223372036854775808",
        b"9223372036854775808",
        b"-9223372036854775809",
        b"9.223372036854775807e18",
        b"-9.223372036854775808e18",
        b"92233720368547758070e-1",
        b"-9223372036854775808000.00e-3",
        b"92233720368547758080e-1",
        b"-9.223372036854775809e18",
        b"9223372036854775807.00000000001",
        b"-9223372036854775808.00001",
        b"9007199254740992.1",
        b"1e-1",
        b"1e19",
        b"0.010",
        b"1.01e1",
        b"99e18",
        b"1" + b"0" * 75 + b"e-75",
        b"0." + b"0" * 80 + b"42e82",
        b"420e-" + b"0" * 60 + b"1",
        b"1e999999999",
        b"-1e-999999999",
        b"",
        b" ",
        b"01",
        b"-00.0",
        b".1",
        b"1.",
        b"+1",
        b"-",
        b"1e",
        b"1e+",
        b"-0E-",
        b"1.e2",
        b"1e--1",
        b"1e2x",
        b"0 1",
        b"1\x00",
        b"2\xff",
        b"\v2",
        b"NaN",
        b"Infinity",
        b"true",
        b"null",
        b'"42"',
        b"[42]",
        b'{"a":42}',
    ):
        yield raw, None, oracle(raw)
    # Beyond Decimal's own exponent range, use explicit mathematical answers.
    for prefix, expected in [
        (b"-0.00E+", 0),
        (b"0e-", 0),
        (b"1e+", None),
        (b"-1e-", None),
    ]:
        yield prefix + b"9" * 100, None, expected
    for raw, bounds in [
        (b'{"n":-42.0E0}', (5, 12)),
        (b"[0,9007199254740993]", (3, 19)),
        (b"[ 100e-2 , 1 ]", (2, 8)),
        (b"0", (0, 1)),
    ]:
        start, end = bounds
        expected = oracle(raw[start:end])
        assert expected is not None
        yield raw, bounds, expected
    for raw, bounds in [
        (b"[1.2]", (1, 4)),
        (b"[1.2]", (1, 2)),
        (b"[1.2]", (3, 4)),
        (b"[01]", (1, 3)),
        (b"[01]", (1, 2)),
        (b"[01]", (2, 3)),
        (b"[1e+]", (1, 4)),
        (b"[1e+]", (1, 2)),
        (b"[1e2]", (3, 4)),
        (b'"12"', (1, 3)),
        (b"[true]", (1, 5)),
        (b"[1]", (1, 1)),
        (b"[1]", (2, 1)),
        (b"[1]", (1, 4)),
        (b"0", (0, MAX_USIZE)),
        (b"0", (MAX_USIZE, 0)),
        (b"0", (MAX_USIZE, MAX_USIZE)),
    ]:
        yield raw, bounds, None


def preamble(names):
    return "module json.app;\n" + "".join(
        f'use function @id("json.exact.{name}") from json.exact as {name};\n'
        for name in names
    )


def literal(n):
    return "(-9223372036854775807 - 1)" if n == LOW else str(n)


def exercise(work, app, entry, batch, matched=False):
    source, calls = preamble(API), []
    if matched:
        for name in (
            "is_document",
            "root",
            "first_member",
            "member_value",
            "decimal_end",
        ):
            source += f'use function @id("std.data.json.scan.{name}") from std.data.json.scan as {name};\n'
        source += """
@id("json.app.located")
fn located(view: borrow Slice<u8>, start: usize, end: usize) -> bool
{
    is_document(view) && member_value(view, first_member(view, root(view))) == start && decimal_end(view, start) == end
}
"""

    for k, (raw, bounds, expected) in enumerate(batch, 1):
        data = ", ".join(f"{n}u8" for n in raw) or "0u8; 0"
        if bounds is None:
            predicate, read = "document_fits(view)", "read_document(view)"
        else:
            args = f"view, {bounds[0]}usize, {bounds[1]}usize"
            predicate, read = f"fits({args})", f"read({args})"
        check = (
            f"!{predicate}"
            if expected is None
            else f"{predicate} && {read} == {literal(expected)}"
        )
        if matched:
            check = f"located({args}) && {check}"
        calls.append(f"case{k}()")
        source += f"""
@id("json.app.case{k}")
fn case{k}() -> i64
{{
    let data = [{data}];
    let view = array_as_slice(data);
    if {check} {{ 0 }} else {{ {k} }}
}}
"""
    entry.write_text(source + MAIN + " + ".join(calls) + "\n}\n")
    run(SPX, "fmt", app)
    run(SPX, "fmt", app, "--check")
    result = run(SPX, "run", app)
    assert result == "0\n", (result, batch)
    run(work / "emit", cwd=work)
    run("cc", "-std=c11", "-O2", "entry.c", "-lm", "-o", "native", cwd=work)
    assert run(work / "native") == "0\n", batch
    # The shared literal-byte fixture expects no Vec allocations with zero capacities.
    run("node", REPO / "examples/integer-columns/wasm.mjs", work / "entry.wasm")


def refusals(app, entry):
    for name, args in [
        ("read_document", "view"),
        ("read", "view, 0usize, 3usize"),
        ("read", f"view, 0usize, {MAX_USIZE}usize"),
    ]:
        entry.write_text(
            preamble([name])
            + MAIN
            + "let data = [49u8, 46u8, 50u8];\nlet view = array_as_slice(data);\n"
            + f"{name}({args})\n}}\n"
        )
        run(SPX, "fmt", app)
        error = json.loads(run(SPX, "run", app, "--json", status=1))["outcome"][
            "failure"
        ]
        assert (
            error["function"] == f"json.exact.{name}" and error["phase"] == "requires"
        ), error
    entry.write_text(
        preamble(["read"])
        + MAIN
        + "let data = [49u8];\n"
        + "read(array_as_slice(data), -1, 1usize)\n}\n"
    )
    run(SPX, "fmt", app)
    error = json.loads(run(SPX, "check", app, "--json", status=1))
    assert error["code"] == "SPX-T205" and "`start`" in error["message"], error
    print("Three reader preconditions and negative offset diagnostic passed")


def main(work):
    check_source()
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
    exercise(work, app, entry, matched_cases(), matched=True)
    print(
        "SEMAPRAX interpreter, native C and private Core Wasm each had 25 matches, 0 disagreements, 0 decode errors"
    )
    suite = list(cases())
    exercise(work, app, entry, suite)
    print(f"{len(suite)} cases passed on interpreter, native C and private Core Wasm")
    refusals(app, entry)


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Run this verifier with Python assertions enabled")
    with TemporaryDirectory(dir=os.environ["TMPDIR"]) as scratch:
        main(Path(scratch))
