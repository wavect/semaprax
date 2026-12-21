"""Checked module profiles, exhaustive evaluation and internal String replay."""

import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

import owned_variants as check
import review


SOURCE = Path(__file__).with_name("owned_variant.spx").read_text()
WRONG = SOURCE.replace("wide { 2 }", "wide { 1 }")


@unittest.skipUnless(os.environ.get("SPX"), "SPX required")
class Installed(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.work = Path(temp.name)
        self.compiler = Path(os.environ["SPX"])
        self.source = self.work / "source.spx"

    def run_check(self, text, code=0, *extra):
        self.source.write_text(text)
        result = subprocess.run(
            [
                sys.executable,
                "-I",
                "-B",
                check.__file__,
                "--compiler",
                self.compiler,
                "--scratch",
                self.work,
                "--source",
                self.source,
                "--root",
                "text.width",
                *extra,
            ],
            cwd=self.work,
            capture_output=True,
            timeout=120,
        )
        self.assertEqual(self.source.read_text(), text)
        self.assertEqual(result.returncode, code, (result.stderr, result.stdout[-500:]))
        if code == 2:
            self.assertEqual(result.stdout, b"")
            return result.stderr
        self.assertEqual(result.stderr, b"")
        report = review.decode(result.stdout)
        self.assertEqual(result.stdout, review.encode(report))
        self.assertEqual(report["status"], "proved" if code == 0 else "refuted")
        self.assertEqual(report["authority"], "none")
        self.assertFalse(report["runtime_limits_proved"])
        return report

    def test_canonical_and_every_input(self):
        self.source.write_text(SOURCE)
        subprocess.run([self.compiler, "fmt", self.source], check=True, timeout=60)
        self.assertEqual(self.source.read_text(), SOURCE)
        report = self.run_check(SOURCE)
        rows = report["rows"]
        self.assertEqual(len(rows), 4)
        self.assertEqual([r["result"] for r in rows], [0, 0, 1, 2])
        self.assertEqual(
            [r["case"] for r in rows], ["text.empty"] * 2 + ["text.text"] * 2
        )
        self.assertEqual(rows[1]["fields"], {})
        self.assertEqual(rows[2]["fields"], {"text.value": "x", "text.marker": 1})
        self.assertEqual(rows[3]["fields"]["text.value"], "λ")
        self.assertTrue(all(r["replay"]["outcome"]["kind"] == "returned" for r in rows))

    def test_same_size_distinct_text_and_bool_return(self):
        text = SOURCE.replace("wide: bool) -> i64", "wide: bool) -> bool")
        text = text.replace(
            "if present { if wide { 2 } else { 1 } } else { 0 }",
            "if present { wide } else { false }",
        ).replace('"x"', '"μ"')
        text = text.replace(
            'if text == "λ" { string_len(text) } else { marker }',
            'if text == "λ" { string_len_chars(text) == marker } else { false }',
        ).replace("Empty {} => 0", "Empty {} => false")
        text = text.replace(
            "width(true, false)", "if width(true, false) { 1 } else { 0 }"
        )
        rows = self.run_check(text)["rows"]
        self.assertIs(rows[2]["result"], False)
        self.assertIs(rows[3]["result"], True)

    def test_refutation_on_input_outside_main_and_receipt_replay(self):
        self.assertNotEqual(SOURCE, WRONG)
        report = self.run_check(WRONG, 3)
        (bad,) = [r for r in report["rows"] if not r["passed"]]
        self.assertEqual(bad["args"], [True, True])
        self.assertEqual(bad["result"], 2)
        self.assertEqual(bad["replay"]["outcome"], check.regression.POST)
        receipt = self.work / "receipt"
        receipt.write_bytes(review.encode(report))
        self.assertEqual(self.run_check(WRONG, 3, "--verify", receipt), report)
        self.assertIn(b"stale receipt", self.run_check(SOURCE, 2, "--verify", receipt))

    def test_refuse_before_evaluation(self):
        effects = SOURCE.replace(
            "module text.choice;", "module text.choice;\npermit { fs.read }"
        )
        effects = effects.replace("-> i64", "-> i64 uses { fs.read }")
        for text, error in (
            (effects, b"effects"),
            (SOURCE.replace("match own", "match borrow"), b"unsupported graph"),
            (
                SOURCE.replace(
                    "ensures result", "requires present\n    ensures result"
                ),
                b"requires",
            ),
            (
                SOURCE.replace(
                    "else { marker }",
                    "else { if false { marker + 1 } else { marker } }",
                ),
                b"operator",
            ),
        ):
            with self.subTest(error=error):
                self.assertIn(error, self.run_check(text, 2))

    def test_bad_cleanup_and_replay_drift(self):
        raw, _ = review.compile_snapshot(self.compiler, SOURCE.encode())
        graph = review.decode(raw)
        node = next(n for n in graph["nodes"] if n["id"] == "text.width")
        match = node["body"]["tail"]
        self.assertEqual(match["result_ownership_mode"], "value")
        self.assertEqual(match["ownership_mode"], "own")
        with patch.dict(match, ownership_mode="borrow"):
            with self.assertRaisesRegex(ValueError, "match own"):
                check.profile(graph, "text.width")
        field = match["arms"][0]["pattern"]["fields"][0]
        with patch.dict(field, field="text.marker"):
            with self.assertRaisesRegex(ValueError, "field binding"):
                check.profile(graph, "text.width")

        node["cleanup"]["slots"] = []
        with self.assertRaisesRegex(ValueError, "cleanup"):
            check.profile(graph, "text.width")
        self.source.write_text(WRONG)
        with patch.object(check.regression, "run", return_value=(1, b"{}\n")):
            with self.assertRaisesRegex(ValueError, "envelope"):
                check.generate(self.compiler, self.source, "text.width")
