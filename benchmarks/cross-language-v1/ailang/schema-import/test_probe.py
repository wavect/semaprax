"""Offline classifier regressions; no AILANG execution."""

import json
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import probe


def row(passed, errors, exit_code):
    return {
        "exit": exit_code,
        "stderr": "",
        "stdout": json.dumps(
            {
                "file": "probe.ail",
                "passed": passed,
                "error_count": len(errors),
                "errors": errors,
            }
        ),
    }


class ClassifierTests(unittest.TestCase):
    def test_available(self):
        self.assertEqual(probe.classify("std/json", row(True, [], 0)), "available")

    def test_exact_missing_module(self):
        error = {
            "file": "probe.ail",
            "code": "ERROR",
            "message": "module loading error: failed to load std/jsonschema: "
            "stdlib module not found: std/jsonschema\nstdlib root: embedded\n",
        }
        missing = row(False, [error], 1)
        self.assertEqual(probe.classify("std/jsonschema", missing), "missing_module")
        self.assertEqual(probe.classify("std/json", missing), "other_failure")
        self.assertEqual(
            probe.classify("std/jsonschema", row(False, [error, error], 1)),
            "other_failure",
        )

    def test_unrelated_or_malformed_failure(self):
        for result in (
            row(False, [{"code": "ERROR", "message": "parse error"}], 1),
            {"exit": 1, "stderr": "", "stdout": "not JSON"},
            {"exit": 0, "stderr": "warning", "stdout": "{}"},
            row(True, [], 1),
        ):
            self.assertEqual(probe.classify("std/jsonschema", result), "other_failure")


if __name__ == "__main__":
    unittest.main()
