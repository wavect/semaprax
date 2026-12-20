import copy
import importlib.util
import json
from pathlib import Path
import unittest
from unittest.mock import patch

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location(
    "premise_trial", HERE / "premise_trial.py"
)
trial = importlib.util.module_from_spec(spec)
spec.loader.exec_module(trial)


def wire(doc):
    return json.dumps(doc).encode()


class PremiseTrialTest(unittest.TestCase):
    def vera(self):
        return {
            "ok": False,
            "diagnostics": [
                {
                    "severity": "error",
                    "error_code": "E538",
                    "location": {"file": "probe.vera", "line": 2, "column": 3},
                    "source_line": "  requires(@Int.0 != 42)",
                }
            ],
            "warnings": [],
            "verification": {
                "tier1_verified": 0,
                "tier3_runtime": 0,
                "total": 0,
                "assumptions": 0,
                "timeout_ms": 10000,
            },
            "obligations": [],
        }

    def spx(self):
        return {
            "schema": "semaprax.contradiction.v1",
            "root": "probe.score",
            "authority": "none",
            "explanation": {
                "status": "explained",
                "core": [{"index": 1, "id": "a"}, {"index": 2, "id": "b"}],
                "necessity": [
                    {"index": 1, "id": "a", "arguments": ["2"]},
                    {"index": 2, "id": "b", "arguments": ["6"]},
                ],
            },
        }

    def test_vera_site_and_hostile_location(self):
        clauses = trial.CASES["irrelevant_first"]
        doc = self.vera()
        result = trial.vera_result(wire(doc), 1, clauses, "irrelevant_first")
        self.assertEqual(result["premise_index"], 0)
        for field, value in [
            ("line", 7),
            ("line", True),
            ("column", 4),
            ("file", "other"),
        ]:
            bad = copy.deepcopy(doc)
            bad["diagnostics"][0]["location"][field] = value
            with self.assertRaises(ValueError):
                trial.vera_result(wire(bad), 1, clauses, "irrelevant_first")

    def test_necessity_models_are_independently_checked(self):
        doc = self.spx()
        clauses = trial.CASES["irrelevant_first"]
        self.assertEqual(
            trial.spx_result(wire(doc), 0, clauses, "irrelevant_first")["status"],
            "explained",
        )
        for arg in ("6", "not-int", "9223372036854775808"):
            bad = copy.deepcopy(doc)
            bad["explanation"]["necessity"][0]["arguments"] = [arg]
            with self.assertRaises(ValueError):
                trial.spx_result(wire(bad), 0, clauses, "irrelevant_first")
        bad = copy.deepcopy(doc)
        bad["explanation"]["core"][0]["index"] = 0
        with self.assertRaises(ValueError):
            trial.spx_result(wire(bad), 0, clauses, "irrelevant_first")

    def test_verify_rejects_stale_without_output(self):
        with (
            patch.object(trial, "run", return_value={"ok": True}),
            patch.object(
                trial.sys,
                "argv",
                [
                    "trial",
                    "--compiler",
                    "/compiler",
                    "--scratch",
                    "/scratch",
                    "--verify",
                    "/missing",
                ],
            ),
        ):
            self.assertEqual(trial.main(), 2)


if __name__ == "__main__":
    unittest.main()
