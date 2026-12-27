"""Contract-level controls for lazy operand reachability."""

import unittest

import contract_order as order
import guard_reach
import strength
from test_api_diff import node
from test_strength import boolean, node as bool_node


def place(root, kind="i64"):
    return dict(
        kind="place",
        type_id=kind,
        ownership_mode="value",
        place=dict(root=root, projections=[]),
    )


def integer(value):
    return dict(kind="int", type_id="i64", ownership_mode="value", value=str(value))


def binary(op, left, right):
    return dict(
        kind="binary",
        op=op,
        left=left,
        right=right,
        type_id="bool",
        ownership_mode="value",
    )


def scalar(*post, pre=()):
    return dict(node("demo.f", requires=pre, ensures=post), result_id="r")


class GuardReach(unittest.TestCase):
    def test_nested_lazy_paths_and_prior_clause_failure(self):
        inner = binary("||", boolean(False), boolean(True))
        outer = binary("&&", boolean(False), inner)
        report = guard_reach.analyze(scalar(outer, inner))
        self.assertEqual(
            report["guards"],
            [
                dict(ensures=0, path=["right"], op="&&", status="guard_dead"),
                dict(
                    ensures=0,
                    path=["right", "right"],
                    op="||",
                    status="blocked_by_parent",
                ),
                dict(
                    ensures=1,
                    path=["right"],
                    op="||",
                    status="blocked_by_earlier_ensures",
                ),
            ],
        )
        empty = guard_reach.analyze(scalar(outer, inner, pre=[boolean(False)]))
        self.assertEqual(empty["domain"], "empty")
        self.assertEqual([g["status"] for g in empty["guards"]], ["empty_domain"] * 3)

    def test_result_must_pass_prior_clause_but_can_fail_current_clause(self):
        result = place("r", "bool")
        post = [
            result,
            binary("||", result, boolean(False)),
            binary("&&", result, boolean(False)),
        ]
        model = dict(bool_node(), ensures_graph=post)
        report = guard_reach.analyze(model)
        dead, live = report["guards"]
        self.assertEqual(dead["status"], "guard_dead")
        self.assertNotIn("witness", dead)
        self.assertEqual(live["status"], "live")
        self.assertEqual(live["witness"], dict(args=[], result=True))
        self.assertEqual(report, guard_reach.analyze(model))

    def test_boolean_equality_negation_and_independent_environments(self):
        arg = place("p", "bool")
        nested = binary("&&", arg, binary("||", arg, boolean(True)))
        negated = dict(
            kind="unary", op="!", value=nested, type_id="bool", ownership_mode="value"
        )
        model = scalar(binary("==", negated, binary("||", arg, boolean(True))))
        model["params"][0]["type_id"] = "bool"
        outer, inner, other = guard_reach.analyze(model)["guards"]
        self.assertEqual(outer["path"], ["left", "value", "right"])
        self.assertEqual(outer["witness"]["args"], [True])
        self.assertEqual(inner["status"], "guard_dead")
        self.assertEqual(other["path"], ["right", "right"])
        self.assertEqual(other["witness"]["args"], [False])

    def test_extremes_and_input_relative_result_gap(self):
        p, r = place("p"), place("r")
        model = scalar(
            binary("==", r, integer(order.HI)),
            binary("&&", binary("<", p, r), boolean(True)),
            pre=[binary("==", p, integer(order.LO))],
        )
        report = guard_reach.analyze(model)
        self.assertEqual(
            report["guards"][0]["witness"], dict(args=[order.LO], result=order.HI)
        )
        self.assertEqual(
            report["work_upper"], strength.analyze(strength.Model(model))["work_upper"]
        )
        gap = scalar(
            binary("<", p, r),
            binary("&&", binary("<", r, integer(2)), boolean(True)),
            pre=[binary(">=", p, integer(0))],
        )
        self.assertEqual(
            guard_reach.analyze(gap)["guards"][0]["witness"], dict(args=[0], result=1)
        )

    def test_hidden_invalid_subtrees_are_refused_even_on_empty_domain(self):
        for invalid in [place("missing"), dict(boolean(True), kind="call"), integer(1)]:
            with self.assertRaises(ValueError):
                guard_reach.analyze(
                    scalar(binary("||", boolean(True), invalid), pre=[boolean(False)])
                )
        with self.assertRaises(ValueError):
            guard_reach.analyze(scalar(pre=[binary("==", place("r"), integer(1))]))

    def test_valuation_budget_refuses_before_reporting_any_guards(self):
        model = scalar(binary("&&", boolean(False), boolean(True)))
        model["params"] = [
            dict(model["params"][0], id=name, name=name) for name in "abcd"
        ]
        with self.assertRaisesRegex(ValueError, "valuation budget"):
            guard_reach.analyze(model)


if __name__ == "__main__":
    unittest.main()
