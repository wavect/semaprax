"""Offline admission, denominator and replay checks for the validation bank."""

import io
import json
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
import score  # noqa: E402


class Bank(unittest.TestCase):
    def setUp(self):
        self.prompt = score.read(score.PROMPT)
        self.bank = score.HERE / "bank.json"
        self.data = json.loads(self.bank.read_bytes())

    def test_exact_prompt_bindings_and_shape(self):
        rows = score.bank_rows(self.bank.read_bytes(), self.prompt)
        self.assertEqual(len(rows), 2)
        self.assertEqual(
            [r["model"] for r in rows], ["claude-haiku-5-5", "claude-sonnet-5-5"]
        )
        self.assertTrue(all(score.admitted(r["answer"]) for r in rows))
        with self.assertRaisesRegex(ValueError, "prompt"):
            score.bank_rows(self.bank.read_bytes(), self.prompt + b" ")
        with self.assertRaisesRegex(ValueError, "duplicate key"):
            score.bank_rows(b'{"rows":[],"rows":[]}', self.prompt)
        for key, value in (
            ("transport", ""),
            ("model", "latest"),
            ("input_tokens", True),
            ("model", rows[1]["model"]),
            ("status", "unavailable"),
            ("provider_envelope", {}),
        ):
            with self.subTest(key=key):
                altered = self.data | {"rows": [rows[0] | {key: value}, rows[1]]}
                with self.assertRaises(ValueError):
                    score.bank_rows(json.dumps(altered).encode(), self.prompt)

    def test_refuse_expanded_source(self):
        source = score.WRONG
        self.assertTrue(score.admitted(source))
        for changed in (
            "",
            " " + source,
            "~~~\n" + source,
            source + "// end",
            source + "fn more() {}",
            source.replace("kind != 7", "helper()"),
            source.replace("kind != 7", "version_evil"),
            source.replace("kind != 7", '"a"'),
            source[:-2],
            source.replace("kind != 7", "{" * 32 + "0" + "}" * 32),
            source + " " * 8192,
        ):
            self.assertFalse(score.admitted(changed))

    def test_recover_only_whitespace_changes(self):
        source = score.WRONG.rstrip("\n")
        for result in (
            None,
            source,
            score.WRONG.replace("version != 1", "version != 2"),
        ):
            with patch.object(score, "phase", return_value=result) as phase:
                status = score.recovery(None, None, {}, b"", source)
                self.assertEqual(status["outcome"], "refused")
                self.assertEqual(phase.call_count, 1)
        with patch.object(
            score, "phase", side_effect=[score.WRONG, "passed", "wrong_result"]
        ):
            status = score.recovery(None, None, {}, b"", source)
            self.assertEqual(status["outcome"], "failed")
            self.assertEqual(status["hidden"], "wrong_result")

    def test_controls_and_denominator(self):
        first, second = self.data["rows"]
        unavailable = first | dict(
            model="other-1",
            status="unavailable",
            answer=None,
            input_tokens=None,
            output_tokens=None,
        )
        malformed = second | dict(model="other-2", answer="not a candidate")
        self.data["rows"].extend([unavailable, malformed])
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp).resolve()
            bank = root / "input"
            bank.write_text(json.dumps(self.data))
            compiler = Path(sys.executable).resolve()
            with patch.object(score, "phase", return_value="passed"):
                with self.assertRaisesRegex(ValueError, "control drift"):
                    score.score(compiler, root, bank)
            with patch.object(
                score,
                "phase",
                side_effect=[
                    "passed",
                    "passed",
                    "passed",
                    "wrong_result",
                    "SPX-G170",
                    "SPX-G170",
                    score.WRONG,
                    "passed",
                    "wrong_result",
                    "passed",
                    "passed",
                    "failed",
                    "passed",
                ],
            ) as phase:
                report = score.score(compiler, root, bank)
            self.assertEqual(report["total"], 4)
            self.assertEqual(
                report["counts"], dict(passed=1, failed=1, refused=1, unavailable=1)
            )
            self.assertEqual(report["format_only_counts"]["ineligible"], 4)
            self.assertEqual(phase.call_count, 13)
            for i in (0, 2, 4, 7, 9, 11):
                public = phase.call_args_list[i].args[-1]
                hidden = phase.call_args_list[i + 1].args[-1]
                self.assertEqual(public[score.CANDIDATE], hidden[score.CANDIDATE])
                self.assertEqual(
                    [k for k in public if public[k] != hidden[k]], ["src/app.spx"]
                )

    def test_refuse_stale_score_without_output(self):
        with tempfile.TemporaryDirectory() as tmp:
            prior = Path(tmp) / "prior"
            prior.write_bytes(b"{}\n")
            args = [
                "score.py",
                "--scratch",
                tmp,
                "--compiler",
                sys.executable,
                "--bank",
                str(self.bank),
                "--verify",
                str(prior),
            ]
            output, err = io.BytesIO(), io.StringIO()
            with (
                patch.object(sys, "argv", args),
                patch.object(sys, "stderr", err),
                patch.object(sys, "stdout", io.TextIOWrapper(output)),
                patch.object(score, "score", return_value={"total": 2}),
            ):
                self.assertEqual(score.main(), 2)
                self.assertFalse(output.getvalue())
                self.assertIn("bank score mismatch", err.getvalue())


if __name__ == "__main__":
    unittest.main()
