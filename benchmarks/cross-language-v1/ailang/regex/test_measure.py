"""Offline checks for the pinned std/regex receipt, with cached vocabularies."""

import importlib.util
import json
from pathlib import Path
import unittest
from unittest.mock import patch

spec = importlib.util.spec_from_file_location(
    "regex_probe", Path(__file__).with_name("measure.py")
)
m = importlib.util.module_from_spec(spec)
spec.loader.exec_module(m)

FILE = m.ROOT / "local.json"
PIN = "0472ff36637f1d9760d793fefb9f358538fd8b5b95d152c339b04d3f789443ca"
ERRORS = {
    "(?=cat)": "invalid or unsupported Perl syntax: `(?=`",
    "(?<=c)at": "invalid named capture: `(?<=c)at`",
    r"(a)\1": r"invalid escape sequence: `\1`",
    "[a": "missing closing ]: `[a`",
    "a{3,2}": "invalid repeat count: `{3,2}`",
}


class RegexRelease(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.doc = json.loads(FILE.read_bytes())
        cls.cases = cls.doc["cases"]
        cls.controls = cls.doc["controls"]
        with patch(
            "tiktoken.load.read_file", side_effect=RuntimeError("cache required")
        ):
            cls.enc = {
                k: m.tiktoken.get_encoding(k) for k in ("o200k_base", "cl100k_base")
            }

    def test_receipt(self):
        self.assertEqual(m.pin(FILE), PIN)
        self.assertEqual(FILE.read_bytes(), m.runner.encode(self.doc))
        self.assertEqual(self.doc["revision"], m.runner.RELEASE)
        self.assertEqual(self.doc["binary"], m.runner.BINARY)
        self.assertEqual(self.doc["sourcePins"], m.PINS)
        self.assertEqual(self.doc["drivers"], {p: m.pin(m.ROOT / p) for p in m.DRIVERS})
        self.assertIn(m.runner.RELEASE, self.doc["version"]["stdout"])
        self.assertEqual(self.doc["tokenizer"], m.tiktoken.__version__)

    def test_cases_and_modes(self):
        self.assertEqual(len(self.cases), 35)
        self.assertEqual(
            {case["pattern"] for case in self.cases if case["expected"] is None},
            set(ERRORS),
        )
        for (pat, text, expected), case in zip(m.CASES, self.cases, strict=True):
            self.assertEqual((case["pattern"], case["text"]), (pat, text))
            self.assertIs(case["expected"], expected)
            self.assertEqual(case["source"], m.source(pat, text))
            self.assertEqual(set(case["runs"]), {"default", "bytecode", "strict"})
            for mode, run in case["runs"].items():
                self.assertEqual(run, case["runs"]["default"], (pat, text, mode))
                if expected is None:
                    message = "error parsing regexp: " + ERRORS[pat]
                    self.assertEqual(run["stdout"], f"Err({json.dumps(message)})\n")
                    self.assertEqual(run["compile"], "Err")
                    self.assertIsNone(run["matched"])
                else:
                    self.assertEqual(run["compile"], "Ok")
                    self.assertIs(run["matched"], expected or "\u0301" in text)
        for mode in ("default", "bytecode", "strict"):
            stats = self.doc["summary"][mode]
            self.assertEqual(stats, m.summary(self.cases, mode))
            self.assertEqual(
                stats, dict(matches=17, nonmatches=13, rejected=5, disagreements=2)
            )

    def test_escaped_combining_marks(self):
        raw = [case for case in self.cases if "\u0301" in case["text"]]
        self.assertEqual([c["text"] for c in raw], ["e\u0301", "cafe\u0301"])
        for case, control in zip(raw, self.controls, strict=True):
            for k in ("text", "pattern", "expected"):
                self.assertEqual(case[k], control[k])
            self.assertIs(case["expected"], False)
            self.assertEqual(
                control["source"], case["source"].replace("\u0301", r"\u0301")
            )
            self.assertEqual(set(control["runs"]), set(case["runs"]))
            for mode, row in control["runs"].items():
                self.assertEqual(row["stdout"], "Ok(false)\n")
                self.assertEqual(case["runs"][mode]["stdout"], "Ok(true)\n")

    def test_failed_or_malformed_runs_never_count_as_compile_errors(self):
        err = self.cases[-1]["runs"]["strict"]
        for invalid in (
            dict(err, exit=1),
            dict(err, stderr="fatal"),
            dict(err, stdout=err["stdout"] + "Ok(false)\n"),
            dict(err, stdout='Err("module missing")\n'),
            dict(err, stdout="Ok(false)"),
            dict(err, stdout="false\n"),
        ):
            with self.assertRaises(ValueError):
                m.observe(invalid)
        self.assertIs(m.observe(err)["matched"], None)
        self.assertIs(m.observe(dict(err, stdout="Ok(false)\n"))["matched"], False)

    def test_run_fields_and_full_costs(self):
        def verify(text, cost):
            expected = {"bytes": len(text.encode())}
            expected.update({k: len(e.encode(text)) for k, e in self.enc.items()})
            self.assertEqual(cost, expected)

        version = self.doc["version"]
        verify(version["stdout"], version["responseCost"])
        for case in self.cases + self.controls:
            verify(case["source"], case["sourceCost"])
            for row in case["runs"].values():
                actual = m.observe(row)
                self.assertEqual(row["compile"], actual["compile"])
                self.assertIs(row["matched"], actual["matched"])
                verify(row["stdout"], row["responseCost"])


if __name__ == "__main__":
    unittest.main()
