"""Inventory and negative controls for the ground IEEE operation checks."""

import importlib.util
import os
from pathlib import Path
import sys
import unittest

HAS_SOLVER = importlib.util.find_spec("z3") is not None
if HAS_SOLVER:
    sys.path.insert(0, str(Path(__file__).resolve().parent))
    import operation_floats as fp

SPX = Path(os.environ.get("SPX", ""))


@unittest.skipUnless(HAS_SOLVER, "local z3-solver required")
class Inventory(unittest.TestCase):
    def test_missing_operator_and_conversion(self):
        inv = fp.encoder_inventory
        self.assertEqual(inv.check(fp.CASES)["status"], "complete")
        for key in ("binary:/:f32", "builtin:core.num.i64_from_f64:f64->i64"):
            self.assertTrue(inv.missing_row_control(fp.CASES, key))

    def test_nan_class_does_not_hide_zero_sign(self):
        def read(bits):
            return fp.observed(dict(kind="returned", type="f32", value=bits))["value"]

        self.assertEqual(read("ffc00001"), "nan")
        self.assertNotEqual(read("00000000"), read("80000000"))


@unittest.skipUnless(
    HAS_SOLVER and SPX.is_absolute(), "local compiler and z3-solver required"
)
class Live(unittest.TestCase):
    def test_incorrect_encoding_has_standalone_replay(self):
        def wrong(row, nodes):
            actual = fp.predict(row, nodes)
            return dict(actual, value="0000000000000000")

        checker = fp.ops.Checker(SPX)
        report = fp.run(checker, ["f64-neg"], predictor=wrong)
        self.assertEqual(report["status"], "disagreement")
        (row,) = report["rows"]
        self.assertEqual(
            row["actual"], dict(kind="returned", type="f64", value="8000000000000000")
        )
        self.assertEqual(row["function"], "ops.float.f64-neg")
        self.assertIn("-0.0", row["source"])
        self.assertEqual(fp.run(checker, [row["name"]])["status"], "selection_agreed")

    def test_same_status_wrong_site_disagrees(self):
        def wrong(row, node):
            first = fp.predict(row, node)
            second = row.render().rindex("i64_from_f64(") + 1
            return dict(first, column=second)

        checker = fp.ops.Checker(SPX)
        report = fp.run(checker, ["nan-twice"], predictor=wrong)
        self.assertEqual(report["status"], "disagreement")
        (record,) = report["rows"]
        line = record["source"].splitlines()[1]
        status = fp.backends.failed("semaprax.convert.v1", 2)
        self.assertEqual(
            record["actual"], dict(status, column=line.index("i64_from_f64(") + 1)
        )
        self.assertEqual(
            record["expected"], dict(status, column=line.rindex("i64_from_f64(") + 1)
        )

    def test_checked_float_operations(self):
        hosts = {
            key: Path(os.environ[var])
            for key, var in (("native", "CLANG"), ("wasm", "NODE"))
            if os.environ.get(var)
        }
        report = fp.run(fp.ops.Checker(SPX, hosts=hosts))
        self.assertEqual(
            report["status"],
            "agreed",
            [row for row in report["rows"] if row["status"] != "agreed"],
        )
        by_name = {
            r["name"]: r["actual"]
            for r in report["rows"]
            if r["target"] == "interpreter"
        }
        for row in fp.CASES:
            if row.name in ("range-inf-upper", "range-upper-inf", "nan-twice"):
                column = row.render().index("i64_from_f64(") + 1
            elif row.name == "lazy-second":
                column = row.render().rindex("i64_from_f64(") + 1
            else:
                continue
            self.assertEqual(by_name[row.name]["column"], column, row.name)
        self.assertEqual(
            report["totals"]["agreed"],
            len(fp.CASES) + len(fp.REPRESENTATIVES) * len(hosts),
        )


if __name__ == "__main__":
    unittest.main()
