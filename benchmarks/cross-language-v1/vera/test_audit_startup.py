"""Negative controls for the archived comparison across reports."""

import unittest
import audit_startup as study


class Archive(unittest.TestCase):
    def test_archived_evidence(self):
        study.audit(study.captures())

    def test_historical_pair_cannot_authorize_new_reports(self):
        data = study.captures()
        data["session"]["cases"]["distinct"]["reports"][0] = "sha256:" + "a" * 64
        with self.assertRaisesRegex(ValueError, "wrong historical"):
            study.cost.audit(data["session"], data["cli"], archive_xiv=True)

    def test_reject_mixed_evidence(self):
        for path, replacement, reason in [
            (("native", "tools", "compiler"), "other", "native compiler"),
            (
                ("phases", "optimized", "build", "inputs", "fixture"),
                "other",
                "build source",
            ),
            (
                ("phases", "optimized", "build", "binaries", "cli"),
                "other",
                "measured CLI",
            ),
            (("phases", "development", "runs", 1, "samples"), [], "probe sample"),
            (("native", "cases", 5, "native", "exit"), 0, "native outcome"),
            (("native", "cases", 0, "linked_transfer", "frame_words"), [], "coverage"),
            (("cost", "cases", "distinct", "pairs"), [], "summary drift"),
        ]:
            with self.subTest(path=path):
                data = study.captures()
                row = data
                for key in path[:-1]:
                    row = row[key]
                row[path[-1]] = replacement
                with self.assertRaisesRegex(ValueError, reason):
                    study.audit(data)
