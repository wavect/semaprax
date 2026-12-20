"""Finite-cell oracle and hostile evidence controls for the conflict benchmark."""

import copy
import importlib.util
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location(
    "conflict_trial", HERE / "conflict_trial.py"
)
trial = importlib.util.module_from_spec(spec)
spec.loader.exec_module(trial)


class TrialTests(unittest.TestCase):
    def test_cells_and_minimal_choices(self):
        independent = trial.enumerate_sets("independent")
        self.assertEqual(
            independent["counts"], dict(satisfiable=18, conflicting=14, unsafe=0)
        )
        self.assertEqual(independent["conflicts"], [[1, 2], [3, 4]])
        self.assertEqual(independent["choices"], [[1, 3], [1, 4], [2, 3], [2, 4]])
        overlap = trial.enumerate_sets("overlap")
        self.assertEqual(overlap["conflicts"], [[1, 2], [2, 3]])
        self.assertEqual(overlap["choices"], [[2], [1, 3]])
        self.assertEqual(trial.enumerate_sets("feasible")["choices"], [])
        self.assertEqual(trial.expected_phase("division", [0]), "body")
        self.assertIsNone(trial.expected_phase("division", [1]))

    def test_sources_share_the_same_index_removal(self):
        v, s = trial.fixtures("independent", [1, 4])
        self.assertIn(b"requires(@Int.1 != 0)", v)
        self.assertIn(b"requires(@Int.0 == 0)", v)
        self.assertNotIn(b"requires(@Int.1 == 0)", v)
        self.assertNotIn(b"requires(@Int.0 != 0)", v)
        self.assertIn(b"requires x != 0", s)
        self.assertIn(b"requires y == 0", s)
        self.assertNotIn(b"requires x == 0", s)
        self.assertNotIn(b"requires y != 0", s)

    def test_model_must_hold_on_whole_remainder(self):
        trial.witness("independent", ["1", "0"], [1, 4])
        for bad in (
            ["42", "0"],
            ["1", "1"],
            ["1"],
            ["1", "00"],
            ["1", False],
            [str(1 << 63), "0"],
        ):
            with self.assertRaises(ValueError):
                trial.witness("independent", bad, [1, 4])

    def test_missing_choice_and_false_index(self):
        analysis = dict(
            status="explained",
            clauses=["a", "b"],
            conflicts=[[0, 1]],
            counts=dict(satisfiable=3, unsafe=0, conflicting=1),
            minimum_deletions=1,
            choices=[
                dict(
                    remove=[0],
                    arguments=["0"],
                    projection=dict(status="refuted", failure={"phase": "body"}),
                ),
                dict(
                    remove=[1],
                    arguments=["1"],
                    projection=dict(status="proved", failure=None),
                ),
            ],
        )
        self.assertEqual(len(trial.check_analysis("division", analysis)), 2)
        for key, value in [
            ("choices", analysis["choices"][1:]),
            ("conflicts", [[False, 1]]),
            ("minimum_deletions", True),
            ("clauses", ["a", "a"]),
        ]:
            with self.assertRaises(ValueError):
                trial.check_analysis("division", dict(analysis, **{key: value}))

    def test_projection_needs_refutation_replay(self):
        failure = dict(phase="body", index=0, reason="arithmetic", args=["0"])
        choice = dict(projection=dict(status="refuted", failure=failure))
        row = dict(
            id="probe.score",
            status="refuted",
            obligations=[
                dict(
                    status="refuted",
                    **failure,
                    replay=dict(
                        interpreter="version", trace="trace", status={"code": 1}
                    ),
                )
            ],
        )
        proof = dict(status="refuted", rows=[row])
        self.assertEqual(trial.compare_proof(proof, choice)["phase"], "body")
        for change in (
            dict(phase="ensures"),
            dict(replay={"interpreter": "", "trace": "", "status": {}}),
        ):
            bad = copy.deepcopy(proof)
            bad["rows"][0]["obligations"][0].update(change)
            with self.assertRaises(ValueError):
                trial.compare_proof(bad, choice)

    def test_stale_capture_refused(self):
        with tempfile.TemporaryDirectory() as d:
            old = Path(d) / "old.json"
            old.write_bytes(b"{}")
            with (
                patch.object(trial, "run", return_value={}),
                patch.object(
                    trial.sys,
                    "argv",
                    [
                        "conflict_trial",
                        "--scratch",
                        d,
                        "--compiler",
                        "/example",
                        "--verify",
                        str(old),
                    ],
                ),
            ):
                self.assertEqual(trial.main(), 2)
