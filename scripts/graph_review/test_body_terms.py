import importlib.util
import copy
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

if importlib.util.find_spec("z3") is None:
    raise unittest.SkipTest("optional z3-solver required")

import z3  # noqa: E402
import body_terms  # noqa: E402


def expr(kind, typ, **fields):
    return dict(kind=kind, type_id=typ, ownership_mode="value", **fields)


def integer(n):
    return expr("int", "i64", value=str(n))


def boolean(v):
    return expr("bool", "bool", value=v)


def place(name, typ="i64"):
    return expr("place", typ, place={"root": name, "projections": []})


def binary(op, a, b, typ="i64"):
    return expr("binary", typ, op=op, left=a, right=b)


def function(body):
    return dict(
        kind="function",
        effects=[],
        params=[dict(id="x", type_id="i64", ownership_mode="value")],
        result_id="r",
        result=dict(id="r", type_id="i64", ownership_mode="value"),
        return_type_id="i64",
        requires_graph=[],
        ensures_graph=[],
        body=body,
    )


def eval_term(term, args, value):
    return z3.simplify(z3.substitute(term, (args[0], z3.BitVecVal(value, 64))))


class BodyTermsTests(unittest.TestCase):
    def test_checked_arithmetic(self):
        for op, x, y, safe, result in [
            ("+", body_terms.HI, 1, False, None),
            ("-", body_terms.LO, 1, False, None),
            ("*", body_terms.HI, 2, False, None),
            ("/", body_terms.LO, -1, False, None),
            ("%", body_terms.LO, -1, False, None),
            ("/", -7, 3, True, -2),
            ("%", -7, 3, True, -1),
            ("/", 1, 0, False, None),
        ]:
            with self.subTest(op=op, x=x, y=y):
                lowered = body_terms.lower(function(binary(op, place("x"), integer(y))))
                self.assertEqual(
                    z3.is_true(eval_term(lowered.body[1], lowered.args, x)), safe
                )
                if safe:
                    self.assertEqual(
                        eval_term(lowered.body[0], lowered.args, x).as_signed_long(),
                        result,
                    )

    def test_constant_add_sub_matches_widened_oracle(self):
        for op in ("+", "-"):
            for constant in (body_terms.LO, -3, -1, 0, 1, 3, body_terms.HI):
                with self.subTest(op=op, constant=constant):
                    terms = body_terms.lower(
                        function(binary(op, place("x"), integer(constant)))
                    )
                    x = terms.args[0]
                    rhs = z3.BitVecVal(constant, 64)
                    value = x + rhs if op == "+" else x - rhs
                    wide_x, wide_rhs = z3.SignExt(64, x), z3.SignExt(64, rhs)
                    wide = wide_x + wide_rhs if op == "+" else wide_x - wide_rhs
                    safe = wide == z3.SignExt(64, value)
                    solver = z3.Solver()
                    solver.set(timeout=1000, rlimit=100000)
                    solver.add(z3.Or(terms.body[0] != value, terms.body[1] != safe))
                    self.assertEqual(solver.check(), z3.unsat, solver.reason_unknown())

    def test_constant_add_sub_preserves_operand_safety(self):
        unsafe = binary("+", place("x"), integer(1))
        rhs = expr(
            "block",
            "i64",
            statements=[
                dict(
                    kind="let",
                    binding=dict(id="unused", type_id="i64", ownership_mode="value"),
                    value=unsafe,
                )
            ],
            tail=integer(0),
        )
        for op in ("+", "-"):
            for left, right in ((unsafe, integer(0)), (place("x"), rhs)):
                with self.subTest(op=op, left=left, right=right):
                    terms = body_terms.lower(function(binary(op, left, right)))
                    self.assertTrue(
                        z3.is_false(eval_term(terms.body[1], terms.args, body_terms.HI))
                    )
                    self.assertTrue(z3.is_true(eval_term(terms.body[1], terms.args, 0)))

    def test_zero_dividend_keeps_denominator_safety(self):
        for op in ("/", "%"):
            terms = body_terms.lower(function(binary(op, integer(0), place("x"))))
            self.assertTrue(z3.is_false(eval_term(terms.body[1], terms.args, 0)))
            self.assertTrue(z3.is_true(eval_term(terms.body[1], terms.args, -1)))
            self.assertTrue(z3.is_true(z3.simplify(terms.body[0] == 0)))
            bad = binary("+", integer(body_terms.HI), integer(1))
            unsafe = body_terms.lower(function(binary(op, integer(0), bad)))
            self.assertTrue(z3.is_false(z3.simplify(unsafe.body[1])))

    def test_unit_dividends_and_signed_remainders(self):
        for dividend, n in (
            (integer(-1), -1),
            (integer(1), 1),
            (expr("unary", "i64", op="-", value=integer(1)), -1),
        ):
            for op in ("/", "%"):
                terms = body_terms.lower(function(binary(op, dividend, place("x"))))
                self.assertTrue(z3.is_app_of(terms.body[0], z3.Z3_OP_ITE))
                for x in (body_terms.LO, -99, -2, -1, 0, 1, 2, 99, body_terms.HI):
                    with self.subTest(op=op, n=n, x=x):
                        ok = eval_term(terms.body[1], terms.args, x)
                        self.assertEqual(z3.is_true(ok), x != 0)
                        if x:
                            q = abs(n) // abs(x) * (-1 if (n < 0) != (x < 0) else 1)
                            expected = q if op == "/" else n - q * x
                            actual = eval_term(terms.body[0], terms.args, x)
                            self.assertEqual(actual.as_signed_long(), expected)

    def test_unit_dividend_retains_both_operand_guards(self):
        guarded = expr(
            "block",
            "i64",
            statements=[
                dict(
                    kind="let",
                    binding=dict(id="unused", type_id="i64", ownership_mode="value"),
                    value=binary("+", place("x"), integer(1)),
                )
            ],
            tail=integer(1),
        )
        for op in ("/", "%"):
            for left, right in ((guarded, place("x")), (integer(-1), guarded)):
                terms = body_terms.lower(function(binary(op, left, right)))
                self.assertTrue(
                    z3.is_false(eval_term(terms.body[1], terms.args, body_terms.HI))
                )
                self.assertTrue(z3.is_true(eval_term(terms.body[1], terms.args, 2)))

    def test_identical_operand_division_and_remainder(self):
        for op, expected in (("/", 1), ("%", 0)):
            same = body_terms.lower(function(binary(op, place("x"), place("x"))))
            self.assertTrue(z3.is_bv_value(same.body[0]))
            self.assertEqual(same.body[0].as_signed_long(), expected)
            for x in (body_terms.LO, -1, 0, 1, body_terms.HI):
                safe = eval_term(same.body[1], same.args, x)
                self.assertEqual(z3.is_true(safe), x != 0)

            # Different terms can match the folded result only on some inputs.
            right = binary("-", place("x"), integer(1))
            different = body_terms.lower(function(binary(op, place("x"), right)))
            self.assertTrue(
                z3.is_false(eval_term(different.body[1], different.args, 1))
            )
            for x, result in ((2, 2 if op == "/" else 0), (3, 1)):
                value = eval_term(different.body[0], different.args, x)
                self.assertEqual(value.as_signed_long(), result)

    def test_same_value_keeps_both_evaluation_conditions(self):
        # The unused initializer can fail even though this block returns x.
        guarded = expr(
            "block",
            "i64",
            statements=[
                dict(
                    kind="let",
                    mutable=False,
                    binding=dict(id="unused", type_id="i64", ownership_mode="value"),
                    value=binary("+", place("x"), integer(1)),
                )
            ],
            tail=place("x"),
        )
        for op in ("/", "%"):
            for a, b in ((guarded, place("x")), (place("x"), guarded)):
                terms = body_terms.lower(function(binary(op, a, b)))
                self.assertTrue(z3.is_bv_value(terms.body[0]))
                for x in (body_terms.HI, 0, -1):
                    safe = eval_term(terms.body[1], terms.args, x)
                    self.assertEqual(z3.is_true(safe), x == -1)

    def test_lazy_and_result_binding(self):
        bad = binary("==", binary("/", integer(1), integer(0)), integer(0), "bool")
        cond = binary("&&", boolean(False), bad, "bool")
        body = expr(
            "if", "i64", condition=cond, **{"then": integer(9), "else": place("x")}
        )
        node = function(body)
        node["ensures_graph"] = [binary("==", place("r"), place("x"), "bool")]
        lowered = body_terms.lower(node)
        self.assertTrue(z3.is_true(z3.simplify(lowered.body[1])))
        self.assertTrue(z3.is_true(z3.simplify(lowered.post[0][0])))

    def test_signed_negation_and_short_circuit_or(self):
        neg = expr("unary", "i64", op="-", value=place("x"))
        lowered = body_terms.lower(function(neg))
        self.assertTrue(
            z3.is_false(eval_term(lowered.body[1], lowered.args, body_terms.LO))
        )
        self.assertTrue(
            z3.is_true(eval_term(lowered.body[1], lowered.args, body_terms.LO + 1))
        )
        fault = binary("==", binary("%", integer(7), integer(0)), integer(1), "bool")
        for first in (True, False):
            node = function(integer(0))
            node["requires_graph"] = [binary("||", boolean(first), fault, "bool")]
            required = body_terms.lower(node).pre[0]
            self.assertEqual(z3.is_true(z3.simplify(required[1])), first)

    def test_depth_and_parameter_limits(self):
        body = integer(0)
        for _ in range(81):
            body = expr("unary", "i64", op="-", value=body)
        with self.assertRaises(ValueError):
            body_terms.lower(function(body))
        node = function(integer(1))
        node["params"] = [
            dict(id=str(i), type_id="bool", ownership_mode="value") for i in range(5)
        ]
        with self.assertRaises(ValueError):
            body_terms.lower(node)

    def test_let_and_refusals(self):
        local = dict(id="y", type_id="i64", ownership_mode="value")
        body = expr(
            "block",
            "i64",
            statements=[
                dict(
                    kind="let", binding=local, value=binary("+", place("x"), integer(1))
                )
            ],
            tail=place("y"),
        )
        node = function(body)
        lowered = body_terms.lower(node)
        self.assertTrue(
            z3.is_false(eval_term(lowered.body[1], lowered.args, body_terms.HI))
        )
        for change in ("effects", "projection", "literal", "duplicate"):
            bad = copy.deepcopy(node)
            if change == "effects":
                bad["effects"] = ["io"]
            elif change == "projection":
                bad["body"]["tail"]["place"]["projections"] = ["field"]
            elif change == "literal":
                bad["body"]["statements"][0]["value"]["right"]["value"] = "01"
            else:
                bad["result"]["id"] = bad["result_id"] = "x"
            with self.subTest(change=change), self.assertRaises(ValueError):
                body_terms.lower(bad)


if __name__ == "__main__":
    unittest.main()
