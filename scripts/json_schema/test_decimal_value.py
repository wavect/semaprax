"""Interpreter replay for the bounded JSON decimal operations."""

from fractions import Fraction
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

import generate as g

DECIMAL = Path(__file__).with_name("decimal_value.spx")
COMPARISONS = (
    ("0", "-0.00e10000"),
    ("-0e-10000", "1e-10000"),
    ("-1e-10000", "0e+9999"),
    ("-1", "1"),
    ("1.20", "12e-1"),
    ("-0.00120e4", "-12"),
    ("0.012", "0.00121E+1"),
    ("-3.14", "-3.141"),
    ("1.00", "1.000000000000000000001"),
    ("9007199254740993", "9007199254740992.0"),
    ("-9223372036854775809", "-9223372036854775808"),
    ("18446744073709551616.00", "184467440737095516160e-1"),
    ("1e9999", "1e10000"),
    ("1e-10000", "0.1e-9999"),
    ("99e-10000", "1e-9998"),
    ("-2e+000010000", "-19e9999"),
    ("7" + "0" * 100 + "1", "7e101"),
    ("0." + "0" * 100 + "20e101", "2"),
)
INTEGERS = (
    "0.000e-10000",
    "-0",
    "1",
    "2.0",
    "1e308",
    "1e10000",
    "1e-10000",
    "-1.50",
    "-1.50e+1",
    "0.1",
    "0.0100e2",
    "1000e-3",
    "1000e-4",
    "18446744073709551616",
    "-9223372036854775809.00",
    "9007199254740993.0000000000000001",
)
MULTIPLES = (
    ("0e-10000", 3, 10000),
    ("-0.000", 7, -10000),
    ("0.3", 1, -1),
    ("0.30", 3, -1),
    ("0.30000000000000001", 1, -1),
    ("-0.125", 25, -3),
    ("-0.12499999999999999", 25, -3),
    ("1.2345", 12345, -4),
    ("1.2345", 12345, -3),
    ("1.230000", 3, -2),
    ("1.230001", 3, -2),
    ("1e10000", 3, -10000),
    ("3e10000", 3, -10000),
    ("3e-10000", 3, -10000),
    ("3e-10000", 3, 10000),
    ("1e55", 2**56, 0),
    ("1e56", 2**56, 0),
    ("1e23", 5**24, 0),
    ("1e24", 5**24, 0),
    ("90", 6, 0),
    ("90", 12, 0),
    ("90", 15, 0),
    ("90", 75, 0),
    ("99999999999999999", 99999999999999999, 0),
    ("99999999999999998", 99999999999999999, 0),
    ("9" * 102, 99999999999999999, 0),
    ("9" * 101, 99999999999999999, 0),
)
DOMAIN = (
    ("1e10000", True),
    ("-0.0E-10000", True),
    ("1e+0000010000", True),
    ("1e+0000010001", False),
    ("0e-10001", False),
    ("1e" + "9" * 100, False),
    ("1e-" + "0" * 100 + "9999", True),
    (r'{"e99999":"a\"e123456","v":[true,false,null]}', True),
    (r'{"v":"e-10001","x":[true,false,{"n":1E10001}]}', False),
)
NAMES = ("within_domain", "integral", "multiple", "compare")


def probes():
    for a, b in COMPARISONS:
        order = int(Fraction(a) > Fraction(b)) - int(Fraction(a) < Fraction(b))
        pos = len(a) + 2
        test = f"compare(input, 1usize, input, {pos}usize) == {order} && compare(input, {pos}usize, input, 1usize) == {-order}"
        yield f"[{a},{b}]", "within_domain(input) && " + test
    for a in INTEGERS:
        expected = Fraction(a).denominator == 1
        yield (
            f"[{a}]",
            f"within_domain(input) && integral(input, 1usize) == {str(expected).lower()}",
        )
    for a, coefficient, power in MULTIPLES:
        divisor = coefficient * Fraction(10) ** power
        expected = (Fraction(a) / divisor).denominator == 1
        yield (
            f"[{a}]",
            f"within_domain(input) && multiple(input, 1usize, {coefficient}, {power}) == {str(expected).lower()}",
        )
    for text, expected in DOMAIN:
        yield text, "within_domain(input)" if expected else "!within_domain(input)"


