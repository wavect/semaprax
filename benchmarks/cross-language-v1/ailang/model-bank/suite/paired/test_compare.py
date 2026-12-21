"""Offline input, coverage and reporting checks."""

import copy
import json
from pathlib import Path
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import compare as c  # noqa: E402


class Checks(unittest.TestCase):
    def test_batch_omissions_duplicates_and_ambiguity(self):
        for language in ("spx", "ailang"):
            self.assertEqual(len(c.batch_rows(language)), 2)
        parts = c.split_batch("residue=x == m\ninterval = x\ninterval=y\ncompose=\n")
        self.assertEqual(
            parts, dict(residue="x == m", interval=None, quotient=None, compose=None)
        )
        for text in (None, "residue=x\nextra", "residue=1\nnoise=y"):
            self.assertFalse(any(c.split_batch(text).values()))

    def test_lane_outcomes(self):
        self.assertEqual(c.classify(-9, b"", b""), "signal_9")
        self.assertEqual(c.classify(1, b"", b"error"), "exit_1")
        self.assertEqual(c.classify(0, b"0\n", b"warning"), "unexpected_stderr")
        self.assertEqual(c.classify(0, b"1\n", b""), "wrong_result")

    def test_retry_eligibility_is_independent_of_task_and_model(self):
        refused = []
        for task in c.suite.TASKS:
            for row in c.responses(task, "expression"):
                if c.eligible(task, row):
                    refused.append((task, row["model"]))
                self.assertTrue(c.eligible(task, dict(row, answer="ambiguous prose")))
                self.assertFalse(c.eligible(task, dict(row, answer="0")))
        self.assertEqual(refused, [("quotient", c.suite.MODELS[1])])

    def test_pairs_and_descriptions(self):
        for task in c.suite.TASKS:
            for language in c.LANGUAGES:
                rows = c.responses(task, language)
                self.assertEqual([r["model"] for r in rows], c.suite.MODELS)

    def test_admission(self):
        for expr in [
            "1 }",
            "0; import other",
            "1 // +2",
            "0\n\nor better 1",
            "positive(x)",
            "(" * 33 + "0" + ")" * 33,
            "0" * 4097,
        ]:
            self.assertIsNone(c.assemble("interval", expr))
        for expr in [
            "IO",
            "readFile(x)",
            "x -- 1",
            "x // x",
            "x\nexport func main() -> int = x",
            "x\nimport std/io",
            "(" * 33 + "1" + ")" * 33,
        ]:
            self.assertFalse(c.ail_admitted("interval", c.header("interval") + expr))
        self.assertTrue(c.assemble("compose", "positive(x)"))
        self.assertTrue(c.ail_admitted("compose", c.header("compose") + " positive(x)"))

    def test_vectors(self):
        for task, (_, oracle, public, hidden, *_) in c.suite.TASKS.items():
            vectors = c.stress(task)
            self.assertEqual(vectors, c.stress(task))
            self.assertEqual(len(set(vectors)), 32)
            self.assertFalse(set(public + hidden).intersection(vectors))
            spx = c.spx_app(task)
            ail = c.ail_app(task, vectors)
            for x, y, z in vectors:
                call = f"validate({x}, {y}, {z})"
                value = oracle(x, y, z)
                self.assertIn(f"eq({call}, {value})".encode(), spx)
                self.assertIn(f"({call} == {value})".encode(), ail)

    def test_retry_cannot_replace_answer_or_change_identity(self):
        task = "quotient"
        parent = c.responses(task, "expression")[1]
        path = c.BANKS["expression"]
        prompt = c.read(path / "retry.txt")
        raw = c.read(path / "retry.json")
        self.assertIsNone(c.assemble(task, parent["answer"]))
        self.assertEqual(c.retry(task, parent, raw, prompt)["model"], parent["model"])
        altered = json.loads(raw)
        altered["row"]["model"] = c.suite.MODELS[0]
        for p, r, s in [
            (parent, raw, prompt + b"\n"),
            (dict(parent, answer="x"), raw, prompt),
            (dict(parent, answer=parent["answer"] + " "), raw, prompt),
            (parent, json.dumps(altered).encode(), prompt),
        ]:
            with self.assertRaises(ValueError):
                c.retry(task, p, r, s)

    def test_cost_and_denominator(self):
        record = dict(
            input_tokens=2,
            output_tokens=1,
            answer_bytes=4,
            formatted={"project": c.unavailable()},
        )
        rows = [
            dict(copy.deepcopy(record), route=lang, raw={"project": c.unavailable()})
            for lang in c.LANGUAGES
            for _ in range(8)
        ]
        rows[-1]["retry"] = dict(
            record, formatted={"project": dict.fromkeys(c.PHASES, "passed")}
        )
        result = c.summary(rows)["expression"]
        self.assertEqual(
            (
                result["total"],
                result["attempts"],
                result["formatted"],
                result["after_retry"],
            ),
            (8, 9, 0, 1),
        )
        self.assertEqual(result["total_cost"]["input_tokens"], 18)
        self.assertIsNone(result["raw"])
        with self.assertRaises(ValueError):
            c.summary(rows[:-1])

    def test_stale_report(self):
        with tempfile.TemporaryDirectory() as d:
            old = Path(d) / "old"
            old.write_bytes(c.suite.render({"total": 8}, None))
            with self.assertRaises(ValueError):
                c.suite.render({"total": 7}, old)


if __name__ == "__main__":
    unittest.main()
