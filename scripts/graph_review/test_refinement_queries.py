"""Small finite oracles and adversarial model checks for contract refinement."""

from dataclasses import replace
import importlib.util
from pathlib import Path
import sys
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
if importlib.util.find_spec("z3") is None:
    raise unittest.SkipTest("optional z3-solver required")

import z3  # noqa: E402

import refinement_queries as queries  # noqa: E402
from refinement_terms import Terms  # noqa: E402


class RefinementQueries(unittest.TestCase):
    def setUp(self):
        self.x = z3.BitVec("x0", 64)
        self.answer = z3.BitVec("answer", 64)
        self.yes = z3.BoolVal(True)
        self.exact = Terms(
            [self.x],
            self.answer,
            z3.And(self.x >= 0, self.x <= 100),
            self.answer == self.x + 1,
            self.x + 1,
            self.yes,
        )

    def test_independent_results_after_inconclusive_search(self):
        real = queries.body_proof._check

        def retry(side):
            def check(conditions, args, **options):
                if args:
                    return "unknown", None
                return real(conditions, args, **options)

            with patch.object(queries.body_proof, "_check", side_effect=check):
                return queries.ambiguity(side)

        exact = retry(self.exact)
        self.assertEqual(exact["status"], "unsat")
        self.assertEqual(exact["recovered_from"], "independent_results")
        # A second answer is allowed at just one admitted input. A pair
        # without an interpreter replay must not become a confirmed failure.
        wide = replace(
            self.exact,
            permits=z3.Or(self.exact.permits, z3.And(self.x == 37, self.answer == 909)),
        )
        row = retry(wide)
        self.assertEqual(row["status"], "unknown")
        self.assertNotIn("recovered_from", row)
        self.assertIsNone(row["value"])
        outside = replace(self.exact, permits=z3.Or(self.exact.permits, self.x < 0))
        self.assertEqual(retry(outside)["status"], "unsat")

    def test_unknown_pair_and_pinned_proposal_never_prove_uniqueness(self):
        with patch.object(
            queries.body_proof, "_check", return_value=("unknown", None)
        ) as check:
            row = queries.ambiguity(self.exact)
            self.assertEqual(row["status"], "unknown")
            self.assertEqual(check.call_count, 2)
            check.reset_mock()
            proposal = {"arguments": ["37"], "value": "38"}
            self.assertEqual(
                queries.ambiguity(self.exact, proposal)["status"], "unknown"
            )
            check.assert_called_once()

    def test_interior_disjunction_separates_permission_from_return(self):
        wide = replace(
            self.exact,
            permits=z3.Or(self.exact.permits, z3.And(self.x == 37, self.answer == 909)),
        )
        rows = queries.compare(self.exact, wide)
        self.assertEqual(
            [r["name"] for r in rows],
            [
                "lost_input",
                "gained_input",
                "added_result",
                "removed_result",
                "before_ambiguous",
                "after_ambiguous",
                "changed_return",
                "shared_input",
            ],
        )
        for row in rows:
            if row["name"] in ("added_result", "after_ambiguous"):
                self.assertEqual(
                    (row["status"], row["arguments"], row["value"]),
                    ("sat", ["37"], "909"),
                )
            elif row["name"] == "shared_input":
                self.assertEqual(row["status"], "sat")
                self.assertIn(int(row["arguments"][0]), range(101))
                self.assertIsNone(row["value"])
            else:
                self.assertEqual(
                    (row["status"], row["arguments"], row["value"]),
                    ("unsat", None, None),
                )

    def test_small_domain_matches_exhaustive_search(self):
        # A finite set of signed inputs and both Boolean answers. Each mask
        # permits the actual result plus its complement at selected inputs.
        def terms(domain, extra, flip):
            actual = (self.x < 0) if flip else (self.x >= 0)
            return Terms(
                [self.x],
                z3.Bool("answer"),
                z3.Or(*[self.x == v for v in sorted(domain)]),
                z3.Or(
                    z3.Bool("answer") == actual, *[self.x == v for v in sorted(extra)]
                ),
                actual,
                self.yes,
            )

        def allowed(domain, extra, flip):
            actual = {(v, (v < 0) if flip else (v >= 0)) for v in domain}
            return actual, actual | {(v, not b) for v, b in actual if v in extra}

        scenarios = [
            ({-2, -1, 0}, {-2}, False),
            ({-1, 0, 1}, {0}, True),
            ({1, 2}, set(), False),
            ({-2, -1, 0, 1, 2}, {0, 1, 2}, False),
        ]
        for old in scenarios:
            for new in scenarios:
                with self.subTest(old=old, new=new):
                    a, p = allowed(*old)
                    b, q = allowed(*new)
                    shared = old[0] & new[0]
                    choices = [
                        {(v, None) for v in old[0] - new[0]},
                        {(v, None) for v in new[0] - old[0]},
                        {(v, r) for v, r in q - p if v in shared},
                        {(v, r) for v, r in p - q if v in shared},
                        p - a,
                        q - b,
                        {(v, None) for v, _ in a - b if v in shared},
                        {(v, None) for v in shared},
                    ]
                    rows = queries.compare(terms(*old), terms(*new))
                    for row, witnesses in zip(rows, choices, strict=True):
                        self.assertEqual(row["status"], "sat" if witnesses else "unsat")
                        if witnesses:
                            valid = [
                                ([str(x)], None if r is None else str(r).lower())
                                for x, r in witnesses
                            ]
                            self.assertIn((row["arguments"], row["value"]), valid)

    def test_boolean_and_minimum_integer_model(self):
        x, y = self.x, z3.Bool("x1")
        exact = replace(
            self.exact,
            args=[x, y],
            domain=z3.And(x == -(1 << 63), y),
            actual=x,
            permits=self.answer == x,
        )
        wide = replace(
            exact, permits=z3.Or(exact.permits, self.answer == (1 << 63) - 1)
        )
        row = queries.compare(exact, wide)[2]
        self.assertEqual(row["arguments"], [str(-(1 << 63)), "true"])
        self.assertEqual(row["value"], str((1 << 63) - 1))

    def test_empty_argument_witness_is_distinct_from_no_witness(self):
        left = replace(
            self.exact,
            args=[],
            domain=self.yes,
            permits=self.answer == 0,
            actual=z3.BitVecVal(0, 64),
        )
        right = replace(left, permits=self.answer == 1, actual=z3.BitVecVal(1, 64))
        rows = queries.compare(left, right)
        self.assertIsNone(rows[0]["arguments"])
        self.assertEqual(rows[6]["arguments"], [])
        self.assertEqual(rows[6]["status"], "sat")

    def test_misalignment_or_alias_is_refused(self):
        for other in (
            replace(self.exact, args=[]),
            replace(self.exact, args=[z3.BitVec("wrong", 64)]),
            replace(self.exact, result=self.x),
            replace(self.exact, actual=z3.BoolVal(False)),
        ):
            with self.assertRaises(ValueError):
                queries.compare(self.exact, other)
        aliased = replace(self.exact, result=self.x)
        with self.assertRaises(ValueError):
            queries.compare(aliased, aliased)

    def test_unknown_does_not_hide_reverse_query(self):
        with patch.object(
            queries.body_proof,
            "_check",
            side_effect=[
                ("unknown", None),
                ("sat", ["101"]),
                ("sat", []),
                *[("unsat", None)] * 5,
                ("sat", ["0"]),
                ("sat", []),
            ],
        ):
            rows = queries.compare(self.exact, replace(self.exact, domain=self.yes))
        self.assertEqual(rows[0]["status"], "unknown")
        self.assertEqual(rows[1]["status"], "sat")
        self.assertEqual(rows[1]["arguments"], ["101"])

    def test_related_model_must_satisfy_every_target_condition(self):
        source = dict(
            name="after_ambiguous", status="sat", arguments=["37"], value="909"
        )
        for condition, expected in (
            (self.answer == 909, "sat"),
            (self.answer == 910, "unknown"),
            (self.x == 38, "unknown"),
        ):
            target = dict(
                name="added_result", status="unknown", arguments=None, value=None
            )
            questions = [
                ([self.x == 37, condition], self.answer),
                ([self.yes], self.answer),
            ]
            queries._recover([target, source], questions, [self.x])
            self.assertEqual(target["status"], expected)
            if expected == "sat":
                self.assertEqual(target["recovered_from"], "after_ambiguous")
                self.assertEqual(
                    (target["arguments"], target["value"]), (["37"], "909")
                )
            else:
                self.assertIsNone(target["arguments"])
                self.assertIsNone(target["value"])
        target = dict(name="added_result", status="unknown", arguments=None, value=None)
        with patch.object(queries.body_proof, "_check", return_value=("unknown", None)):
            queries._recover([target, source], questions, [self.x])
        self.assertEqual(target["status"], "unknown")

    def test_pin_checks_serialized_values_and_discards_uncertain_models(self):
        question = (
            "added_result",
            [self.x == 37, self.answer == 909],
            [self.x],
            self.answer,
        )
        real = queries.body_proof._check
        for model in (["36", "909"], ["37", "908"]):

            def wrong(conditions, args):
                return ("sat", model) if args else real(conditions, args)

            with patch.object(queries.body_proof, "_check", side_effect=wrong):
                with self.assertRaisesRegex(ValueError, "did not replay"):
                    queries._query(*question)
        with patch.object(
            queries.body_proof,
            "_check",
            side_effect=[
                ("sat", ["37", "909"]),
                ("unknown", None),
            ],
        ):
            row = queries._query(*question)
        self.assertEqual(
            row, dict(name="added_result", status="unknown", arguments=None, value=None)
        )
        for bad in ("01", "-0", str(1 << 63), str(-(1 << 63) - 1), True):
            with self.assertRaises(ValueError):
                queries._pin(self.answer, bad)
