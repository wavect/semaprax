"""Inventory and negative controls for the ground data operation checks."""

import importlib.util
import os
from pathlib import Path
import sys
import unittest

HAS_SOLVER = importlib.util.find_spec("z3") is not None
if HAS_SOLVER:
    sys.path.insert(0, str(Path(__file__).resolve().parent))
    import operation_data as data

SPX = Path(os.environ.get("SPX", ""))


@unittest.skipUnless(HAS_SOLVER, "local z3-solver required")
class Inventory(unittest.TestCase):
    def test_returning_row_required_even_if_refusal_is_covered(self):
        table = data.inventory()
        self.assertEqual((table["missing"], table["stale"]), ([], []))
        remaining = [
            row for row in data.CASES if row.name != "slice" and row.name != "lazy"
        ]
        self.assertEqual(data.inventory(remaining)["missing"], ["core.string.slice"])

    def test_wrong_failure_and_unexpected_success_are_distinct(self):
        row = next(r for r in data.CASES if r.name == "range-first")
        fault = data.backends.failed("semaprax.text.v1", 1)
        wrong = data.backends.failed("semaprax.text.v1", 2)
        ok = dict(kind="returned", value=0)
        self.assertEqual(
            data.compare(row, fault, wrong, "interpreter")["status"], "disagreement"
        )
        self.assertEqual(
            data.compare(row, ok, ok, "interpreter")["status"], "malformed"
        )


@unittest.skipUnless(
    HAS_SOLVER and SPX.is_absolute(), "local compiler and z3-solver required"
)
class Live(unittest.TestCase):
    def test_incorrect_encoding_has_standalone_replay(self):
        def wrong(row, nodes):
            actual = data.predict(row, nodes)
            return dict(actual, value=actual["value"] + 1)

        checker = data.ops.Checker(SPX)
        report = data.run(checker, ["bytes"], predictor=wrong)
        self.assertEqual(report["status"], "disagreement")
        (row,) = report["rows"]
        self.assertEqual(row["actual"], dict(kind="returned", value=6))
        self.assertEqual(row["function"], "data.case.bytes")
        self.assertIn("é🦀", row["source"])
        self.assertEqual(data.run(checker, [row["name"]])["status"], "selection_agreed")

    def test_checked_data_operations(self):
        hosts = {
            key: Path(os.environ[var])
            for key, var in (("native", "CLANG"), ("wasm", "NODE"))
            if os.environ.get(var)
        }
        report = data.run(data.ops.Checker(SPX, hosts=hosts))
        self.assertEqual(
            report["status"],
            "agreed",
            [row for row in report["rows"] if row["status"] != "agreed"],
        )
        self.assertEqual(
            report["totals"]["agreed"],
            len(data.CASES) + len(data.REPRESENTATIVES) * len(hosts),
        )


if __name__ == "__main__":
    unittest.main()
