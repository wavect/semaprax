import importlib.util
import unittest
from types import SimpleNamespace
from unittest.mock import patch


if importlib.util.find_spec("z3") is None:
    raise unittest.SkipTest("optional z3-solver required")

import z3  # noqa: E402
import body_proof  # noqa: E402


class BodyProofTest(unittest.TestCase):
    def run_proof(self, pre=(), body=None, post=()):
        x = z3.BitVec("x", 64)
        terms = SimpleNamespace(
            args=[x], pre=list(pre), body=body or (x, z3.BoolVal(True)), post=list(post)
        )
        node = {
            "id": "f",
            "requires_graph": [None] * len(pre),
            "ensures_graph": [None] * len(post),
        }
        with patch.object(body_proof.body_terms, "lower", return_value=terms):
            return body_proof.prove(node)

    def test_proved_and_missing_ensures(self):
        result = self.run_proof(post=[(z3.BoolVal(True), z3.BoolVal(True))])
        self.assertEqual(result["status"], "proved")
        self.assertEqual(result["obligations"][0]["args"], ["0"])
        self.assertEqual(self.run_proof()["status"], "incomplete")

    def test_impossible_preconditions(self):
        result = self.run_proof(
            pre=[(z3.BoolVal(False), z3.BoolVal(True))],
            post=[(z3.BoolVal(True), z3.BoolVal(True))],
        )
        self.assertEqual(result["status"], "incomplete")
        self.assertEqual(
            [o["status"] for o in result["obligations"]],
            ["proved", "incomplete", "blocked", "blocked"],
        )

    def test_body_fault_blocks_postcondition(self):
        result = self.run_proof(
            body=(z3.BitVecVal(0, 64), z3.BoolVal(False)),
            post=[(z3.BoolVal(False), z3.BoolVal(True))],
        )
        self.assertEqual(result["status"], "refuted")
        self.assertEqual(result["obligations"][1]["reason"], "arithmetic")
        self.assertEqual(result["obligations"][2]["status"], "blocked")

    def test_postcondition_refutation_and_order(self):
        result = self.run_proof(
            post=[
                (z3.BoolVal(False), z3.BoolVal(True)),
                (z3.BoolVal(True), z3.BoolVal(True)),
            ]
        )
        self.assertEqual(result["obligations"][2]["reason"], "postcondition")
        self.assertEqual(result["obligations"][3]["status"], "blocked")

    def test_refusal_retains_slots(self):
        node = {"id": "f", "requires_graph": [None, None], "ensures_graph": [None]}
        with patch.object(body_proof.body_terms, "lower", side_effect=ValueError):
            result = body_proof.prove(node)
        self.assertEqual(len(result["obligations"]), 5)
        self.assertTrue(all(o["status"] == "incomplete" for o in result["obligations"]))

    def test_clause_budget_retains_every_unanswered_site(self):
        node = {"id": "limit", "requires_graph": [], "ensures_graph": [{}] * 9}
        with patch.object(body_proof, "_solve", side_effect=AssertionError):
            result = body_proof.prove(node)
        self.assertEqual(result["status"], "incomplete")
        self.assertEqual(
            [o["index"] for o in result["obligations"][2:]], list(range(9))
        )
        self.assertEqual({o["status"] for o in result["obligations"]}, {"incomplete"})

    def test_direct_smt_keeps_resource_limit(self):
        x = z3.BitVec("x", 64)
        with patch.object(body_proof, "RESOURCE_LIMIT", 1):
            self.assertEqual(
                body_proof._check([x * x == 9], [x], direct_smt=True),
                ("unknown", None),
            )

    def test_unknown_never_proves(self):
        with patch.object(body_proof, "_check", return_value=("unknown", None)):
            result = self.run_proof(post=[(z3.BoolVal(True), z3.BoolVal(True))])
        self.assertEqual(result["status"], "incomplete")


