"""Offline controls for dialect diagnostic validation."""

import copy
import json
import unittest
import measure


def wire(doc):
    return (json.dumps(doc) + "\n").encode()


class DialectEvidence(unittest.TestCase):
    def test_controls_and_targets(self):
        cases = list(measure.fixtures())
        self.assertEqual(len(cases), 4)
        for case in cases:
            if case["bad"]:
                self.assertIn(case["target"], case["ailang"])
                self.assertIn(case["target"], case["semaprax"])

    def test_ailang_rejects_missing_or_substituted_error(self):
        case = next(c for c in measure.fixtures() if c["bad"])
        doc = {
            "file": "probe.ail",
            "passed": False,
            "error_count": 1,
            "errors": [
                {
                    "code": "PAR_UNEXPECTED_TOKEN",
                    "message": "expected next token to be func, got IDENT instead in function",
                    "line": 2,
                }
            ],
        }
        measure.validate_ailang(1, wire(doc), b"", case)
        for changed in (
            {**doc, "error_count": 0, "errors": []},
            {**doc, "errors": [{"code": "ERROR", "message": "function"}]},
            {**doc, "errors": [{"code": "PAR_OTHER", "message": "other", "line": 1}]},
        ):
            with self.assertRaises(ValueError):
                measure.validate_ailang(1, wire(changed), b"", case)

    def test_semaprax_rejects_substitutions(self):
        case = next(c for c in measure.fixtures() if c["bad"])
        start = case["semaprax"].index(case["target"])
        row = {
            "code": "SPX-P104",
            "severity": "error",
            "path": "probe.spx",
            "location": {"start": start, "end": start + len(case["target"])},
            "help": "write a function",
        }
        measure.validate_spx(1, wire(row), b"", case)
        for field, value in (
            ("code", "SPX-P100"),
            ("help", None),
            ("location", {"start": 0, "end": 1}),
        ):
            changed = copy.deepcopy(row)
            changed[field] = value
            with self.assertRaises(ValueError):
                measure.validate_spx(1, wire(changed), b"", case)
