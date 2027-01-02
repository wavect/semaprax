"""Regression controls for record, Option and tuple branch choices."""

import importlib.util
import os
from pathlib import Path
import sys
import unittest
from unittest.mock import patch

HAS_SOLVER = importlib.util.find_spec("z3") is not None
if HAS_SOLVER:
    sys.path.insert(0, str(Path(__file__).resolve().parent))
    import operation_joins as joins

SPX = Path(os.environ.get("SPX", ""))


@unittest.skipUnless(HAS_SOLVER, "local z3-solver required")
class Inventory(unittest.TestCase):
    def test_both_paths_and_each_admitted_type_required(self):
        rows = [r for r in joins.CASES if r.name != "tuple-fault-no"]
        self.assertEqual(
            joins.check(rows)["problems"], ["expected both paths tuple-fault"]
        )
        with patch.dict(joins.results.OPTION, {"new": "u8"}):
            self.assertEqual(
                joins.check()["problems"], ["expected both paths option-u8"]
            )
        with patch.dict(joins.PINS, {"record_results.py": "0" * 64}):
            self.assertEqual(
                joins.check()["problems"], ["review changed encoder record_results.py"]
            )


@unittest.skipUnless(
    HAS_SOLVER and SPX.is_absolute(), "local compiler and z3-solver required"
)
class Live(unittest.TestCase):
    def test_wrong_payload_for_same_tag_has_standalone_replay(self):
        original = joins.results.join

        def flipped(ty, condition, left, right, choices):
            if ty in joins.results.OPTION:
                left, right = right, left
            return original(ty, condition, left, right, choices)

        checker = joins.ops.Checker(SPX)
        with patch.object(joins.results, "join", flipped):
            report = joins.run(checker, ["option-payload-no"])
            self.assertEqual(joins.replay(checker, report)["status"], "disagreement")
        self.assertEqual(joins.replay(checker, report)["status"], "agreed")
        small = report["rows"][0]["reduction"]
        self.assertTrue(small["compact"])
        self.assertIn("Some(1)", small["source"])
        small["source"] += " "
        with self.assertRaisesRegex(ValueError, "altered fixture"):
            joins.replay(checker, report)
        self.assertEqual(report["status"], "disagreement", report["rows"])
        (row,) = report["rows"]
        self.assertEqual(row["actual"]["value"], 23)
        self.assertEqual(row["expected"]["value"], 12)
        self.assertIn("Some(23)", row["source"])
        self.assertEqual(
            joins.run(checker, [row["name"]])["status"], "selection_agreed"
        )

    def test_compact_examples_preserve_each_branch(self):
        rows = tuple(joins.compact(row) for row in joins.CASES)
        with patch.object(joins, "CASES", rows):
            report = joins.run(joins.ops.Checker(SPX))
        errors = [r for r in report["rows"] if r["status"] != "agreed"]
        self.assertEqual(errors, [])

    def test_join_observations(self):
        hosts = {
            lane: Path(os.environ[var])
            for lane, var in (("native", "CLANG"), ("wasm", "NODE"))
            if os.environ.get(var)
        }
        report = joins.run(joins.ops.Checker(SPX, hosts=hosts))
        errors = [
            {k: v for k, v in r.items() if k != "source"}
            for r in report["rows"]
            if r["status"] != "agreed"
        ]
        self.assertEqual(report["inventory"]["problems"], [])
        self.assertEqual(report["status"], "agreed", errors[:8])
        self.assertEqual(
            report["totals"]["agreed"],
            len(joins.CASES) + len(joins.REPRESENTATIVES) * len(hosts),
        )


if __name__ == "__main__":
    unittest.main()
