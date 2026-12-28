"""Single-file compiler verdicts for the grammar experiment (#3101)."""

import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest import mock

import verdict

FMT = ["fmt", "main.spx", "--check", "--json"]
CHECK = ["check", "main.spx"]
CLEAN = dict(schema="semaprax.fmt-check.v1", checked=1, canonical=True, changes=[])
DRIFT = dict(CLEAN, canonical=False, changes=[dict(path="main.spx", replacement="error[SPX-P106]")])
ERROR = dict(code="SPX-P106", severity="error", message="bad cast")
WARNING = dict(code="SPX-S103", severity="warning", message="error[SPX-P106]")
VERIFIED = dict(status="verified", path="main.spx")


class Verdict(unittest.TestCase):
    def score(self, command, status, *rows, stderr=""):
        stdout = "".join((row if isinstance(row, str) else json.dumps(row)) + "\n" for row in rows)
        result = subprocess.CompletedProcess(command, status, stdout, stderr)
        with mock.patch.object(verdict.subprocess, "run", return_value=result) as run:
            code = verdict.refusal("spx", command)
        self.assertIn("--json", run.call_args.args[0])
        return code

    def test_fmt_only_top_level_errors_are_refusals(self):
        self.assertIsNone(self.score(FMT, 0, CLEAN))
        self.assertIsNone(self.score(FMT, 1, DRIFT))
        self.assertEqual(self.score(FMT, 1, ERROR), "SPX-P106")
        self.assertEqual(self.score(FMT, 1, dict(ERROR, code="SPX-T268")), "SPX-T268")

    def test_invalid_or_ambiguous_format_verdict_aborts_scoring(self):
        for status, rows in [
            (0, []), (1, ["not JSON"]), (1, [{}]), (1, [None]), (1, [DRIFT, ERROR]),
            (1, ['{"severity":"error","code":"SPX-P106","code":"SPX-T268"}']),
            (0, [ERROR]), (1, [WARNING]), (1, [CLEAN]), (0, [DRIFT]),
            (0, [dict(CLEAN, checked=True)]), (0, [dict(CLEAN, canonical=1)]),
            (0, [dict(CLEAN, schema="other")]), (1, [dict(DRIFT, checked=2)]),
            (1, [dict(DRIFT, changes=[])]), (1, [dict(DRIFT, changes=[{}])]),
            (1, [dict(DRIFT, changes=[dict(path="other.spx")])]),
            (1, [dict(DRIFT, **ERROR)]), (1, [dict(ERROR, code="SPX-I001")]),
            (2, [ERROR]), (-9, [CLEAN]),
        ]:
            with self.subTest(status=status, rows=rows), self.assertRaises(RuntimeError):
                self.score(FMT, status, *rows)
        with self.assertRaises(RuntimeError):
            self.score(FMT, 0, CLEAN, stderr="compiler crashed")

    def test_check_requires_a_verified_row_or_consistent_errors(self):
        self.assertIsNone(self.score(CHECK, 0, WARNING, VERIFIED))
        self.assertEqual(self.score(CHECK, 1, WARNING, ERROR, ERROR), "SPX-P106")
        for status, rows in [
            (0, []), (0, [WARNING]), (0, [ERROR, VERIFIED]), (0, [VERIFIED, VERIFIED]),
            (1, [VERIFIED]), (1, [WARNING]), (1, [ERROR, {"code": "SPX-I001"}]),
            (1, [ERROR, "bad output"]), (2, [ERROR]),
        ]:
            with self.subTest(status=status, rows=rows), self.assertRaises(RuntimeError):
                self.score(CHECK, status, *rows)


@unittest.skipUnless(os.environ.get("SEMAPRAX_GRAMMAR_COMPILER"), "needs a compiler")
class Live(unittest.TestCase):
    def test_canonical_drift_and_refusals(self):
        compiler = os.environ["SEMAPRAX_GRAMMAR_COMPILER"]
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory).resolve() / "main.spx"
            for text, expected in [
                ('module main;\n\n@id("main.main")\nfn main() -> i64\n{\n    0\n}\n', None),
                ('fn main() { println("error[SPX-P106]"); }\n', None),
                ("fn main() -> i64 { 1 as b }\n", "SPX-P106"),
                ("fn count(xs: [i64; 4]) -> i64 { 0 }\nfn main() -> i64 { 0 }\n", "SPX-T268"),
            ]:
                with self.subTest(source=text):
                    path.write_text(text, encoding="utf-8")
                    for command in (["fmt", str(path), "--check", "--json"], ["check", str(path)]):
                        self.assertEqual(verdict.refusal(compiler, command), expected)
                    self.assertEqual(path.read_text(encoding="utf-8"), text)
