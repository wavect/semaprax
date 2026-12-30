"""Refinement witness replay checks with no solver or compiler dependency."""

import copy
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
from refinement_replay import check, check_calls, side  # noqa: E402
from test_call_eval import binary, boolean, call, expr, function, integer  # noqa: E402


def query(name, value=None, args=()):
    return dict(name=name, status="sat", arguments=list(args), value=value)


def result():
    return expr("place", "i64", place=dict(root="result", projections=[]))


def node(body, post, pre=None):
    return dict(function(body, pre, post), id="step")


class Replay(unittest.TestCase):
    def setUp(self):
        equals = binary("==", result(), integer(1), "bool", id="eq")
        self.exact = node(integer(1), [equals])
        self.weak = node(integer(1), [boolean(True)])

    def test_permissions_are_independent_of_returns(self):
        snapshots = copy.deepcopy([self.exact, self.weak])
        added = check(query("added_result", "909"), self.exact, self.weak)
        self.assertEqual(
            added["before"],
            dict(
                admitted=True,
                actual="1",
                check=dict(status="rejected", phase="ensures", index=0, clause="eq"),
            ),
        )
        self.assertEqual(
            added["after"],
            dict(
                admitted=True,
                actual="1",
                check=dict(status="accepted", phase="ensures"),
            ),
        )
        self.assertEqual(
            check(query("removed_result", "909"), self.weak, self.exact),
            dict(before=added["after"], after=added["before"]),
        )
        self.assertEqual(
            check(query("after_ambiguous", "909"), self.exact, self.weak), added
        )
        self.assertEqual([self.exact, self.weak], snapshots)
        for q in (
            query("added_result", "1"),
            query("removed_result", "909"),
            query("before_ambiguous", "909"),
            query("after_ambiguous", "1"),
            query("changed_return"),
        ):
            with self.subTest(q=q), self.assertRaisesRegex(ValueError, "disagreement"):
                check(q, self.exact, self.weak)

    def test_own_and_shared_domains(self):
        accepted = node(boolean(True), [boolean(True)])
        accepted["params"] = [dict(id="flag", type_id="bool", ownership_mode="value")]
        pre = expr(
            "place", "bool", place=dict(root="flag", projections=[]), id="flag-on"
        )
        excluded = dict(accepted, requires_graph=[pre])
        args = ["false"]
        lost = check(query("lost_input", args=args), accepted, excluded)
        self.assertEqual(
            lost["after"],
            dict(
                admitted=False,
                actual=None,
                check=dict(
                    status="rejected", phase="requires", index=0, clause="flag-on"
                ),
            ),
        )
        self.assertEqual(lost["before"]["actual"], "true")
        gain = check(query("gained_input", args=args), excluded, accepted)
        self.assertEqual(gain["before"], lost["after"])
        shared = check(query("shared_input", args=["true"]), accepted, excluded)
        self.assertEqual(shared["before"], shared["after"])
        with self.assertRaisesRegex(ValueError, "disagreement"):
            check(query("shared_input", args=args), accepted, excluded)
        own = check(query("before_ambiguous", "false", args), accepted, excluded)
        self.assertTrue(own["before"]["admitted"])
        self.assertEqual(own["after"], lost["after"])
        with self.assertRaisesRegex(ValueError, "disagreement"):
            check(query("removed_result", "false", args), accepted, excluded)
        changed = check(
            query("changed_return", args=["true"]),
            accepted,
            dict(excluded, body=boolean(False)),
        )
        self.assertEqual(changed["after"]["actual"], "false")
        self.assertEqual(
            changed["after"]["check"], dict(status="accepted", phase="requires")
        )

    def test_ordered_rejection_and_substituted_fault(self):
        division = binary("/", integer(1), result())
        predicate = binary("==", division, integer(1), "bool", id="division")
        nonzero = binary("!=", result(), integer(0), "bool", id="nonzero")
        q = query("added_result", "0")
        trap = check(q, node(integer(1), [boolean(True), predicate]), self.weak)
        self.assertEqual(
            trap["before"]["check"],
            dict(status="fault", phase="ensures", index=1, clause="division", code=4),
        )
        ordered = check(q, node(integer(1), [nonzero, predicate]), self.weak)
        self.assertEqual(ordered["before"]["check"]["status"], "rejected")
        self.assertEqual(ordered["before"]["check"]["clause"], "nonzero")
        lazy = binary("&&", nonzero, predicate, "bool", id="lazy")
        self.assertEqual(
            check(q, node(integer(1), [lazy]), self.weak)["before"]["check"]["status"],
            "rejected",
        )

    def test_invalid_queries_and_actual_failures_refused(self):
        good = query("added_result", "2")
        for bad in (
            dict(good, status="unknown"),
            query("other"),
            query("added_result"),
            query("lost_input", "1"),
            dict(good, arguments=["1"]),
            *(dict(good, value=v) for v in ("02", "true", "-0", str(1 << 63), 2)),
        ):
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                check(bad, self.exact, self.weak)
        trap = binary("/", integer(1), integer(0))
        guard = binary("==", trap, integer(1), "bool", id="bad")
        for bad in (
            dict(self.exact, id="renamed"),
            dict(self.exact, body=trap),
            dict(self.exact, body=integer(2)),
            dict(self.exact, requires_graph=[guard]),
        ):
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                check(good, bad, self.weak)


