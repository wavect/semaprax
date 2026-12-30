import unittest

from call_eval import BitwiseEvaluator, evaluate


def expr(kind, t, **kwargs):
    return dict(kind=kind, type_id=t, ownership_mode="value", **kwargs)


def integer(n):
    return expr("int", "i64", value=str(n))


def boolean(v, id="clause"):
    return expr("bool", "bool", value=v, id=id)


def binary(op, a, b, t="i64", **kwargs):
    return expr("binary", t, op=op, left=a, right=b, **kwargs)


def call(key, t="i64"):
    return expr("call", t, callee=key, args=[], id="call." + key)


def function(body, pre=None, post=None):
    return dict(
        kind="function",
        effects=[],
        params=[],
        result_id="result",
        result=dict(id="result", type_id=body["type_id"], ownership_mode="value"),
        return_type_id=body["type_id"],
        body=body,
        requires_graph=pre or [],
        ensures_graph=post or [],
    )


class ConcreteTests(unittest.TestCase):
    def test_nested_failure_aborts_outer_predicate(self):
        inner = function(integer(0), [boolean(False, "inner")])
        outer_pred = binary("==", call("inner"), integer(0), "bool", id="outer")
        result = evaluate(
            {"outer": function(integer(1), [outer_pred]), "inner": inner}, "outer", []
        )
        self.assertEqual(
            [e["outcome"] for e in result["events"]], ["failed", "aborted"]
        )
        self.assertEqual(
            result["failure"],
            dict(
                function="inner",
                phase="requires",
                index=0,
                stack=["outer", "inner"],
                sites=["call.inner"],
            ),
        )
        self.assertEqual(result["outcome"]["status"]["code"], 1)

    def test_argument_failure_does_not_enter_outer_call(self):
        inner = function(integer(0), [boolean(False, "no")])
        outer = function(integer(1))
        outer["params"] = [dict(id="p", type_id="i64", ownership_mode="value")]
        entry = function(dict(call("outer"), args=[call("inner")]))
        nodes = {"root": entry, "inner": inner, "outer": outer}
        fail = evaluate(nodes, "root", [])["failure"]
        self.assertEqual(fail["stack"], ["root", "inner"])
        self.assertEqual(fail["sites"], ["call.inner"])
        del entry["body"]["args"][0]["id"]
        with self.assertRaisesRegex(ValueError, "missing call identity"):
            evaluate(nodes, "root", [])

    def test_order_and_lazy(self):
        fault = binary("/", integer(1), integer(0))
        pred = binary(
            "&&",
            boolean(False),
            binary("==", fault, integer(0), "bool"),
            "bool",
            id="lazy",
        )
        result = evaluate({"f": function(integer(3), post=[pred])}, "f", [])
        self.assertEqual(result["outcome"]["status"]["class"], "contract")
        self.assertEqual(result["failure"]["phase"], "ensures")

    def test_arithmetic_faults_and_signed_remainder(self):
        cases = [
            ("+", 2**63 - 1, 1, 1),
            ("-", -(2**63), 1, 2),
            ("*", 2**62, 4, 3),
            ("/", 1, 0, 4),
            ("/", -(2**63), -1, 5),
            ("%", 1, 0, 6),
            ("%", -(2**63), -1, 7),
        ]
        for op, a, b, code in cases:
            with self.subTest(op=op, code=code):
                r = evaluate(
                    {"f": function(binary(op, integer(a), integer(b)))}, "f", []
                )
                self.assertEqual(r["outcome"]["status"]["code"], code)
        neg = expr("unary", "i64", op="-", value=integer(-(2**63)))
        self.assertEqual(
            evaluate({"f": function(neg)}, "f", [])["outcome"]["status"]["code"], 8
        )
        self.assertEqual(
            evaluate({"f": function(binary("%", integer(-7), integer(3)))}, "f", [])[
                "outcome"
            ]["value"],
            -1,
        )

    def test_hostile_recursion_and_argument(self):
        with self.assertRaises(ValueError):
            evaluate({"f": function(call("f"))}, "f", [])
        node = function(integer(1))
        node["params"] = [dict(id="x", type_id="i64", ownership_mode="value")]
        for value in ("-0", "01", "9223372036854775808"):
            with self.assertRaises(ValueError):
                evaluate({"f": node}, "f", [value])


class WordShiftConcreteTests(unittest.TestCase):
    def run_word(self, name, *args):
        node = function(dict(call("core.num." + name), args=list(args)))
        nodes = {"f": node}
        return evaluate(nodes, "f", [], worker=BitwiseEvaluator(nodes))["outcome"]

    def test_word_shift_boundaries_and_sign(self):
        cases = (
            ("i64_bit_not", (0,), -1),
            ("i64_bit_not", (-(1 << 63),), (1 << 63) - 1),
            ("i64_shl", (1, 63), -(1 << 63)),
            ("i64_shl", ((1 << 63) - 1, 1), -2),
            ("i64_shr", (-7, 1), -4),
            ("i64_shr", (-(1 << 63), 63), -1),
            ("i64_ushr", (-1, 0), -1),
            ("i64_ushr", (-1, 1), (1 << 63) - 1),
            ("i64_ushr", (-(1 << 63), 63), 1),
        )
        for name, args, expected in cases:
            with self.subTest(name=name, args=args):
                out = self.run_word(name, *(integer(n) for n in args))
                self.assertEqual(out, {"kind": "returned", "value": expected})

    def test_word_shift_invalid_counts_and_operand_order(self):
        divide = binary("/", integer(1), integer(0))
        overflow = binary("+", integer((1 << 63) - 1), integer(1))
        for name in ("i64_shl", "i64_shr", "i64_ushr"):
            for count in (-1, 64, -(1 << 63), (1 << 63) - 1):
                with self.subTest(name=name, count=count):
                    status = self.run_word(name, integer(1), integer(count))["status"]
                    self.assertEqual(
                        (status["domain_id"], status["class"], status["code"]),
                        ("semaprax.convert.v1", "adapter", 1),
                    )
            for left, right, code in (
                (divide, overflow, 4),
                (overflow, divide, 1),
                (divide, integer(64), 4),
                (integer(1), divide, 4),
            ):
                status = self.run_word(name, left, right)["status"]
                self.assertEqual(
                    (status["domain_id"], status["code"]),
                    ("semaprax.arithmetic.v1", code),
                )
        status = self.run_word("i64_bit_not", divide)["status"]
        self.assertEqual(
            (status["domain_id"], status["code"]), ("semaprax.arithmetic.v1", 4)
        )


if __name__ == "__main__":
    unittest.main()
