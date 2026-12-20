"""Refuse independently corrupted evidence even if it is well-formed JSON."""

import copy
import tempfile
from pathlib import Path
import unittest
from unittest.mock import patch

import report


class Evidence(unittest.TestCase):
    def setUp(self):
        self.counter = object()
        self.costs = patch.object(
            report, "cost", side_effect=lambda _, src: {"sha256": report.sha(src)}
        )
        self.costs.start()
        self.addCleanup(self.costs.stop)

    def test_receipt_input_is_bounded_before_decoding(self):
        with tempfile.TemporaryDirectory() as work:
            path = Path(work) / "receipt.json"
            path.write_bytes(b"{}")
            self.assertEqual(report.rematch.read_receipt(path), b"{}")
            with path.open("r+b") as output:
                output.truncate(4 * 1024 * 1024 + 1)
            with self.assertRaisesRegex(ValueError, "oversized"):
                report.rematch.read_receipt(path)
            with self.assertRaisesRegex(ValueError, "regular"):
                report.rematch.read_receipt(Path(work))

    def test_driver_bytes_result_kind_and_exit_identity(self):
        case = dict(task="v001", index=0, expected=1, call="abs_val(-1)")
        row = self.row(case, 1)
        self.check(row, case)
        for key, value in (
            ("index", False),
            ("call", "abs_val(1)"),
            ("expected", True),
            ("outcome", "different"),
            ("interpreter_stdout_sha256", "invalid"),
            ("kodo_value", True),
        ):
            with self.assertRaises(ValueError):
                self.check(dict(row, **{key: value}), case)
        for arm in report.scalar.ARMS:
            for field, value in (
                ("build_status", False),
                ("run_status", 1),
                ("source_sha256", report.sha(b"other")),
                ("stdout_sha256", report.sha(b"2\n")),
                ("binary_sha256", "missing"),
            ):
                forged = copy.deepcopy(row)
                forged[arm + "_native"][field] = value
                with self.assertRaises(ValueError):
                    self.check(forged, case)

    def test_floor_mismatch_requires_the_actual_ten_step_value(self):
        case = dict(task="v010", index=3, expected=1000, call="isqrt(1000000)")
        n = 500000
        for _ in range(10):
            n = (n + 1000000 // n) // 2
        self.assertNotEqual(n, 1000)
        self.check(self.row(case, n), case)
        for fake in (n - 1, n + 1, 1000):
            with self.assertRaises(ValueError):
                self.check(self.row(case, fake), case)

    def test_other_duplicate_must_be_a_match(self):
        case = dict(task="v018", input=[[1, 1, 1], 1], expected=0)
        self.check(self.row(case, 1, "other_matching_duplicate"), case, True)
        for bad in (-1, 3):
            with self.assertRaises(ValueError):
                self.check(self.row(case, bad, "other_matching_duplicate"), case, True)

    def row(self, case, observed, mismatch="kodo_floor_mismatch"):
        expected = case["expected"]
        row = dict(
            **case,
            outcome="equal" if observed == expected else mismatch,
            interpreter_stdout_sha256=report.sha(report.encode([expected])),
        )
        for arm, value in (("kodo", observed), ("semaprax", expected)):
            source = arm.encode()
            row[arm] = report.cost(self.counter, source)
            row[arm + "_value"] = value
            row[arm + "_native"] = dict(
                build_status=0,
                run_status=0,
                binary_sha256=report.sha(b"program"),
                source_sha256=report.sha(source),
                stdout_sha256=report.sha(report.encode([value])),
            )
        return row

    def check(self, row, case, collection=False):
        report.check_pair(row, case, b"kodo", b"semaprax", self.counter, collection)
