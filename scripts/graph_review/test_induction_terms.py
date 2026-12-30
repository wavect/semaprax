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
    def test_bitwise_unary_and_shift_contract_shapes(self):
        root = function(call("g", place("x")))
        for name, args in (
            ("i64_bit_not", [place("x")]),
            ("i64_shl", [place("x"), integer(1)]),
            ("i64_shr", [place("x"), integer(1)]),
            ("i64_ushr", [place("x"), integer(1)]),
        ):
            builtin = expr(
                "call", "i64", id="word", callee="core.num." + name, args=args
            )
            with self.subTest(name=name):
                target = summary(function(place("x")), builtin)
                induction_terms.lower({"f": root, "g": target}, "f", allow_bitwise=True)
                with self.assertRaises(ValueError):
                    induction_terms.lower({"f": root, "g": target}, "f")
                for bad_args in (
                    [],
                    args[:-1],
                    args + [integer(1)],
                    [dict(args[0], type_id="bool"), *args[1:]],
                ):
                    target = summary(function(place("x")), dict(builtin, args=bad_args))
                    with self.assertRaises(ValueError):
                        induction_terms.lower(
                            {"f": root, "g": target}, "f", allow_bitwise=True
                        )
                target = summary(
                    function(place("x")), dict(builtin, args=[place("r"), *args[1:]])
                )
                with self.assertRaises(ValueError):
                    induction_terms.lower(
                        {"f": root, "g": target}, "f", allow_bitwise=True
                    )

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

    def test_one_sided_summary_includes_every_allowed_signed_answer(self):
        for op, sign in ((">=", 1), ("<=", -1)):
            target = summary(function(place("x")), place("x"))
            target["ensures_graph"][0]["op"] = op
            # Reusing a symbolic result between calls would make this
            # subtraction identically zero despite the weak contract.
            root = function(
                binary("-", call("g", integer(0), "a"), call("g", integer(0), "b"))
            )
            terms, _ = induction_terms.lower({"f": root, "g": target}, "f")
            solver = z3.Solver()
            solver.add(terms.body[1], terms.body[0] == 7 * sign)
            self.assertEqual(solver.check(), z3.sat)
            one = function(call("g", place("x")))
            terms, _ = induction_terms.lower({"f": one, "g": target}, "f")
            result, x = terms.body[0], terms.args[0]
            solver = z3.Solver()
            solver.add(result < x if sign > 0 else result > x)
            self.assertEqual(solver.check(), z3.unsat)
            target["ensures_graph"][0]["right"] = binary("/", integer(1), integer(0))
            terms, _ = induction_terms.lower({"f": one, "g": target}, "f")
            self.assertTrue(z3.is_false(z3.simplify(terms.body[1])))
            target["ensures_graph"][0]["right"] = place("r")
            with self.assertRaises(ValueError):
                induction_terms.lower({"f": one, "g": target}, "f")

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

    def test_bitwise_contracts_and_collisions(self):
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
            induction_terms.lower({"f": node}, "f")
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

    def test_bitwise_summary_and_nested_contract_refusals(self):
        def word(a, b, name="and"):
            return expr(
                "call", "i64", id="word", callee=f"core.num.i64_bit_{name}", args=[a, b]
            )

        root = function(call("g", place("x")))
        for name in ("and", "or", "xor"):
            target = summary(function(place("x")), word(place("x"), integer(7), name))
            with self.subTest(name=name):
                terms, edges = induction_terms.lower(
                    {"f": root, "g": target}, "f", allow_bitwise=True
                )
                self.assertEqual(len(edges), 1)
                self.assertEqual(
                    at(terms.body[0], terms.args[0], 3).as_signed_long(),
                    {"and": 3, "or": 7, "xor": 4}[name],
                )
        for bad in (
            word(place("r"), integer(7)),
            word(word(place("r"), integer(1)), integer(7)),
            word(call("g", place("x")), integer(7)),
            word(word(place("x"), integer(1), "other"), integer(7)),
            dict(word(place("x"), integer(7)), id=""),
            dict(word(place("x"), integer(7)), args=[place("x")]),
            dict(word(place("x"), integer(7)), type_id="bool"),
            dict(word(place("x"), integer(7)), ownership_mode="borrow"),
            word(dict(place("x"), type_id="bool"), integer(7)),
            word(place("x"), dict(integer(7), ownership_mode="borrow")),
        ):
            target = summary(function(place("x")), bad)
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                induction_terms.lower({"f": root, "g": target}, "f", allow_bitwise=True)
