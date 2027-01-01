"""Inventory and negative controls for the ground IEEE operation checks."""

import importlib.util
import os
from pathlib import Path
import sys
from types import SimpleNamespace
import unittest
from unittest.mock import patch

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

    def reduce(self, name, outcomes, target="interpreter"):
        """Minimize against a fake engine: outcomes(inputs) -> expected, actual."""
        row = next(r for r in fp.CASES if r.name == name)

        def execute(checker, rows, predictor, hosts=None):
            (trial,) = rows
            expected, actual = outcomes(fp.literals(trial))
            compare = fp.operation_data.compare
            if target == "interpreter":
                return [compare(trial, expected, actual, target)]
            self.assertEqual(list(hosts), [target])
            returned = fp.backends.returned
            return [
                compare(trial, actual, actual, "interpreter"),
                compare(trial, returned("1"), returned("0"), target),
            ]

        checker = SimpleNamespace(hosts=dict(native="clang", wasm="node"))
        reports = execute(checker, [row], None, {target: None})
        with patch.object(fp, "execute", execute):
            return fp.minimize(checker, row, reports, target, None)

    def test_literals_cover_every_numeric_fixture(self):
        for row in fp.CASES:
            inputs = fp.literals(row)
            self.assertEqual(fp.substitute(row, inputs), row)
            for token in inputs:
                for smaller in fp.simpler(token):
                    self.assertTrue(fp.admitted(smaller, token), (token, smaller))
                    self.assertNotEqual(smaller, token)

    def test_reduction_keeps_boundary_failure(self):
        def outcomes(inputs):
            (value,) = map(int, inputs)
            returned = dict(kind="returned", type="i64", value=str(value))
            failed = dict(fp.backends.failed("semaprax.convert.v1", 1), column=1)
            # The wrong encoding returns one too many everywhere.
            wrong = dict(returned, value=str(value + 1))
            return wrong, failed if float(value) >= 2.0**63 else returned

        row, record = self.reduce("upper", outcomes)
        self.assertEqual(record["inputs"], ["9223372036854775807"])
        self.assertGreater(record["probes"], 0)
        self.assertIn("9223372036854775807", row.expr)

    def test_reduction_keeps_zero_sign_and_backend(self):
        def outcomes(inputs):
            left, right = map(float, inputs)
            read = lambda x: dict(  # noqa: E731
                kind="returned", type="f64", value=fp.struct.pack(">d", x).hex()
            )
            return read(left * right), read(-left * right)

        for target in ("interpreter", "native", "wasm"):
            with self.subTest(target=target):
                row, record = self.reduce("f64-mul", outcomes, target)
                self.assertEqual(record["target"], target)
                self.assertEqual(record["original_inputs"], ["0.0", "1.0"])
                self.assertEqual(record["inputs"], ["0.0", "0.0"])
                self.assertEqual(row.expr, "-0.0 * 0.0")
                self.assertLessEqual(record["probes"], fp.BUDGETS[target])

    def test_subnormal_result_survives(self):
        def outcomes(inputs):
            left, right = map(float, inputs)
            read = lambda x: dict(  # noqa: E731
                kind="returned", type="f64", value=fp.struct.pack(">d", x).hex()
            )
            return read(left + right), read(left - right)

        _, record = self.reduce("f64-sub", outcomes)
        self.assertEqual(record["inputs"], ["0.0", "5.0e-324"])

    def test_replay_validates_before_execution(self):
        row = next(r for r in fp.CASES if r.name == "f64-tie")
        good = dict(
            name=row.name,
            key=row.key,
            target="interpreter",
            status="disagreement",
            inputs=["2.0", "1.0"],
            source=fp.module([fp.substitute(row, ["2.0", "1.0"])]).decode(),
        )
        checker = SimpleNamespace(hosts={})
        for change, problem in (
            (dict(source="module other;\n"), "recorded source drift"),
            (dict(inputs=["2.0"]), "invalid recorded values"),
            (dict(inputs=["2.0", "f64_abs(1.0)"]), "invalid recorded values"),
            (dict(inputs=["2.0f32", "1.0"]), "invalid recorded values"),
            (dict(name="absent"), "recorded case no longer exists"),
            (dict(target="native"), "replay needs the native host"),
        ):
            with self.subTest(change=change), patch.object(fp, "execute") as execute:
                report = dict(schema=fp.SCHEMA, rows=[good, dict(good, **change)])
                with self.assertRaisesRegex(ValueError, problem):
                    fp.replay(checker, report)
                execute.assert_not_called()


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

    def test_wrong_encoding_is_minimized_and_replayed(self):
        checker = fp.ops.Checker(SPX)
        subtract = fp.z3.fpSub
        for name, constructor, wrong, inputs, text in (
            ("f64-tie", "fpAdd", subtract, ["2.0", "1.0"], "2.0 + 1.0"),
            ("f64-mul", "fpNeg", lambda a: a, ["0.0", "0.0"], "-0.0 * 0.0"),
        ):
            with self.subTest(name=name):
                with patch.object(fp.z3, constructor, wrong):
                    report = fp.run(checker, [name])
                    self.assertEqual(report["status"], "disagreement")
                    self.assertEqual(
                        fp.replay(checker, report)["status"], "disagreement"
                    )
                (row,) = report["rows"]
                self.assertEqual(row["target"], "interpreter")
                self.assertEqual(row["inputs"], inputs)
                self.assertNotEqual(row["original_inputs"], inputs)
                self.assertIn(text, row["source"])
                # The reduced input agrees once the encoding is restored.
                self.assertEqual(fp.replay(checker, report)["status"], "agreed")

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
