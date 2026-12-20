import unittest
import tempfile
from common import CheckedFailure
from pathlib import Path
from unittest.mock import patch

from module_pair import compare, sizes, verify


class ModulePair(unittest.TestCase):
    def test_sizes(self):
        rows = [
            {"rattle": {"bytes": a}, "module": {"bytes": b}}
            for a, b in [(1, 0), (1, 1), (1, 2)]
        ]
        self.assertEqual(
            sizes(rows, "rattle"),
            {"baseline": 3, "module": 3, "wins": 1, "ties": 1, "losses": 1},
        )

    def test_bad_inventory_before_execution(self):
        with (
            tempfile.TemporaryDirectory() as root,
            patch("module_pair.run_fixed") as run,
        ):
            with self.assertRaises(CheckedFailure):
                compare(
                    Path("/missing"),
                    Path("/missing"),
                    [],
                    Path(root),
                    check_branch=None,
                )
            run.assert_not_called()

    def test_wrong_schema(self):
        with self.assertRaises(CheckedFailure):
            verify({"schema": "wrong"}, {})

    def test_published_inventory(self):
        from module_report import published, review

        observed, launches = published()
        summary = review(observed, launches)
        self.assertEqual(len(observed["modules"]), 10)
        self.assertEqual(
            sum(len(d["axioms"]) for d in observed["branches"].values()), 49
        )
        for key in ("rattle", "release"):
            self.assertEqual(sum(summary[key]["case_rounds"].values()), 81)

    def test_branch_case_required(self):
        from module_report import published, review

        observed, launches = published()
        del observed["branches"]["multiplication"]["axioms"]["fallthrough"]
        with self.assertRaisesRegex(CheckedFailure, "axioms"):
            review(observed, launches)

    def test_reject_timing_relabel(self):
        from module_report import published, review

        observed, launches = published()
        launches["against_rattle"][0]["samples"][0][0] = "wrong"
        with self.assertRaisesRegex(CheckedFailure, "timed case drift"):
            review(observed, launches)

    def test_reject_image_replacement(self):
        from module_report import published, review

        observed, launches = published()
        row = observed["comparison"]["cases"][0]
        row["module"] = row["release"]
        with self.assertRaisesRegex(CheckedFailure, "binding drift"):
            review(observed, launches)

    def test_reject_swapped_baselines(self):
        from module_report import published, review

        observed, launches = published()
        launches["against_rattle"] = launches["against_release"]
        with self.assertRaisesRegex(CheckedFailure, "timing replay"):
            review(observed, launches)


if __name__ == "__main__":
    unittest.main()
