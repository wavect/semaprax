"""Exact decimal comparisons and numeric keyword isolation in the extended schema profile."""

from decimal import Decimal
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

from admission import Refusal, Schema
from emit import Generator, constant
import generate as g

MIN = -(1 << 63)
MAX = (1 << 63) - 1
RULES = b'{"minimum":-1,"exclusiveMaximum":5}'
# Decimal constructs from the original spelling, including every fractional place.
NUMBERS = (
    ("0", 0),
    ("-0.00e100000", 0),
    ("-0", -1),
    ("0.0", 1),
    ("-0.01", 0),
    ("0.01", 0),
    ("1.0000000000000000000001", 1),
    ("-1.0000000000000000000001", -1),
    ("0.9999999999999999999999", 1),
    ("-0.9999999999999999999999", -1),
    ("1e2", 101),
    ("-1e2", -101),
    ("-1E+002", -100),
    ("0.00012300e6", 123),
    ("12300e-2", 123),
    ("9007199254740992.5", 9007199254740993),
    ("9007199254740993.0", 9007199254740993),
    ("9223372036854775807.000", MAX),
    ("9223372036854775807.001", MAX),
    ("9223372036854775806.999", MAX),
    ("9223372036854775808", MAX),
    ("-9223372036854775808", MIN),
    ("-9.223372036854775808e18", MIN),
    ("-9223372036854775808.001", MIN),
    ("-9223372036854775807.999", MIN),
    ("-9223372036854775809", MIN),
    ("1e100000", MAX),
    ("-1e100000", MIN),
    ("-1e-100000", 0),
    ("1e-100000", 1),
    ("0." + "0" * 100 + "7e101", 7),
    ("7" + "0" * 100 + "e-100", 7),
)
# These exceed Decimal's exponent range. Only the sign and nonzero digits matter.
EXTREMES = (
    ("1e" + "9" * 50, MAX, 1),
    ("-1e-" + "9" * 50, -1, 1),
    ("0e" + "9" * 50, 0, 0),
)


def checks(rows):
    for text, bound in NUMBERS:
        number = Decimal(text)
        yield (
            text,
            f"compare_number(input, 0usize, {constant(bound)})",
            (number > bound) - (number < bound),
        )
    for text, bound, expected in EXTREMES:
        yield text, f"compare_number(input, 0usize, {constant(bound)})", expected
    for text, rule in (
        ("-1.00", None),
        ("-1.000000000000000001", "minimum"),
        ("4.999999999999999999", None),
        ("50e-1", "exclusiveMaximum"),
        ("  5.0001  ", "exclusiveMaximum"),
        ("null", None),
        ("true", None),
        ('"10"', None),
        ("[6]", None),
        ("{}", None),
    ):
        yield text, "validate(input)", rows.index([rule, "/" + rule]) if rule else 0
    yield "1e", "validate(input)", 1


def app_source(cases):
    blocks = [
        g.PREAMBLE
        + 'use function @id("schema.generated.compare_number") from schema.generated as compare_number;'
    ]
    for i, (text, call, expected) in enumerate(cases):
        data = ", ".join(f"{n}u8" for n in text.encode())
        blocks.append(f"""@id("schema.app.probe{i}")
fn probe{i}() -> bool
{{
    let data = [{data}];
    let input = array_as_slice(data);
    {call} == {expected}
}}""")
    guards = "\n".join(
        f"if !probe{i}() {{ return {i + 1}; }}" for i in range(len(cases))
    )
    blocks.append('@id("schema.app.main")\nfn main() -> i64\n{\n' + guards + "\n0\n}\n")
    return "\n\n".join(blocks)


class Thresholds(unittest.TestCase):
    def test_numeric_scope(self):
        for kind in ({}, {"type": "number"}, {"type": ["integer", "number"]}):
            gen = Generator(
                Schema(g.encode(dict(kind, minimum=MIN, maximum=MAX)), extended=True)
            )
            source = gen.source()
            self.assertEqual(source.count(b"fn compare_number("), 1)
            self.assertIn(b"json.exact.exponent", source)
            self.assertNotIn(b"f64", source)
            with self.assertRaises(Refusal) as failure:
                Schema(g.encode(dict(kind, multipleOf=2)), extended=True)
            self.assertEqual(failure.exception.path, "/multipleOf")
        for raw in (RULES, b'{"type":"number","minimum":0}'):
            with self.assertRaises(Refusal) as failure:
                Schema(raw)
            self.assertEqual(failure.exception.code, "keyword")
        schema = Schema(b'{"type":"integer","multipleOf":2}', extended=True)
        self.assertNotIn(b"compare_number", Generator(schema).source())

    def test_bound_refusals(self):
        for keyword in ("minimum", "maximum", "exclusiveMinimum", "exclusiveMaximum"):
            for bad in (MIN - 1, MAX + 1, False, "3"):
                with self.assertRaises(Refusal) as failure:
                    Schema(g.encode({keyword: bad}), extended=True)
                self.assertEqual(
                    (failure.exception.code, failure.exception.path),
                    ("bound", "/" + keyword),
                )

    @unittest.skipUnless(os.environ.get("SPX"), "set SPX for generated Project replay")
    def test_generated_comparisons(self):
        compiler = Path(os.environ["SPX"]).resolve()
        with tempfile.TemporaryDirectory() as dest:
            work = Path(dest)
            generated, report = g.compile_module(RULES, compiler, work, extended=True)
            cases = list(checks(report["errors"]))
            app = work / "app"
            (app / "src/app.spx").write_text(app_source(cases))

            def run(*args):
                result = subprocess.run(
                    args, cwd=work, capture_output=True, text=True, timeout=90
                )
                self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
                return result.stdout

            run(compiler, "fmt", app)
            run(compiler, "fmt", app, "--check")
            self.assertEqual((app / "src/validator.spx").read_bytes(), generated)
            query = json.loads(
                run(
                    compiler,
                    "query",
                    app,
                    "--id",
                    "schema.generated.compare_number",
                    "--json",
                )
            )
            (row,) = query["matches"]
            self.assertTrue(row["persistent"])
            self.assertFalse(row["effects"])
            self.assertIn("json.exact.exponent", row["calls"])
            failed = int(run(compiler, "run", app))
            self.assertEqual(failed, 0, cases[failed - 1] if failed else None)
            if os.environ.get("SPX_RLIB"):
                library = Path(os.environ["SPX_RLIB"]).resolve()
                root = Path(__file__).resolve().parents[2]
                run(
                    "rustc",
                    "--edition=2021",
                    "-L",
                    f"dependency={library.parent}",
                    "--extern",
                    f"semaprax={library}",
                    root / "benchmarks/cross-language-v1/ailangcore/emit_entry.rs",
                    "-o",
                    work / "emit",
                )
                run(work / "emit")
                run("cc", "-std=c11", "-O1", "entry.c", "-lm", "-o", "native")
                self.assertEqual(run(work / "native"), "0\n")
                run(
                    "node", root / "examples/json-pointer/wasm.mjs", work / "entry.wasm"
                )