class CallReplay(unittest.TestCase):
    def test_nested_failure_and_lazy(self):
        helper = function(integer(0), [boolean(False, "inner")])
        predicate = binary("==", call("helper"), integer(0), "bool", id="outer")
        root = node(integer(1), [boolean(True)], [predicate])
        nodes = {"step": root, "helper": helper}
        with self.assertRaisesRegex(ValueError, "nested failure"):
            side(nodes, "step", [], None)
        # A hypothetical return can reach a call that the proved body skips.
        original = binary("==", result(), integer(1), "bool")
        post = binary("||", original, predicate, "bool", id="outer")
        revised = dict(nodes, step=node(integer(1), [post]))
        failure = side(revised, "step", [], "0")["check"]
        self.assertEqual(failure["clause"], "outer")
        self.assertEqual(failure["failure"]["clause"], "inner")
        self.assertEqual(failure["failure"]["stack"], ["step", "helper"])
        self.assertEqual(failure["failure"]["sites"], ["call.helper"])
        faulting = dict(revised, helper=function(binary("/", integer(1), integer(0))))
        fault = side(faulting, "step", [], "0")["check"]
        self.assertEqual(fault["status"], "fault")
        self.assertEqual(fault["failure"]["phase"], "body")
        self.assertIsNone(fault["failure"]["clause"])
        lazy = binary("||", boolean(True), predicate, "bool", id="lazy")
        root = dict(root, requires_graph=[lazy])
        self.assertTrue(side(dict(nodes, step=root), "step", [], None)["admitted"])

    def test_full_graph_changed_return_and_invalid_arity(self):
        root = node(call("helper"), [boolean(True)])
        old = {"step": root, "helper": function(integer(1))}
        new = {"step": root, "helper": function(integer(2))}
        self.assertEqual(
            check_calls(query("changed_return"), old, new, "step")["after"]["actual"],
            "2",
        )
        with self.assertRaises(ValueError):
            check_calls(query("shared_input"), old, new, "missing")
        with self.assertRaises(ValueError):
            check_calls(query("shared_input", args=["1"]), old, new, "step")
        with self.assertRaises(ValueError):
            check_calls(query("changed_return"), old, old, "step")


class BitwiseReplay(unittest.TestCase):
    @staticmethod
    def builtin(name, a, b):
        return dict(call("core.num.i64_bit_" + name), args=[a, b])

    def test_signed_results_and_default_refusal(self):
        for name, a, b, expected in (
            ("and", -1, 4294967295, "4294967295"),
            ("or", -9223372036854775808, 1, "-9223372036854775807"),
            ("xor", -1, 9223372036854775807, "-9223372036854775808"),
        ):
            with self.subTest(name=name):
                item = node(self.builtin(name, integer(a), integer(b)), [])
                with self.assertRaises(ValueError):
                    side({"step": item}, "step", [], None)
                self.assertEqual(
                    side({"step": item}, "step", [], None, allow_bitwise=True)[
                        "actual"
                    ],
                    expected,
                )

    def test_substituted_result_and_changed_return(self):
        mask = self.builtin("and", result(), integer(1))
        post = binary("==", mask, integer(1), "bool", id="odd")
        strict = node(integer(1), [post])
        weak = node(integer(1), [boolean(True)])
        out = check(query("added_result", "2"), strict, weak, allow_bitwise=True)
        self.assertEqual(out["before"]["check"]["status"], "rejected")
        self.assertEqual(out["after"]["check"]["status"], "accepted")
        changed = node(self.builtin("xor", integer(-1), integer(1)), [])
        self.assertEqual(
            check(query("changed_return"), weak, changed, allow_bitwise=True)["after"][
                "actual"
            ],
            "-2",
        )

    def test_invalid_shapes_collisions_and_operand_faults(self):
        good = self.builtin("and", integer(1), integer(2))
        bad_calls = (
            dict(good, args=[integer(1)]),
            dict(good, args=[boolean(True), integer(2)]),
            dict(good, ownership_mode="borrow"),
            dict(good, id=""),
            dict(good, callee="core.num.i64_bit_unknown"),
        )
        for bad in bad_calls:
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                side({"step": node(bad, [])}, "step", [], None, allow_bitwise=True)
        graph = {"step": node(good, []), good["callee"]: function(integer(0))}
        with self.assertRaisesRegex(ValueError, "ambiguous"):
            side(graph, "step", [], None, allow_bitwise=True)
        fault = self.builtin("or", binary("/", integer(1), integer(0)), integer(1))
        with self.assertRaises(ValueError):
            side({"step": node(fault, [])}, "step", [], None, allow_bitwise=True)