class BitwiseCallTermsTest(unittest.TestCase):
    @staticmethod
    def integer(value):
        return {
            "type_id": "i64",
            "ownership_mode": "value",
            "kind": "int",
            "value": str(value),
        }

    @staticmethod
    def call(name, *args):
        return {
            "type_id": "i64",
            "ownership_mode": "value",
            "kind": "call",
            "callee": name,
            "args": list(args),
        }

    @staticmethod
    def add(left, right):
        return {
            "type_id": "i64",
            "ownership_mode": "value",
            "kind": "binary",
            "op": "+",
            "left": left,
            "right": right,
        }

    def lower(self, expression):
        return body_proof.body_terms.Lowerer(allow_bitwise=True).expr(
            expression, {}, "i64"
        )

    def test_signed_operands_and_high_bit_masks(self):
        cases = [
            ("i64_bit_and", -1, -(1 << 63), -(1 << 63)),
            ("i64_bit_and", -2, 0xFFFFFFFF, 0xFFFFFFFE),
            ("i64_bit_xor", -(1 << 63), -1, (1 << 63) - 1),
            ("i64_bit_xor", -6, 3, -7),
            ("i64_bit_or", -(1 << 63), 1, -(1 << 63) + 1),
            ("i64_bit_or", -8, 3, -5),
        ]
        for name, left, right, expected in cases:
            with self.subTest(name=name, left=left, right=right):
                value, safe = self.lower(
                    self.call(
                        "core.num." + name, self.integer(left), self.integer(right)
                    )
                )
                self.assertEqual(z3.simplify(value).as_signed_long(), expected)
                self.assertTrue(z3.is_true(z3.simplify(safe)))

    def test_both_operands_are_evaluated_even_when_masked(self):
        overflow = self.add(self.integer((1 << 63) - 1), self.integer(1))
        zero = self.integer(0)
        for args in ((overflow, zero), (zero, overflow)):
            with self.subTest(args=args):
                value, safe = self.lower(self.call("core.num.i64_bit_and", *args))
                self.assertEqual(z3.simplify(value).as_signed_long(), 0)
                self.assertTrue(z3.is_false(z3.simplify(safe)))

    def test_range_shortcuts_keep_nearby_overflows(self):
        def mask(x, m):
            return self.call("core.num.i64_bit_and", self.integer(x), self.integer(m))

        for op, left, right in (
            ("*", mask(-1, 2**32 - 1), mask(-1, 2**32 - 1)),
            ("+", mask(-1, 2**63 - 1), self.integer(1)),
            ("-", mask(-1, -(2**63)), self.integer(1)),
        ):
            with self.subTest(op=op):
                _, safe = self.lower({**self.add(left, right), "op": op})
                self.assertTrue(z3.is_false(z3.simplify(safe)))
        with self.assertRaises(ValueError):
            body_proof.body_terms.Lowerer().expr(mask(1, 1), {}, "i64")

    def test_invalid_call_shapes_and_near_miss_identities_are_refused(self):
        x = self.integer(1)
        valid = self.call("core.num.i64_bit_and", x, x)
        invalid = [
            self.call("core.num.i64_bit_and"),
            self.call("core.num.i64_bit_and", x),
            self.call("core.num.i64_bit_and", x, x, x),
            {**valid, "args": None},
            {
                **valid,
                "args": [
                    x,
                    {
                        "type_id": "bool",
                        "ownership_mode": "value",
                        "kind": "bool",
                        "value": True,
                    },
                ],
            },
            {**valid, "type_id": "bool"},
            {**valid, "ownership_mode": "borrow"},
        ]
        for name in (
            "core.num.i64_bit_and",
            "core.num.i64_bit_xor",
            "core.num.i64_bit_or",
        ):
            invalid.extend(
                [
                    self.call(name + "_extra", x, x),
                    self.call(name.replace("core.num.", "other.num."), x, x),
                    self.call(name.replace("core.num.", ""), x, x),
                ]
            )
        for expression in invalid:
            with self.subTest(expression=expression):
                with self.assertRaises(ValueError):
                    self.lower(expression)

    def test_word_shift_boundaries_and_sign(self):
        cases = (
            ("i64_bit_not", (0,), -1),
            ("i64_bit_not", (-(1 << 63),), (1 << 63) - 1),
            ("i64_shl", (1, 63), -(1 << 63)),
            ("i64_shl", ((1 << 63) - 1, 1), -2),
            ("i64_shr", (-(1 << 63), 63), -1),
            ("i64_shr", (-7, 1), -4),
            ("i64_ushr", (-1, 0), -1),
            ("i64_ushr", (-1, 1), (1 << 63) - 1),
            ("i64_ushr", (-(1 << 63), 63), 1),
        )
        for name, args, expected in cases:
            with self.subTest(name=name, args=args):
                value, safe = self.lower(
                    self.call("core.num." + name, *(self.integer(n) for n in args))
                )
                self.assertEqual(z3.simplify(value).as_signed_long(), expected)
                self.assertTrue(z3.is_true(z3.simplify(safe)))

    def test_word_shift_invalid_counts_and_faulting_operands(self):
        overflow = self.add(self.integer((1 << 63) - 1), self.integer(1))
        for name in ("i64_shl", "i64_shr", "i64_ushr"):
            for count in (-1, 64, -(1 << 63), (1 << 63) - 1):
                with self.subTest(name=name, count=count):
                    _, safe = self.lower(
                        self.call(
                            "core.num." + name, self.integer(0), self.integer(count)
                        )
                    )
                    self.assertTrue(z3.is_false(z3.simplify(safe)))
            for args in ((overflow, self.integer(1)), (self.integer(1), overflow)):
                _, safe = self.lower(self.call("core.num." + name, *args))
                self.assertTrue(z3.is_false(z3.simplify(safe)))
        _, safe = self.lower(self.call("core.num.i64_bit_not", overflow))
        self.assertTrue(z3.is_false(z3.simplify(safe)))
        with self.assertRaises(ValueError):
            body_proof.body_terms.Lowerer().expr(
                self.call("core.num.i64_bit_not", self.integer(0)), {}, "i64"
            )


if __name__ == "__main__":
    unittest.main()
