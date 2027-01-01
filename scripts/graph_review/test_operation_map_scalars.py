"""Check map scalar inventory drift, fault order, execution and replay."""

import copy
import importlib.util
import os
from pathlib import Path
import sys
import unittest
from unittest.mock import patch

HAS_SOLVER = importlib.util.find_spec("z3") is not None
if HAS_SOLVER:
    sys.path.insert(0, str(Path(__file__).resolve().parent))
    import operation_map_scalars as scalars

    TERM = scalars.map_terms.term

SPX = Path(os.environ.get("SPX", ""))


def subtract_for_add(expr, env, safety, path):
    """Encode every addition as subtraction, leaving the checked graph intact."""

    def rewrite(node):
        if isinstance(node, dict):
            if node.get("kind") == "binary" and node.get("op") == "+":
                node["op"] = "-"
            for child in node.values():
                rewrite(child)
        elif isinstance(node, list):
            for child in node:
                rewrite(child)

    changed = copy.deepcopy(expr)
    rewrite(changed)
    return TERM(changed, env, safety, path)


def expression(kind, ty="i64", **fields):
    return dict(fields, id="e", kind=kind, type_id=ty, ownership_mode="value")


def number(value, ty="i64"):
    return expression("int" if ty == "i64" else ty, ty, value=str(value))


def plus(left, right):
    return expression("binary", op="+", left=left, right=right)


@unittest.skipUnless(HAS_SOLVER, "local z3-solver required")
class Inventory(unittest.TestCase):
    def test_admitted_operators_are_complete(self):
        table = scalars.check()
        self.assertEqual(table["problems"], [])
        self.assertEqual(len(table["supported"]), 24)
        self.assertTrue(table["unsupported"])
        kinds = {
            row.failure for row in scalars.CASES if row.name in scalars.REPRESENTATIVES
        }
        self.assertEqual(kinds, {False, True})
        self.assertLessEqual(
            scalars.REPRESENTATIVES, {row.name for row in scalars.CASES}
        )

    def test_return_and_overflow_each_need_a_row(self):
        for key in sorted(scalars.FAULTING):
            for failure, message in (
                (False, "missing row "),
                (True, "missing overflow "),
            ):
                with self.subTest(key=key, failure=failure):
                    rows = [
                        r for r in scalars.CASES if r.key != key or r.failure != failure
                    ]
                    self.assertEqual(scalars.check(rows)["problems"], [message + key])

    def test_new_operator_and_changed_encoder(self):
        def multiply(expr, env, safety, path):
            if expr.get("op") == "*" and expr["type_id"] == "i64":
                expr = dict(expr, op="+")
            return TERM(expr, env, safety, path)

        with patch.object(scalars.map_terms, "term", multiply):
            problems = scalars.check()["problems"]
        self.assertIn("missing row binary:*:i64", problems)
        self.assertIn("missing overflow binary:*:i64", problems)

        source = Path(scalars.map_terms.__file__).read_bytes()
        problems = scalars.check(source=source + b'\nNEW = lambda op: op == "@"\n')[
            "problems"
        ]
        self.assertIn("review changed encoder map_terms.py", problems)
        self.assertIn("unexplained rejection binary:@:i64", problems)

    def test_dropped_safety_condition(self):
        def unchecked(expr, env, safety, path):
            return TERM(expr, env, [], path)

        with patch.object(scalars.map_terms, "term", unchecked):
            self.assertIn(
                "review changed failure condition binary:+:i64",
                scalars.check()["problems"],
            )


@unittest.skipUnless(HAS_SOLVER, "local z3-solver required")
class Prediction(unittest.TestCase):
    def predict(self, body):
        row = next(r for r in scalars.CASES if r.key == "binary:+:i64")
        return scalars.predict(row, {row.target: {"body": body}})

    def test_first_fault_selects_the_status(self):
        overflow = plus(number(scalars.HI), number(1))
        table = expression(
            "call",
            scalars.map_terms.MAP,
            callee="core.collection.map.new.v2",
            args=[number(1, "usize")],
        )
        table["ownership_mode"] = "own"
        read = expression(
            "call",
            callee="core.collection.map.value_at.v2",
            args=[table, number(0, "usize")],
        )
        failed = scalars.backends.failed
        self.assertEqual(
            self.predict(plus(overflow, read)), failed("semaprax.arithmetic.v1", 1)
        )
        self.assertEqual(
            self.predict(plus(read, overflow)), failed("semaprax.map.v2", 2)
        )

    def test_wrong_encoding_changes_the_prediction(self):
        body = plus(number(9), number(4))
        self.assertEqual(self.predict(body), dict(kind="returned", value=13))
        with patch.object(scalars.map_terms, "term", subtract_for_add):
            self.assertEqual(self.predict(body), dict(kind="returned", value=5))

    def test_unpaired_condition_is_refused(self):
        def extra(expr, env, safety, path):
            value = TERM(expr, env, safety, path)
            safety.append(scalars.z3.BoolVal(True))
            return value

        with patch.object(scalars.map_terms, "term", extra):
            with self.assertRaisesRegex(ValueError, "safety obligations"):
                self.predict(plus(number(1), number(1)))


@unittest.skipUnless(
    HAS_SOLVER and SPX.is_absolute(), "local compiler and z3-solver required"
)
class Live(unittest.TestCase):
    def test_wrong_addition_is_reduced_and_replayed(self):
        checker = scalars.ops.Checker(SPX)
        with patch.object(scalars.map_terms, "term", subtract_for_add):
            report = scalars.run(checker, ["i64-add-0"])
            self.assertEqual(report["status"], "disagreement", report["rows"])
            self.assertEqual(scalars.replay(checker, report)["status"], "disagreement")
        (row,) = report["rows"]
        self.assertEqual(row["original_values"], [9, -4])
        self.assertEqual(row["values"], [0, 1])
        self.assertIn("a + b", row["source"])
        self.assertEqual(scalars.replay(checker, report)["status"], "agreed")
        row["source"] += "\n"
        with self.assertRaisesRegex(ValueError, "source drift"):
            scalars.replay(checker, report)

    def test_map_scalar_operators(self):
        hosts = {
            lane: Path(os.environ[var])
            for lane, var in (("native", "CLANG"), ("wasm", "NODE"))
            if os.environ.get(var)
        }
        report = scalars.run(scalars.ops.Checker(SPX, hosts=hosts))
        errors = [
            {k: v for k, v in r.items() if k != "source"}
            for r in report["rows"]
            if r["status"] != "agreed"
        ]
        self.assertEqual(report["inventory"]["problems"], [])
        self.assertEqual(report["status"], "agreed", errors[:8])
        self.assertEqual(
            report["totals"]["agreed"],
            len(scalars.CASES) + len(scalars.REPRESENTATIVES) * len(hosts),
        )
        print(
            len(report["coverage"]),
            "signatures,",
            len(scalars.CASES),
            "checked rows,",
            report["totals"]["agreed"],
            "agreements",
        )


if __name__ == "__main__":
    unittest.main()
