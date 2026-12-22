"""Check all pinned 2020-12 cases and fail closed on partial evidence."""

import json
from pathlib import Path
import sys
import unittest

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import annotations as sample  # noqa: E402


class AnnotationSuite(unittest.TestCase):
    def test_inventory_and_capture(self):
        rows = list(sample.groups())
        self.assertEqual(len(rows), 75)
        tests = [t for _, group in rows for t in group["tests"]]
        self.assertEqual((len(tests), sum(t["valid"] for t in tests)), (205, 112))
        report = sample.check((HERE / "local-annotations.json").read_bytes())
        self.assertEqual(report["counts"]["matched"], 205)
        self.assertEqual(report["counts"]["refused"], 0)

    def test_refuse_nonvalidation_or_altered_code(self):
        for code in (1, 2, True, 99, -1):
            report = json.loads((HERE / "local-annotations.json").read_bytes())
            report["groups"]["unevaluatedItems/0"]["codes"][0] = code
            with self.assertRaises(ValueError):
                sample.check(sample.suite.encode(report))

    def test_missing_result(self):
        report = json.loads((HERE / "local-annotations.json").read_bytes())
        report["groups"]["unevaluatedProperties/0"]["codes"].pop()
        with self.assertRaises(ValueError):
            sample.check(sample.suite.encode(report))


if __name__ == "__main__":
    unittest.main()
