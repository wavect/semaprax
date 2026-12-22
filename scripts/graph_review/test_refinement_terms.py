import importlib.util
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
if importlib.util.find_spec("z3") is None:
    raise unittest.SkipTest("optional z3-solver required")

import z3  # noqa: E402
from body_terms import HI, LO  # noqa: E402
from refinement_terms import lower, lower_calls  # noqa: E402
from test_body_terms import binary, boolean, expr, function, integer, place  # noqa: E402


def at(terms, x, answer):
    bindings = (
        (terms.args[0], z3.BitVecVal(x, 64)),
        (terms.result, z3.BitVecVal(answer, 64)),
    )
    return z3.simplify(z3.substitute(terms.permits, *bindings))


class RefinementTerms(unittest.TestCase):
    def test_interior_extra_answer_does_not_change_body(self):
        successor = binary("+", place("x"), integer(1))
        node = function(successor)
        exact = binary("==", place("r"), successor, "bool")
        node["ensures_graph"] = [exact]
        old = lower(node)
        extra = binary(
            "&&",
            binary("==", place("x"), integer(37), "bool"),
            binary("==", place("r"), integer(909), "bool"),
            "bool",
        )
        node["ensures_graph"] = [binary("||", exact, extra, "bool")]
        new = lower(node)
        self.assertTrue(old.args[0].eq(new.args[0]))
        self.assertTrue(old.result.eq(new.result))
        self.assertTrue(old.actual.eq(new.actual))
        self.assertTrue(z3.is_true(at(old, 37, 38)))
        self.assertTrue(z3.is_false(at(old, 37, 909)))
        self.assertTrue(z3.is_true(at(new, 37, 909)))
        self.assertTrue(z3.is_false(at(new, 36, 909)))
        self.assertTrue(z3.is_false(at(old, HI, LO)))

    def test_body_equal_to_argument_keeps_result_distinct(self):
        node = function(place("x"))
        node["ensures_graph"] = [binary("==", place("r"), place("x"), "bool")]
        terms = lower(node)
        self.assertTrue(terms.actual.eq(terms.args[0]))
        self.assertFalse(terms.actual.eq(terms.result))
        self.assertTrue(z3.is_false(at(terms, -5, 0)))
        self.assertTrue(z3.is_true(at(terms, LO, LO)))

    def test_guard_laziness_and_signed_remainder(self):
        node = function(binary("%", place("x"), integer(3)))
        zero = binary("==", place("x"), integer(0), "bool")
        reciprocal = binary("/", integer(1), place("x"))
        positive = binary(">", reciprocal, integer(0), "bool")
        node["requires_graph"] = [binary("||", zero, positive, "bool")]
        node["ensures_graph"] = [binary("==", place("r"), node["body"], "bool")]
        terms = lower(node)
        for n, expected in ((0, True), (1, True), (-1, False), (2, False)):
            bound = z3.substitute(terms.domain, (terms.args[0], z3.BitVecVal(n, 64)))
            self.assertEqual(z3.is_true(z3.simplify(bound)), expected)
        self.assertTrue(z3.is_true(at(terms, -7, -1)))
        self.assertTrue(z3.is_false(at(terms, -7, 2)))

    def test_body_safety_and_postcondition_safety_are_separate(self):
        node = function(binary("+", integer(HI), integer(1)))
        zero = binary("==", place("r"), integer(0), "bool")
        reciprocal = binary("/", integer(1), place("r"))
        node["ensures_graph"] = [binary("==", reciprocal, reciprocal, "bool")]
        terms = lower(node)
        self.assertTrue(z3.is_false(z3.simplify(terms.safe)))
        self.assertTrue(z3.is_false(at(terms, 1, 0)))
        self.assertTrue(z3.is_true(at(terms, 1, 1)))
        lazy = binary("||", zero, node["ensures_graph"][0], "bool")
        node["ensures_graph"] = [lazy]
        self.assertTrue(z3.is_true(at(lower(node), 1, 0)))

    def test_empty_argument_list_and_boolean_answer(self):
        node = function(boolean(False))
        node["params"] = []
        node["result"]["type_id"] = node["return_type_id"] = "bool"
        node["ensures_graph"] = [place("r", "bool")]
        terms = lower(node)
        self.assertEqual(terms.args, [])
        self.assertTrue(z3.is_true(terms.domain))
        self.assertTrue(z3.is_false(terms.actual))
        self.assertTrue(z3.simplify(terms.permits).eq(z3.Bool("answer")))

    def test_bad_slots_and_unsupported_clauses(self):
        node = function(place("x"))
        for invalid in (
            dict(node, requires_graph=[place("r", "bool")]),
            dict(node, result_id="other"),
            dict(node, params=node["params"] * 2),
            dict(node, params=[None]),
            dict(node, body=place("r")),
            dict(node, effects=["io"]),
            dict(node, body=expr("call", "i64", callee="h", args=[])),
            dict(node, ensures_graph=[boolean(True)] * 9),
            dict(node, requires_graph=[boolean(True)] * 9),
            dict(node, ensures_graph=[place("x")]),
        ):
            with self.subTest(invalid=invalid), self.assertRaises(ValueError):
                lower(invalid)

    def test_calls_bind_helper_result_to_actual_and_root_result_is_free(self):
        helper = function(binary("+", place("x"), integer(1)))
        helper["ensures_graph"] = [binary("==", place("r"), helper["body"], "bool")]
        invocation = expr("call", "i64", callee="h", args=[place("x")])
        root = function(invocation)
        root["ensures_graph"] = [binary("==", place("r"), invocation, "bool")]
        terms = lower_calls({"root": root, "h": helper}, "root")
        self.assertTrue(z3.is_true(at(terms, 2, 3)))
        self.assertTrue(z3.is_false(at(terms, 2, 4)))
        self.assertFalse(terms.actual.eq(terms.result))
        self.assertTrue(
            z3.is_false(
                z3.simplify(
                    z3.substitute(terms.safe, (terms.args[0], z3.BitVecVal(HI, 64)))
                )
            )
        )

    def test_call_safety_is_lazy_and_includes_argument_faults(self):
        helper = function(place("x"))
        fault = binary("/", integer(1), integer(0))
        invocation = expr("call", "i64", callee="h", args=[fault])
        comparison = binary("==", invocation, integer(0), "bool")
        root = function(place("x"))
        root["requires_graph"] = [binary("||", boolean(True), comparison, "bool")]
        terms = lower_calls({"root": root, "h": helper}, "root")
        self.assertTrue(z3.is_true(z3.simplify(terms.domain)))
        root["requires_graph"] = [comparison]
        self.assertTrue(
            z3.is_false(
                z3.simplify(lower_calls({"root": root, "h": helper}, "root").domain)
            )
        )

    def test_calls_reject_root_recursion(self):
        root = function(expr("call", "i64", callee="root", args=[place("x")]))
        with self.assertRaises(ValueError):
            lower_calls({"root": root}, "root")
