import importlib.util
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
if importlib.util.find_spec("z3") is None:
    raise unittest.SkipTest("optional z3-solver required")

import z3
import induction_terms
from test_body_terms import binary, boolean, expr, function, integer, place


def call(key, arg, site="site"):
    return expr("call", "i64", id=site, callee=key, args=[arg])


def summary(node, rhs):
    node["ensures_graph"] = [binary("==", place("r"), rhs, "bool")]
    return node


def at(term, arg, n):
    return z3.simplify(z3.substitute(term, (arg, z3.BitVecVal(n, 64))))


class InductionTermsTests(unittest.TestCase):
    def test_branch_guard_descent_and_result(self):
        recursive = call("f", binary("-", place("x"), integer(1)))
        body = expr(
            "if",
            "i64",
            condition=binary(">", place("x"), integer(0), "bool"),
            **{"then": recursive, "else": integer(0)},
        )
        node = summary(function(body), place("x"))
        terms, edges = induction_terms.lower({"f": node}, "f")
        self.assertEqual(len(edges), 1)
        self.assertTrue(z3.is_false(at(edges[0]["guard"], terms.args[0], 0)))
        self.assertTrue(z3.is_true(at(edges[0]["guard"], terms.args[0], 3)))
        self.assertTrue(z3.is_true(at(edges[0]["descent"], terms.args[0], 3)))
        self.assertTrue(z3.is_false(at(edges[0]["descent"], terms.args[0], 0)))
        self.assertEqual(at(terms.body[0], terms.args[0], 3).as_signed_long(), 2)
        self.assertTrue(z3.is_true(at(terms.post[0][0], terms.args[0], 0)))

    def test_argument_admission_and_lazy_guard(self):
        target = summary(function(place("x")), place("x"))
        target["requires_graph"] = [binary(">", place("x"), integer(0), "bool")]
        lazy = expr(
            "if",
            "i64",
            condition=boolean(False),
            **{"then": call("g", integer(0)), "else": integer(4)},
        )
        terms, edges = induction_terms.lower({"f": function(lazy), "g": target}, "f")
        self.assertTrue(z3.is_true(z3.simplify(terms.body[1])))
        self.assertTrue(z3.is_false(z3.simplify(edges[0]["guard"])))
        terms, _ = induction_terms.lower(
            {"f": function(call("g", integer(0))), "g": target}, "f"
        )
        self.assertTrue(z3.is_false(z3.simplify(terms.body[1])))

    def test_rank_reset_and_contract_refusal(self):
        target = summary(function(place("x")), place("x"))
        root = function(call("g", integer(10)))
        terms, edges = induction_terms.lower({"f": root, "g": target}, "f")
        self.assertTrue(z3.is_false(at(edges[0]["descent"], terms.args[0], 5)))
        self.assertTrue(z3.is_true(at(edges[0]["descent"], terms.args[0], 11)))
        target["ensures_graph"] = [binary("==", place("r"), place("r"), "bool")]
        with self.assertRaises(ValueError):
            induction_terms.lower({"f": root, "g": target}, "f")

    def test_bitwise_opt_in_preserves_nested_recursive_guard(self):
        recursive = call("f", binary("-", place("x"), integer(1)), "recursive")
        bitwise = expr(
            "call",
            "i64",
            id="word",
            callee="core.num.i64_bit_and",
            args=[recursive, integer(7)],
        )
        body = expr(
            "if",
            "i64",
            condition=binary(">", place("x"), integer(0), "bool"),
            **{"then": bitwise, "else": integer(0)},
        )
        node = summary(function(body), place("x"))
        with self.assertRaises(ValueError):
            induction_terms.lower({"f": node}, "f")
        terms, edges = induction_terms.lower({"f": node}, "f", allow_bitwise=True)
        self.assertEqual(len(edges), 1)
        self.assertEqual(edges[0]["site"], "recursive")
        self.assertTrue(z3.is_false(at(edges[0]["guard"], terms.args[0], 0)))
        self.assertTrue(z3.is_true(at(edges[0]["guard"], terms.args[0], 3)))
        self.assertEqual(at(terms.body[0], terms.args[0], 3).as_signed_long(), 2)
        self.assertTrue(z3.is_true(at(edges[0]["descent"], terms.args[0], 3)))

    def test_bitwise_rejects_contract_calls_and_collisions(self):
        bitwise = expr(
            "call",
            "i64",
            id="word",
            callee="core.num.i64_bit_xor",
            args=[place("x"), integer(-1)],
        )
        node = function(bitwise)
        node["requires_graph"] = [binary("==", bitwise, integer(0), "bool")]
        with self.assertRaises(ValueError):
            induction_terms.lower({"f": node}, "f", allow_bitwise=True)
        node["requires_graph"] = []
        with self.assertRaises(ValueError):
            induction_terms.lower(
                {"f": node, "core.num.i64_bit_xor": node}, "f", allow_bitwise=True
            )
        for bad in (
            dict(bitwise, args=[integer(1)]),
            dict(bitwise, id=""),
            dict(bitwise, callee="core.num.i64_bit_other"),
        ):
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                induction_terms.lower({"f": function(bad)}, "f", allow_bitwise=True)
