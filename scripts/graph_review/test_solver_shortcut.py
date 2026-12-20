"""Differential coverage for the body proof's literal-false shortcut."""

import importlib.util
import unittest
from types import SimpleNamespace
from unittest.mock import patch

if importlib.util.find_spec("z3") is None:
    raise unittest.SkipTest("optional z3-solver required")

import z3  # noqa: E402
import body_proof  # noqa: E402


class SolverShortcutTest(unittest.TestCase):
    def proof(self, pre, body, post, ordinary=False):
        x = z3.BitVec("shortcut_x", 64)
        terms = SimpleNamespace(args=[x], pre=pre, body=body, post=post)
        node = {
            "id": "f",
            "requires_graph": [None] * len(pre),
            "ensures_graph": [None] * len(post),
        }
        with patch.object(body_proof.body_terms, "lower", return_value=terms):
            if ordinary:
                with patch.object(body_proof, "_check", body_proof._solve):
                    return body_proof.prove(node)
            return body_proof.prove(node)

    def test_complete_proofs_match_fresh_solver(self):
        x = z3.BitVec("shortcut_x", 64)
        t, f = z3.BoolVal(True), z3.BoolVal(False)
        cases = [
            ([], (x, t), [(x == x, t)]),
            ([(x > 0, t)], (x, t), [(x > 0, t)]),
            ([(f, t)], (x, t), [(t, t)]),
            ([], (x, f), [(t, t)]),
            ([], (x, t), [(f, t), (t, t)]),
            ([], (x, t), [(t, f)]),
        ]
        for pre, body, post in cases:
            with self.subTest(pre=pre, body=body, post=post):
                self.assertEqual(
                    self.proof(pre, body, post),
                    self.proof(pre, body, post, ordinary=True),
                )

    def test_obvious_false_skips_solver(self):
        with patch.object(body_proof, "_solve", side_effect=AssertionError):
            self.assertEqual(
                body_proof._check([z3.Not(z3.BoolVal(True))], []), ("unsat", None)
            )
            self.assertEqual(
                body_proof._check([z3.BoolVal(False)], []), ("unsat", None)
            )

    def test_unknown_and_malformed_inputs_fail_closed(self):
        x = z3.Bool("shortcut_unknown")
        with patch.object(
            body_proof, "_solve", return_value=("unknown", None)
        ) as solve:
            self.assertEqual(body_proof._check([x], []), ("unknown", None))
            solve.assert_called_once()
        self.assertEqual(
            body_proof._check([z3.BoolVal(False), object()], []), ("unknown", None)
        )
        foreign = z3.Context()
        self.assertEqual(
            body_proof._check([z3.BoolVal(False), z3.BoolVal(True, foreign)], []),
            ("unknown", None),
        )


if __name__ == "__main__":
    unittest.main()
