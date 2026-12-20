"""Bounded SMT translation, hostile solver outputs and live checked examples."""

import json
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch
from types import SimpleNamespace
import smt_compare as smt

SPX = os.getenv("SPX")
SOLVER = os.getenv("SPX_SOLVER")


def num(n):
    return dict(kind="int", type_id="i64", ownership_mode="value", value=str(n))


def var(name):
    return dict(
        kind="place",
        type_id="i64",
        ownership_mode="value",
        place={"root": name, "projections": []},
    )


def binary(op, left, right, ty):
    return dict(
        kind="binary", type_id=ty, ownership_mode="value", op=op, left=left, right=right
    )


def node(pre):
    return dict(
        persistent=True,
        effects=[],
        result={"type_id": "i64", "ownership_mode": "value"},
        params=[
            dict(id="x", type_id="i64", ownership_mode="value"),
            dict(id="y", type_id="i64", ownership_mode="value"),
        ],
        return_type_id="i64",
        result_id="result",
        requires_graph=[pre],
        ensures_graph=[binary(">=", var("result"), num(0), "bool")],
    )


class Model(unittest.TestCase):
    def test_signed_periodic_and_multivariable(self):
        mod = binary("%", var("x"), num(3), "i64")
        condition = binary("==", mod, var("y"), "bool")
        f = smt.Fragment(node(condition))
        self.assertTrue(smt.evaluate(f.pre, {"x0": -4, "x1": -1, "r": 0}))
        self.assertFalse(smt.evaluate(f.pre, {"x0": -4, "x1": 2, "r": 0}))
        expression, valid = smt.smt(f.pre)
        self.assertIn("(mod (- x0) 3)", expression)
        self.assertTrue(valid)

    def test_nested_remainders_keep_one_copy_of_the_dividend(self):
        tree = var("x")
        for _ in range(100):
            tree = binary("%", tree, num(3), "i64")
        frame = smt.Fragment(node(binary("==", tree, var("y"), "bool")))
        formula, valid = smt.smt(frame.pre)
        self.assertEqual(formula.count("(let ((dividend "), 99)
        self.assertLess(len(formula) + len(valid), 16384)
        self.assertTrue(smt.evaluate(frame.pre, {"x0": -7, "x1": -1, "r": 0}))

    def test_query_size_refused_before_launch(self):
        with patch.object(smt.subprocess, "run") as launch:
            with self.assertRaisesRegex(ValueError, "solver request exceeds"):
                smt.solve(Path("/z3"), Path("/"), "", "x" * smt.MAX_QUERY_BYTES, ["x0"])
            launch.assert_not_called()

    def test_overflow_is_not_boolean_comparison(self):
        expression = binary(">", binary("+", var("x"), num(1), "i64"), num(0), "bool")
        f = smt.Fragment(node(expression))
        with self.assertRaises(ArithmeticError):
            smt.evaluate(f.pre, {"x0": smt.HI, "x1": 0, "r": 0})
        self.assertIn(str(smt.HI), smt.smt(f.pre)[1])
        for divisor in (0, -1):
            with self.assertRaises(ValueError):
                smt.Fragment(
                    node(
                        binary(
                            "==",
                            binary("%", var("x"), num(divisor), "i64"),
                            num(0),
                            "bool",
                        )
                    )
                )
        with self.assertRaises(ValueError):
            smt.Fragment(
                node(
                    binary("==", binary("%", var("x"), var("y"), "i64"), num(0), "bool")
                )
            )

    def test_short_circuit_does_not_evaluate_dead_operand(self):
        bad = binary(">", binary("+", var("x"), num(1), "i64"), num(0), "bool")
        false = dict(kind="bool", type_id="bool", ownership_mode="value", value=False)
        f = smt.Fragment(node(binary("&&", false, bad, "bool")))
        self.assertFalse(smt.evaluate(f.pre, {"x0": smt.HI, "x1": 0, "r": 0}))

    def test_model_replay_parser_and_unknown(self):
        self.assertEqual(
            smt.parse_values(b"((x0 (- 3)) (r 7))", ["x0", "r"]), {"x0": -3, "r": 7}
        )
        for wire in (b"((x0 1)(x0 2))", b"((x0 1))", b"((x0 1)(r (+ 1 2)))"):
            with self.assertRaises(ValueError):
                smt.parse_values(wire, ["x0", "r"])
        with tempfile.TemporaryDirectory() as work:

            def unknown(*args, **kwargs):
                kwargs["stdout"].write(b"unknown\n")
                return SimpleNamespace(returncode=0)

            with patch.object(smt.subprocess, "run", side_effect=unknown):
                self.assertEqual(
                    smt.solve(Path("/z3"), Path(work), "", "true", ["x0"]),
                    ("unknown", None),
                )


def source(pre):
    return f"""module rates;
@id("rates.rate")
fn rate(x: i64, y: i64) -> i64
    requires {pre}
    ensures result >= 0
{{
    0
}}

@id("app.main")
fn main() -> i64 {{ 0 }}
""".encode()


@unittest.skipUnless(
    SPX and SOLVER, "set SPX and SPX_SOLVER for live checked SMT replay"
)
class Live(unittest.TestCase):
    def test_checked_multivariable_break_and_periodic_widening(self):
        with tempfile.TemporaryDirectory() as name:
            root = Path(name).resolve()
            old, new = root / "old.spx", root / "new.spx"
            old.write_bytes(source("x + y < 3"))
            new.write_bytes(source("x + y < 2"))
            wire, status = smt.run(
                Path(SPX), Path(SOLVER), old, new, "rates.rate", root, -3, 3
            )
            doc = json.loads(wire)
            self.assertEqual((status, doc["status"]), (3, "breaking"))
            self.assertEqual(
                doc["witnesses"]["removed_input"]["x0"]
                + doc["witnesses"]["removed_input"]["x1"],
                2,
            )
            self.assertEqual(doc["runtime_replay"][0]["outcome"]["kind"], "returned")
            self.assertEqual(doc["runtime_replay"][1]["outcome"]["status"]["code"], 1)
            old.write_bytes(source("x % 3 == 0"))
            new.write_bytes(source("x % 3 == 0 || y == 0"))
            wire, status = smt.run(
                Path(SPX), Path(SOLVER), old, new, "rates.rate", root, -3, 3
            )
            self.assertEqual(
                (status, json.loads(wire)["status"]), (0, "bounded_compatible")
            )

    def test_negative_nested_remainder_replayed_in_interpreter(self):
        with tempfile.TemporaryDirectory() as name:
            root = Path(name).resolve()
            old, new = root / "old.spx", root / "new.spx"
            old.write_bytes(source("x <= 0"))
            new.write_bytes(source("x <= 0 && x % 5 % 3 >= 0"))
            wire, status = smt.run(
                Path(SPX), Path(SOLVER), old, new, "rates.rate", root, -4, 4
            )
            doc = json.loads(wire)
            self.assertEqual(status, 3)
            self.assertIn(doc["witnesses"]["removed_input"]["x0"], (-4, -2, -1))
            self.assertEqual(doc["runtime_replay"][1]["outcome"]["status"]["code"], 1)
