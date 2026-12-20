import importlib.util
import unittest
from types import SimpleNamespace
from unittest.mock import patch


if importlib.util.find_spec("z3") is None:
    raise unittest.SkipTest("optional z3-solver required")

import z3  # noqa: E402
import body_proof  # noqa: E402


class BodyProofTest(unittest.TestCase):
    def run_proof(self, pre=(), body=None, post=()):
        x = z3.BitVec("x", 64)
        terms = SimpleNamespace(
            args=[x], pre=list(pre), body=body or (x, z3.BoolVal(True)), post=list(post)
        )
        node = {
            "id": "f",
            "requires_graph": [None] * len(pre),
            "ensures_graph": [None] * len(post),
        }
        with patch.object(body_proof.body_terms, "lower", return_value=terms):
            return body_proof.prove(node)

    def test_proved_and_missing_ensures(self):
        result = self.run_proof(post=[(z3.BoolVal(True), z3.BoolVal(True))])
        self.assertEqual(result["status"], "proved")
        self.assertEqual(result["obligations"][0]["args"], ["0"])
        self.assertEqual(self.run_proof()["status"], "incomplete")

    def test_impossible_preconditions(self):
        result = self.run_proof(
            pre=[(z3.BoolVal(False), z3.BoolVal(True))],
            post=[(z3.BoolVal(True), z3.BoolVal(True))],
        )
        self.assertEqual(result["status"], "incomplete")
        self.assertEqual(
            [o["status"] for o in result["obligations"]],
            ["proved", "incomplete", "blocked", "blocked"],
        )

    def test_body_fault_blocks_postcondition(self):
        result = self.run_proof(
            body=(z3.BitVecVal(0, 64), z3.BoolVal(False)),
            post=[(z3.BoolVal(False), z3.BoolVal(True))],
        )
        self.assertEqual(result["status"], "refuted")
        self.assertEqual(result["obligations"][1]["reason"], "arithmetic")
        self.assertEqual(result["obligations"][2]["status"], "blocked")

    def test_postcondition_refutation_and_order(self):
        result = self.run_proof(
            post=[
                (z3.BoolVal(False), z3.BoolVal(True)),
                (z3.BoolVal(True), z3.BoolVal(True)),
            ]
        )
        self.assertEqual(result["obligations"][2]["reason"], "postcondition")
        self.assertEqual(result["obligations"][3]["status"], "blocked")

    def test_refusal_retains_slots(self):
        node = {"id": "f", "requires_graph": [None, None], "ensures_graph": [None]}
        with patch.object(body_proof.body_terms, "lower", side_effect=ValueError):
            result = body_proof.prove(node)
        self.assertEqual(len(result["obligations"]), 5)
        self.assertTrue(all(o["status"] == "incomplete" for o in result["obligations"]))

    def test_clause_budget_retains_every_unanswered_site(self):
        node = {"id": "limit", "requires_graph": [], "ensures_graph": [{}] * 9}
        with patch.object(body_proof, "_solve", side_effect=AssertionError):
            result = body_proof.prove(node)
        self.assertEqual(result["status"], "incomplete")
        self.assertEqual(
            [o["index"] for o in result["obligations"][2:]], list(range(9))
        )
        self.assertEqual({o["status"] for o in result["obligations"]}, {"incomplete"})

    def test_unknown_never_proves(self):
        with patch.object(body_proof, "_check", return_value=("unknown", None)):
            result = self.run_proof(post=[(z3.BoolVal(True), z3.BoolVal(True))])
        self.assertEqual(result["status"], "incomplete")


if __name__ == "__main__":
    unittest.main()
