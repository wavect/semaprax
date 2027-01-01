"""Check tuple inventory drift, concrete executions and disagreement replay."""

import importlib.util
import operator
import os
from pathlib import Path
import sys
import unittest
from unittest.mock import patch

HAS_SOLVER = importlib.util.find_spec("z3") is not None
if HAS_SOLVER:
    sys.path.insert(0, str(Path(__file__).resolve().parent))
    import operation_tuples as tuples

SPX = Path(os.environ.get("SPX", ""))


@unittest.skipUnless(HAS_SOLVER, "local z3-solver required")
class Inventory(unittest.TestCase):
    def test_return_and_overflow_each_need_a_row(self):
        for name, message in [
            ("i64-add", "missing row"),
            ("i64-add-over", "missing overflow"),
        ]:
            remaining = [row for row in tuples.CASES if row.name != name]
            self.assertEqual(
                tuples.check(remaining)["problems"], [message + " binary:+:i64"]
            )

    def test_unlisted_operator_and_changed_encoder(self):
        with patch.dict(tuples.records.OPS, {"%": (operator.mod, 3)}):
            self.assertIn("missing row binary:%:u8", tuples.check()["problems"])
        with patch.dict(tuples.PINS, {"tuple_float.py": "0" * 64}):
            self.assertEqual(
                tuples.check()["problems"], ["review changed encoder tuple_float.py"]
            )


@unittest.skipUnless(
    HAS_SOLVER and SPX.is_absolute(), "local compiler and z3-solver required"
)
class Live(unittest.TestCase):
    def test_wrong_subtraction_has_standalone_replay(self):
        checker = tuples.ops.Checker(SPX)
        with patch.dict(tuples.records.OPS, {"-": (operator.add, 2)}):
            report = tuples.run(checker, ["i64-sub"])
        self.assertEqual(report["status"], "disagreement", report["rows"])
        (row,) = report["rows"]
        self.assertEqual(row["actual"]["value"], 1)
        self.assertEqual(row["expected"]["value"], 0)
        self.assertIn("t.0 - t.1", row["source"])
        self.assertEqual(
            tuples.run(checker, [row["name"]])["status"], "selection_agreed"
        )

    def test_typed_tuple_operators(self):
        hosts = {
            lane: Path(os.environ[var])
            for lane, var in (("native", "CLANG"), ("wasm", "NODE"))
            if os.environ.get(var)
        }
        report = tuples.run(tuples.ops.Checker(SPX, hosts=hosts))
        errors = [
            {k: v for k, v in r.items() if k != "source"}
            for r in report["rows"]
            if r["status"] != "agreed"
        ]
        self.assertEqual(report["inventory"]["problems"], [])
        self.assertEqual(report["status"], "agreed", errors[:8])
        self.assertEqual(
            report["totals"]["agreed"],
            len(tuples.CASES) + len(tuples.REPRESENTATIVES) * len(hosts),
        )
        print(
            len(report["coverage"]),
            "signatures,",
            len(tuples.CASES),
            "checked rows,",
            report["totals"]["agreed"],
            "agreements",
        )


if __name__ == "__main__":
    unittest.main()
