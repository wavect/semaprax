import unittest
from pathlib import Path
from unittest.mock import patch

from common import CheckedFailure
from native_isa import printf_clear
from exprc_pair import CASES
from release_pair import compare, verify
from release_report import records, report


class ReleasePair(unittest.TestCase):
    def test_call_target_disambiguates_identical_prefix(self):
        diagnostic = bytes.fromhex("31c0e800000000")
        output = bytes.fromhex("31c0e8faffffff")
        self.assertEqual(printf_clear(100, diagnostic + output, 108), 7)
        with self.assertRaises(CheckedFailure):
            printf_clear(100, diagnostic + output, 109)
        with self.assertRaises(CheckedFailure):
            printf_clear(100, diagnostic + bytes.fromhex("31c0e8f9ffffff"), 107)

    def test_bound_observations(self):
        observed, launches = records()
        result = report(observed, launches)
        self.assertEqual(result["arithmetic_applications"], 46)
        self.assertEqual(sum(result["case_rounds"].values()), 81)

    def test_reject_intermediate_value_drift(self):
        observed, launches = records()
        observed["cases"][5]["values"][1] += 1
        with self.assertRaisesRegex(CheckedFailure, "register chain"):
            report(observed, launches)

    def test_reject_token_drift(self):
        observed, launches = records()
        observed["comparison"]["cases"][0]["module"]["o200k_base"] -= 1
        with self.assertRaisesRegex(CheckedFailure, "counts"):
            report(observed, launches)

    def test_reject_timing_drift(self):
        observed, launches = records()
        launches["rounds"][0]["summary"]["wins"] += 1
        with self.assertRaisesRegex(CheckedFailure, "timing summary"):
            report(observed, launches)

    def test_inventory_fails_before_execution(self):
        with patch("release_pair.run_fixed") as run:
            with self.assertRaises(CheckedFailure):
                compare(Path("/missing"), [], [], Path("/tmp"))
            run.assert_not_called()

    def test_verify_rejects_bad_schema(self):
        with self.assertRaises(CheckedFailure):
            verify({"schema": "wrong", "cases": []}, {"rounds": []})

    def test_no_silent_zip_truncation(self):
        with patch("release_pair.run_fixed") as run:
            with self.assertRaises(CheckedFailure):
                compare(
                    Path("/missing"),
                    [b""] * len(CASES),
                    [b""] * (len(CASES) - 1),
                    Path("/tmp"),
                )
            run.assert_not_called()


if __name__ == "__main__":
    unittest.main()
