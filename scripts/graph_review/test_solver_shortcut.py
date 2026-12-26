"""Differential coverage for the body proof's syntactic shortcuts."""

import importlib.util
import unittest
from types import SimpleNamespace
from unittest.mock import patch

if importlib.util.find_spec("z3") is None:
    raise unittest.SkipTest("optional z3-solver required")

import z3  # noqa: E402
import body_proof  # noqa: E402
from test_body_terms import binary, function, integer, place  # noqa: E402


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

    def test_negated_reflexive_scalar_equality_skips_only_the_final_query(self):
        for typ in ("bool", "i64"):
            with self.subTest(typ=typ):
                node = function(place("x", typ))
                node["id"] = "identity"
                node["params"][0]["type_id"] = typ
                node["return_type_id"] = node["result"]["type_id"] = typ
                node["ensures_graph"] = [
                    binary("==", place("r", typ), place("x", typ), "bool")
                ]
                with patch.object(body_proof, "_check", body_proof._solve):
                    expected = body_proof.prove(node)
                with patch.object(
                    body_proof, "_solve", wraps=body_proof._solve
                ) as solve:
                    actual = body_proof.prove(node)
                self.assertEqual(actual, expected)
                self.assertEqual(actual["status"], "proved")
                # The domain witness and And(True, True) safety still use Z3.
                self.assertEqual(solve.call_count, 2)

    def test_equal_values_still_require_safe_evaluation(self):
        # Both zero and 0 / x lower to the same value, but x = 0 must fail.
        divided = binary("/", integer(0), place("x"))
        for phase in ("body", "ensures"):
            with self.subTest(phase=phase):
                node = function(divided if phase == "body" else integer(0))
                node["id"] = "zero"
                right = divided if phase == "ensures" else integer(0)
                node["ensures_graph"] = [binary("==", place("r"), right, "bool")]
                with patch.object(body_proof, "_check", body_proof._solve):
                    expected = body_proof.prove(node)
                actual = body_proof.prove(node)
                self.assertEqual(actual, expected)
                failure = next(
                    row for row in actual["obligations"] if row["phase"] == phase
                )
                self.assertEqual(failure["status"], "refuted")
                self.assertEqual(failure["reason"], "arithmetic")
                self.assertEqual(failure["args"], ["0"])

    def test_only_exact_negated_scalar_equality_is_recognized(self):
        x = z3.BitVec("shortcut_x", 64)
        y = z3.BitVec("shortcut_y", 64)
        with patch.object(body_proof, "_solve", side_effect=AssertionError):
            same = z3.Not((x + 1) == (x + 1))
            self.assertEqual(body_proof._check((x != y, same), [x]), ("unsat", None))
        conditions = [
            x == x,
            z3.Not(x == y),
            z3.Not(x == x + 0),
            z3.Not(z3.Or(x == x, x == y)),
        ]
        for other in (z3.Int("n"), z3.BitVec("small", 32), z3.BitVec("wide", 128)):
            conditions.append(z3.Not(other == other))
        for condition in conditions:
            with (
                self.subTest(condition=condition),
                patch.object(body_proof, "_solve", return_value=("unknown", None)) as solve,
            ):
                self.assertEqual(body_proof._check([condition], []), ("unknown", None))
                solve.assert_called_once()

    def test_reflexivity_cannot_mask_an_invalid_conjunct(self):
        flag = z3.Bool("flag")
        impossible = z3.Not(flag == flag)
        foreign = z3.Context()
        for bad in (object(), z3.BoolVal(True, foreign)):
            for terms in ([impossible, bad], [bad, impossible]):
                self.assertEqual(body_proof._check(terms, []), ("unknown", None))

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
