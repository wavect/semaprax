"""Bounded matrix derivation and receipt checks."""

import copy
import unittest
from unittest.mock import patch

import linked_matrix as matrix


class Matrix(unittest.TestCase):
    def setUp(self):
        self.doc = {
            "types": {
                "outer": {
                    "kind": "record",
                    "fields": ["z", "a"],
                    "field_types": {"a": "choice"},
                },
                "choice": {"kind": "variant", "cases": {"c": ["x"]}},
            },
            "functions": [{"id": "root", "param_types": ["outer"], "result": "outer"}],
        }
        self.policy = {
            "schema": "semaprax.linked-matrix-policy.v1",
            "root": "root",
            "sink": {"kind": "return"},
        }

    def test_nested_order_and_limits(self):
        packet = matrix.derive(self.doc, self.policy)
        questions = packet["policies"]
        self.assertEqual(len(questions), 3)
        self.assertEqual(
            questions[0]["sources"],
            [
                {"index": 0, "path": [{"field": "a"}, {"tag": True}]},
                {"index": 0, "path": [{"field": "a"}, {"case": "c", "field": "x"}]},
                {"index": 0, "field": "z"},
            ],
        )
        for key in ("max_sources", "max_questions"):
            with self.subTest(key=key), self.assertRaises(ValueError):
                matrix.derive(self.doc, {**self.policy, key: 2})

    def test_recursive_shape_refused(self):
        self.doc["types"]["choice"]["field_types"] = {"x": "outer"}
        with self.assertRaises(ValueError):
            matrix.derive(self.doc, self.policy)

    def test_compact_replay_and_budget(self):
        q = matrix.derive(self.doc, self.policy)["policies"][0]
        row = {
            "policy": q,
            "decision": "deny",
            "boundaries": 2,
            "findings": [{"source": 1, "mode": "control"}],
        }
        report = {
            "policy": self.policy,
            "policy_digest": "p",
            "program_digest": "t",
            "report": {"decision": "deny", "questions": [row]},
        }
        data = matrix.render(report, compact=True)
        self.assertEqual(matrix.render(report, compact=True, prior=data), data)
        compact = matrix.review.decode(data)
        self.assertEqual(compact["sources"], q["sources"])
        self.assertEqual(compact["questions"], [[q["sink"], 2, [[1, "control", 1]]]])
        with self.assertRaises(ValueError):
            matrix.render(report, compact=True, limit=len(data) - 1)
        changed = copy.deepcopy(report)
        changed["report"]["questions"][0]["boundaries"] = 3
        with self.assertRaises(ValueError):
            matrix.render(changed, compact=True, prior=data)

    def test_matrix_calls_linked_evaluate(self):
        raw = matrix.review.encode(self.policy)
        with patch.object(
            matrix.linked, "evaluate", return_value={"decision": "no_violation"}
        ) as evaluate:
            result = matrix.matrix((self.doc, {}), raw)
        self.assertEqual(result["policy"], self.policy)
        self.assertEqual(
            len(matrix.review.decode(evaluate.call_args.args[1])["policies"]), 3
        )


if __name__ == "__main__":
    unittest.main()