def program(cases):
    blocks = [
        "module schema.app;",
        'use function @id("std.data.json.scan.strict_end") from std.data.json.scan as strict_end;',
        *(
            f'use function @id("json.decimal.{n}") from json.decimal as {n};'
            for n in NAMES
        ),
    ]
    for i, (text, check) in enumerate(cases):
        data = ", ".join(f"{n}u8" for n in text.encode())
        blocks.append(f"""@id("schema.app.probe{i}")
fn probe{i}() -> bool
{{
    let data = [{data}];
    let input = array_as_slice(data);
    strict_end(input, 32usize, 1) == byte_len(input) && {check}
}}""")
    main = []
    for start in range(0, len(cases), 20):
        guards = "\n".join(
            f"if !probe{i}() {{ return {i + 1}; }}"
            for i in range(start, min(start + 20, len(cases)))
        )
        name = f"batch{start}"
        blocks.append(
            f'@id("schema.app.{name}")\nfn {name}() -> i64\n{{\n' + guards + "\n0\n}\n"
        )
        main.append(
            f"let failed{start} = {name}(); if failed{start} != 0 {{ return failed{start}; }}"
        )
    blocks.append(
        '@id("schema.app.main")\nfn main() -> i64\n{\n' + "\n".join(main) + "\n0\n}\n"
    )
    return "\n".join(blocks)


class DecimalValue(unittest.TestCase):
    @unittest.skipUnless(os.environ.get("SPX"), "set SPX for decimal Project replay")
    def test_numeric_project(self):
        compiler = Path(os.environ["SPX"]).resolve()
        cases = list(probes())
        with tempfile.TemporaryDirectory() as dest:
            app = Path(dest)
            src = app / "src"
            src.mkdir()
            (app / "semaprax.toml").write_text(g.MANIFEST)
            (src / "app.spx").write_text(program(cases))
            (src / "exact.spx").write_bytes(g.EXACT.read_bytes())
            (src / "validator.spx").write_bytes(DECIMAL.read_bytes())
            (src / "tests.spx").write_text(
                'module schema.tests;\n@id("schema.tests.main")\nfn main() -> i64 { 0 }\n'
            )

            def run(*args):
                result = subprocess.run(
                    [compiler, *args],
                    cwd=app,
                    text=True,
                    capture_output=True,
                    timeout=90,
                )
                self.assertEqual(
                    result.returncode, 0, (result.stdout + result.stderr)[-1500:]
                )
                return result.stdout

            run("fmt", app)
            run("fmt", app, "--check")
            self.assertEqual((src / "validator.spx").read_bytes(), DECIMAL.read_bytes())
            graph = json.loads(run("query", app, "--id", "json.decimal.", "--json"))
            self.assertEqual(graph["schema"], "semaprax.project-query.v1")
            rows = {r["id"]: r for r in graph["matches"]}
            for name in NAMES:
                row = rows["json.decimal." + name]
                self.assertTrue(row["persistent"])
                self.assertEqual(row["effects"], [])
            self.assertIn(
                "std.data.json.scan.decimal_end", rows["json.decimal.compare"]["calls"]
            )
            failure = int(run("run", app))
            self.assertEqual(failure, 0, cases[failure - 1] if failure else None)

            # Invalid divisor arguments must fail the checked precondition,
            # even for zero, whose valid multipleOf result is always true.
            for coefficient, power in (
                (0, 0),
                (10, 0),
                (10**17 + 1, 0),
                (1, -10001),
                (1, 10001),
            ):
                with self.subTest(coefficient=coefficient, power=power):
                    call = f"multiple(input, 0usize, {coefficient}, {power})"
                    (src / "app.spx").write_text(program([("0", call)]))
                    run("fmt", app)
                    result = subprocess.run(
                        [compiler, "run", app],
                        cwd=app,
                        text=True,
                        capture_output=True,
                        timeout=90,
                    )
                    self.assertEqual(result.returncode, 1)
                    self.assertIn(
                        '"domain_id":"semaprax.contract.v1","code":1', result.stderr
                    )
                    self.assertIn("json.decimal.multiple", result.stderr)
