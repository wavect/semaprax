"""Focused protocol regressions for the four-task bank."""

from pathlib import Path
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import evaluate as suite  # noqa: E402


class SuiteTests(unittest.TestCase):
    def test_recorded_answers(self):
        for task in suite.TASKS:
            raw = suite.read(suite.HERE / f"{task}.json")
            prompt = suite.read(suite.HERE / f"{task}.txt")
            rows = suite.base.bank_rows(raw, prompt)
            self.assertEqual([r["model"] for r in rows], suite.MODELS)
            for row in rows:
                self.assertTrue(suite.tokens(task, row["answer"]))
            with self.assertRaises(ValueError):
                suite.base.bank_rows(raw, prompt + b"\n")

    def test_only_declared_expression(self):
        start = suite.prefix("residue")
        self.assertTrue(suite.tokens("residue", start + " x % m }"))
        for tail in [
            "stdout_write(x) }",
            "1 } fn f() -> i64 { 2 }",
            "positive(x) }",
            "1 // comment\n}",
            "1 /* 2 */ }",
            "x",
            "{ " * 33 + "0" + " }" * 34,
        ]:
            self.assertIsNone(suite.tokens("residue", start + tail))

    def test_vectors_and_projects_are_independent(self):
        for name, (_, oracle, public, secret, *_) in suite.TASKS.items():
            project, overlay = suite.project(name)
            self.assertTrue(set(public).isdisjoint(secret))
            for vector in secret:
                call = f"validate({', '.join(map(str, vector))})".encode()
                self.assertNotIn(call, b"".join(project.values()))
                self.assertIn(call, overlay)
                self.assertIs(type(oracle(*vector)), int)
        self.assertEqual(suite.TASKS["quotient"][1](-7, 3, 9), -3)
        self.assertEqual(suite.TASKS["residue"][1](-7, 3, 9), 2)

    def test_refusals_and_partial_success_remain_in_denominator(self):
        rows = [
            {m: dict(public="passed", hidden=h) for m in suite.MODES}
            for h in ["passed", "wrong_result", "refused"]
        ]
        self.assertEqual(
            suite.summary(rows), dict(total=3, raw=1, add_lf=1, formatter=1)
        )

    def test_byte_exact_replay(self):
        data = {"overall": {"total": 8, "raw": 0}}
        with tempfile.TemporaryDirectory() as t:
            path = Path(t) / "score"
            raw = suite.render(data, None)
            path.write_bytes(raw)
            self.assertEqual(raw, suite.render(data, path))
            path.write_bytes(raw + b" ")
            with self.assertRaises(ValueError):
                suite.render(data, path)


if __name__ == "__main__":
    unittest.main()
