"""Offline release checks. No executable, source checkout or network required."""

from fractions import Fraction
import importlib.util
import json
from pathlib import Path
import unittest
from unittest.mock import patch

spec = importlib.util.spec_from_file_location(
    "json_probe", Path(__file__).with_name("measure.py")
)
m = importlib.util.module_from_spec(spec)
spec.loader.exec_module(m)

FILE = m.ROOT / "local.json"
PIN = "1c5d7723d752b4e5cda9e5d6be9a3bfb2163979d995cfffd8adb5d4d66554710"


class JsonRelease(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.doc = json.loads(FILE.read_bytes())
        cls.cases = cls.doc["cases"]
        with patch(
            "tiktoken.load.read_file", side_effect=RuntimeError("cache required")
        ):
            cls.enc = {
                key: m.tiktoken.get_encoding(key)
                for key in ("o200k_base", "cl100k_base")
            }

    def test_receipt(self):
        self.assertEqual(m.pin(FILE), PIN)
        self.assertEqual(FILE.read_bytes(), m.runner.encode(self.doc))
        self.assertEqual(self.doc["revision"], m.runner.RELEASE)
        self.assertEqual(self.doc["binary"], m.runner.BINARY)
        self.assertEqual(self.doc["sourcePins"], m.PINS)
        self.assertEqual(self.doc["drivers"], {p: m.pin(m.ROOT / p) for p in m.DRIVERS})
        self.assertIn(m.runner.RELEASE, self.doc["version"]["stdout"])
        self.assertEqual(set(self.doc["imports"]), {"std/json", "std/jsonschema"})
        for name, row in self.doc["imports"].items():
            self.assertEqual(row["source"], m.IMPORTS[name])
            m.validate_check(name, row["result"])

    def test_bad_fixture_does_not_count_as_missing_module(self):
        imports = self.doc["imports"]
        row = imports["std/jsonschema"]["result"]
        for invalid in (
            imports["std/json"]["result"],
            dict(row, exit=0),
            dict(row, stderr="warning"),
            dict(
                row,
                stdout=row["stdout"].replace("stdlib module not found", "parse error"),
            ),
            dict(row, stdout=row["stdout"].replace("std/map,", "std/jsonschema,")),
        ):
            with self.assertRaises(ValueError):
                m.validate_check("std/jsonschema", invalid)
        with self.assertRaises(ValueError):
            m.validate_check("std/json", row)

    def test_programs(self):
        self.assertEqual(len(self.cases), 44)
        self.assertEqual(set(self.cases), {tag for tag, _, _ in m.fixtures()})
        for tag, raw, accessor in m.fixtures():
            row = self.cases[tag]
            self.assertEqual(row["input"], raw)
            self.assertEqual(row["source"], m.source(raw, accessor))
            runs = row["runs"]
            self.assertEqual(set(runs), {"default", "bytecode", "strict"})
            for mode, actual in runs.items():
                self.assertEqual(actual, runs["default"], (tag, mode))
                for k, v in m.observe(actual).items():
                    self.assertEqual(v, actual[k])

    def test_host_failures_are_distinct_from_decode_errors(self):
        err = self.cases["malformed"]["runs"]["default"]
        for invalid in (
            dict(err, exit=1),
            dict(err, stderr="fatal"),
            dict(err, stdout=err["stdout"] + "None\n"),
            dict(err, stdout="None\n"),
        ):
            with self.assertRaises(ValueError):
                m.observe(invalid)

    def test_decimal_comparison_with_rationals(self):
        divergences = {}
        self.assertEqual(len(m.NUMBERS), 25)
        for token in m.NUMBERS:
            case = self.cases[token]
            self.assertEqual(case["input"], '{"n":' + token + "}")
            value = Fraction(token)
            valid = value.denominator == 1 and -(2**63) <= value <= 2**63 - 1
            expected = f"Some({value.numerator})" if valid else "None"
            self.assertEqual(case["exactInt"], expected)
            run = case["runs"]["strict"]
            if token == "1e400":
                self.assertIsNone(run["matchesExactInt"])
                continue
            self.assertEqual(run["decode"], "Ok")
            self.assertIs(run["matchesExactInt"], run["access"] == expected)
            if run["access"] != expected:
                divergences[token] = run["access"]
            if valid and str(value.numerator) == token:
                self.assertIn(f"JInt({token})", run["stdout"])
        self.assertEqual(
            divergences,
            {
                "9007199254740993.0": "Some(9007199254740992)",
                "9007199254740993e0": "Some(9007199254740992)",
                "-9007199254740993e0": "Some(-9007199254740992)",
                "9007199254740992.5": "Some(9007199254740992)",
                "0.99999999999999999": "Some(1)",
                "1.0000000000000001": "Some(1)",
                "-9223372036854775809": "Some(-9223372036854775808)",
                "9223372036854775807.0": "None",
            },
        )
        for token in ("-0", "-0.0"):
            self.assertIn(
                "JNumber(-0.0)", self.cases[token]["runs"]["strict"]["stdout"]
            )

    def test_duplicates_and_surrogates(self):
        def run(name):
            return self.cases[name]["runs"]["default"]

        for original, escaped in (
            ("duplicate", "escaped"),
            ("nested", "nested-escaped"),
            ("pair", "raw-scalar"),
            ("high", "replacement"),
            ("low", "replacement"),
        ):
            self.assertEqual(run(original), run(escaped))
            self.assertNotEqual(
                self.cases[original]["input"], self.cases[escaped]["input"]
            )
        for name in ("duplicate", "nested", "nested-parent", "reverse"):
            first, second = (2, 1) if name == "reverse" else (1, 2)
            text = run(name)["stdout"]
            self.assertLess(text.index(f"JInt({first})"), text.index(f"JInt({second})"))
            self.assertEqual(run(name)["access"], f"Some({first})")
        self.assertEqual(run("pair")["access"], 'Some("😀")')
        self.assertEqual(run("high")["access"], 'Some("�")')
        for tag in ("missing", "string"):
            self.assertEqual(run(tag)["access"], "None")

    def test_rejections(self):
        errors = {
            tag: case["runs"]["default"]
            for tag, case in self.cases.items()
            if case["runs"]["default"]["decode"] == "Err"
        }
        self.assertEqual(
            set(errors),
            {
                "malformed",
                "bad-escape",
                "leading-zero",
                "trailing",
                "trailing-text",
                "1e400",
            },
        )
        for row in errors.values():
            self.assertIsNone(row["access"])
        for tag, offset in (("trailing", 9), ("trailing-text", 7)):
            self.assertEqual(
                errors[tag]["stdout"],
                f'Err("decode: trailing data at offset {offset}")\n',
            )

    def test_full_costs(self):
        def verify(text, cost):
            expected = {"bytes": len(text.encode())}
            expected.update({k: len(e.encode(text)) for k, e in self.enc.items()})
            self.assertEqual(cost, expected)

        responses = [self.doc["version"]]
        for row in [*self.doc["imports"].values(), *self.cases.values()]:
            verify(row["source"], row["sourceCost"])
            responses.extend(row["runs"].values() if "runs" in row else [row["result"]])
        for response in responses:
            self.assertEqual(response["stderr"], "")
            verify(response["stdout"], response["responseCost"])


if __name__ == "__main__":
    unittest.main()
