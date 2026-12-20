"""Finite exhaustive controls for contract strength and result multiplicity."""

from itertools import product
import unittest

import contract_order as order
import strength


def synthetic(pre, post, types=("i64",), result="i64", constants=None):
    m = strength.Model.__new__(strength.Model)
    m.types, m.result = types, result
    m.pre_clauses, m.post_clauses = pre, post
    m.pre = lambda env: all(p(env) for p in pre)
    m.post = lambda env: all(p(env) for p in post)
    m.constants = set(constants or (order.LO, order.HI))
    m.size = len(pre) + len(post)
    return m


def boolean(v):
    return {"kind": "bool", "value": v, "type_id": "bool", "ownership_mode": "value"}


def node():
    return {
        "kind": "function",
        "persistent": True,
        "name": "probe",
        "params": [],
        "return_type_id": "bool",
        "result_id": "r",
        "result": {
            "id": "r",
            "name": "result",
            "type_id": "bool",
            "ownership_mode": "value",
        },
        "effects": [],
        "requires_graph": [boolean(True)],
        "ensures_graph": [boolean(True)],
    }


class StrengthTests(unittest.TestCase):
    def test_model_retains_compiled_clauses_and_compares(self):
        model = strength.Model(node())
        self.assertEqual(len(model.pre_clauses), 1)
        self.assertEqual(len(model.post_clauses), 1)
        self.assertEqual(order.compare(model, model)["status"], "compatible")
        out = strength.analyze(model)
        self.assertEqual(out["status"], "feasible")
        self.assertTrue(out["ambiguous"])
        self.assertEqual(out["clauses"]["requires"][0]["status"], "redundant")

    def test_exact_gap_multiplicities_and_infeasible_inputs(self):
        for high in range(6):
            for excluded in range(6):
                pre = [lambda a, h=high: 0 <= a[0] <= h]
                post = [
                    lambda e, h=high: 0 <= e[1] <= h,
                    lambda e, v=excluded: e[1] != v,
                ]
                m = synthetic(
                    pre, post, constants={order.LO, order.HI, 0, high, excluded}
                )
                actual = strength.analyze(m)
                allowed = {y for y in range(high + 1) if y != excluded}
                self.assertEqual(
                    actual["status"], "feasible" if allowed else "infeasible"
                )
                self.assertEqual(actual["ambiguous"], len(allowed) >= 2)
                if actual["ambiguous"]:
                    witness = actual["witnesses"]["ambiguous"]
                    self.assertNotEqual(*witness["results"])
                    self.assertTrue(all(y in allowed for y in witness["results"]))

    def test_representative_cells_preserve_two_spare_positions(self):
        def patterns(points, hi, k):
            def shape(xs):
                vals = sorted(set((0, hi, *xs)))
                return (
                    tuple((a > b) - (a < b) for a in xs for b in xs),
                    tuple(min(3, b - a) for a, b in zip(vals, vals[1:])),
                    tuple(vals.index(x) for x in xs),
                )

            return {shape(xs) for xs in product(points, repeat=k)}

        for k in (1, 2):
            for high in (2, 5, 12, 19):
                self.assertEqual(
                    patterns(range(high + 1), high, k),
                    patterns(strength._representatives([0, high], k), high, k),
                )

    def test_clause_statuses_and_boolean_results(self):
        m = synthetic(
            [lambda a: a[0], lambda a: a[0]],
            [lambda e: e[1], lambda e: True],
            types=("bool",),
            result="bool",
        )
        result = strength.analyze(m)
        self.assertEqual(result["status"], "feasible")
        self.assertFalse(result["ambiguous"])
        self.assertEqual(
            [r["status"] for r in result["clauses"]["requires"]],
            ["redundant", "redundant"],
        )
        self.assertEqual(
            [r["status"] for r in result["clauses"]["ensures"]],
            ["essential", "redundant"],
        )
        self.assertEqual(
            result["clauses"]["ensures"][0]["witness"],
            {"args": [True], "result": False},
        )
        empty = synthetic(
            [lambda _: False], [lambda _: False], types=("bool",), result="bool"
        )
        self.assertEqual(strength.analyze(empty)["status"], "empty_domain")
        self.assertEqual(
            strength.analyze(empty)["clauses"]["ensures"][0]["status"], "vacuous"
        )

    def test_budget_is_charged_before_predicates(self):
        def forbidden(_):
            self.fail("enumerated before budget")

        model = synthetic(
            [forbidden],
            [],
            types=("i64",) * 4,
            constants=set(range(60)) | {order.LO, order.HI},
        )
        with self.assertRaisesRegex(ValueError, "budget"):
            strength.analyze(model)


if __name__ == "__main__":
    unittest.main()
