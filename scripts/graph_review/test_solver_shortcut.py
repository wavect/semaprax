"""Differential coverage for the body proof's syntactic shortcuts."""

import importlib.util
import unittest
from types import SimpleNamespace
from unittest.mock import patch

if importlib.util.find_spec("z3") is None:
    raise unittest.SkipTest("optional z3-solver required")

import z3  # noqa: E402
import body_proof  # noqa: E402
from test_body_terms import binary, expr, function, integer, place  # noqa: E402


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

    def test_exact_negated_pair_of_true_literals(self):
        flag = z3.Bool("flag")
        t, f = z3.BoolVal(True), z3.BoolVal(False)
        impossible = z3.Not(z3.And(t, t))
        with patch.object(body_proof, "_solve", side_effect=AssertionError):
            for conditions in ([impossible], (flag, impossible), [impossible, flag]):
                self.assertEqual(body_proof._check(conditions, [flag]), ("unsat", None))
        ordinary = [
            z3.And(t, t),
            z3.Not(z3.And(t)),
            z3.Not(z3.And(t, t, t)),
            z3.Not(z3.And(f, t)),
            z3.Not(z3.And(t, f)),
            z3.Not(z3.And(t, flag)),
            z3.Not(z3.And(flag, t)),
            z3.Not(z3.And(t, flag == flag)),
            z3.Not(z3.And(z3.And(t, t), t)),
            z3.Not(z3.Or(t, t)),
            z3.Not(impossible),
        ]
        for condition in ordinary:
            with (
                self.subTest(condition=condition),
                patch.object(body_proof, "_solve", return_value=("unknown", None)) as solve,
            ):
                self.assertEqual(body_proof._check([condition], []), ("unknown", None))
                solve.assert_called_once_with([condition], [])

    def test_negated_pair_cannot_mask_an_invalid_conjunct(self):
        t = z3.BoolVal(True)
        impossible = z3.Not(z3.And(t, t))
        foreign = z3.Context()
        for bad in (object(), z3.BitVec("bad", 64), z3.BoolVal(True, foreign)):
            for terms in ([impossible, bad], [bad, impossible]):
                self.assertEqual(body_proof._check(terms, []), ("unknown", None))

    def test_identity_keeps_domain_witness_after_both_shortcuts(self):
        for typ in ("bool", "i64"):
            direct = place("x", typ)
            block = expr("block", typ, statements=[], tail=direct)
            for body in (direct, block):
                with self.subTest(typ=typ, body=body["kind"]):
                    self.check_identity(typ, body)

    def check_identity(self, typ, body):
        node = function(body)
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
        # Block and equality safety are both literal pairs. Only
        # the satisfiable domain query should still need a model.
        solve.assert_called_once()
        domain = actual["obligations"][0]
        self.assertEqual(domain["phase"], "domain")
        self.assertEqual(domain["args"], ["false" if typ == "bool" else "0"])

    def test_literal_pair_does_not_skip_a_false_postcondition_or_later_blocking(self):
        t = z3.BoolVal(True)
        pair = z3.And(t, t)
        x = z3.BitVec("shortcut_x", 64)
        post = [(x == 0, pair), (t, pair)]
        expected = self.proof([(t, pair)], (x, pair), post, ordinary=True)
        with patch.object(body_proof, "_solve", wraps=body_proof._solve) as solve:
            actual = self.proof([(t, pair)], (x, pair), post)
        self.assertEqual(actual, expected)
        self.assertEqual(solve.call_count, 2)
        failure, blocked = actual["obligations"][-2:]
        self.assertEqual(failure["reason"], "postcondition")
        self.assertNotEqual(int(failure["args"][0]), 0)
        self.assertEqual(blocked["status"], "blocked")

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

    def test_only_exact_terminal_negation_within_the_condition_bound(self):
        p, q = z3.Bools("premise_p premise_q")
        term = z3.And(p, q)
        for conditions in (
            [p, z3.Not(p)],
            (term, term, z3.Not(z3.And(p, q))),
            [q] * 31 + [p, z3.Not(p)],
        ):
            expected = body_proof._solve(conditions, [])
            self.assertEqual(expected, ("unsat", None))
            with patch.object(body_proof, "_solve", side_effect=AssertionError):
                self.assertEqual(body_proof._check(conditions, []), expected)

        for conditions in (
            [], [z3.Not(p)], [p, z3.Not(q)], [z3.Not(p), p],
            [p, z3.Not(p), q], [term, z3.Not(p)],
            [term, z3.Not(z3.And(q, p))], [p, z3.Not(z3.And(p, True))],
            [p] * 33 + [z3.Not(p)],
        ):
            with patch.object(body_proof, "_solve", wraps=body_proof._solve) as solve:
                actual = body_proof._check(conditions, [])
                solve.assert_called_once_with(conditions, [])
            self.assertEqual(actual, body_proof._solve(conditions, []))

    def test_premise_match_requires_full_validation(self):
        p = z3.Bool("premise")
        other = z3.Bool("premise", z3.Context())
        for bad in (object(), z3.BitVec("bad", 64), other):
            with patch.object(body_proof, "_negates_premise", side_effect=AssertionError):
                for conditions in ([p, bad, z3.Not(p)], [bad, p, z3.Not(p)]):
                    self.assertEqual(body_proof._check(conditions, []), ("unknown", None))
        self.assertEqual(body_proof._check([p, z3.Not(other)], []), ("unknown", None))

    def compare_lowered(self, node, counts):
        def run():
            with patch.object(z3, "Solver", wraps=z3.Solver) as solver:
                return body_proof.prove(node), solver.call_count

        with patch.object(body_proof, "_check", body_proof._solve):
            expected, fresh = run()
        with patch.object(body_proof, "_negates_premise", return_value=False):
            previous, prior = run()
        actual, current = run()
        self.assertEqual(previous, expected)
        self.assertEqual(actual, expected)
        self.assertEqual((fresh, prior, current), counts)
        return actual

    def test_lowered_premise_reuse_keeps_domain_witness_and_counterexample(self):
        node = function(place("x"))
        node["id"] = "seven"
        for n, counts in ((1, (5, 2, 1)), (8, (26, 9, 1))):
            node["requires_graph"] = [binary("==", place("x"), integer(7), "bool")] * n
            node["ensures_graph"] = [binary("==", place("r"), integer(7), "bool")] * n
            proof = self.compare_lowered(node, counts)
            self.assertEqual(proof["status"], "proved")
            self.assertEqual(proof["obligations"][n]["args"], ["7"])
        node["requires_graph"] = node["requires_graph"][:1]
        node["ensures_graph"] = [binary("==", place("r"), integer(8), "bool")]
        failure = self.compare_lowered(node, (5, 2, 2))["obligations"][-1]
        self.assertEqual(failure["reason"], "postcondition")
        self.assertEqual(failure["args"], ["7"])

    def test_only_the_second_repeated_guarantee_has_a_premise(self):
        node = function(place("x"))
        node["id"] = "repeat"
        node["ensures_graph"] = [binary(">=", place("r"), place("x"), "bool")] * 2
        proof = self.compare_lowered(node, (6, 3, 2))
        self.assertEqual(proof["status"], "proved")

    def test_lowered_premise_cannot_skip_safety_or_admit_an_empty_domain(self):
        # The value of 0 / x lowers to zero even where evaluation is unsafe.
        node = function(place("x"))
        node["id"] = "division"
        node["requires_graph"] = [binary("==", integer(0), place("x"), "bool")]
        divided = binary("/", integer(0), place("x"))
        node["ensures_graph"] = [binary("==", divided, place("r"), "bool")]
        failure = self.compare_lowered(node, (4, 2, 2))["obligations"][-1]
        self.assertEqual(failure["reason"], "arithmetic")
        self.assertEqual(failure["args"], ["0"])

        x = place("x", "bool")
        node = function(x)
        node["id"] = "empty"
        node["params"][0]["type_id"] = "bool"
        node["return_type_id"] = node["result"]["type_id"] = "bool"
        node["requires_graph"] = [x, expr("unary", "bool", op="!", value=x)]
        node["ensures_graph"] = [place("r", "bool")]
        proof = self.compare_lowered(node, (3, 1, 0))
        self.assertEqual(proof["status"], "incomplete")
        self.assertEqual(proof["obligations"][2]["reason"], "impossible preconditions")
        self.assertEqual(proof["obligations"][-1]["status"], "blocked")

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
