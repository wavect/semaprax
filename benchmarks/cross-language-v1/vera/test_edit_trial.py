"""Negative controls for the local edit comparison, without running a compiler."""

import copy
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import edit_trial as trial


class TrialControls(unittest.TestCase):
    def test_move_changes_only_whitespace(self):
        for lang in ("vera", "semaprax"):
            cases = trial.fixtures(lang)
            self.assertEqual(cases["moved"][1:], cases["identity"])
            self.assertEqual(cases["moved_wrong"][1:], cases["wrong_body"])

    def test_capture_is_bound(self):
        doc = trial.m.decode((trial.HERE / "edit-local.json").read_bytes())
        self.assertEqual(
            doc["tools"]["files"]["driver"], trial.m.file_hash(Path(trial.__file__))
        )
        self.assertEqual(set(doc["edits"]), set(trial.EDITS))
        for lang, cases in doc["sources"].items():
            for name, data in trial.fixtures(lang).items():
                self.assertEqual(cases[name]["sha256"], trial.m.k.sha256(data))
        for name, (before, after) in trial.EDITS.items():
            row = doc["edits"][name]
            self.assertEqual((row["before"], row["after"]), (before, after))
            for field, key in [("vera", "vera"), ("semaprax", "compact")]:
                self.assertEqual(
                    row["costs"][key]["sha256"],
                    trial.m.k.sha256(trial.wire(row[field])),
                )
            self.assertEqual(row["costs"]["full"]["sha256"], row["semaprax"]["full"])
        for form, totals in doc["totals"].items():
            for unit, value in totals.items():
                self.assertEqual(
                    value, sum(x["costs"][form][unit] for x in doc["edits"].values())
                )

    def test_a_missing_proof_cannot_be_a_clean_edit(self):
        vera = {
            "ok": True,
            "proof_delta": {
                "proof_regressions": [],
                "unchanged": 2,
                "newly_discharged": [],
                "newly_undischarged": [],
                "timed_out": [],
            },
        }
        doc = dict(
            schema="semaprax.edit-preview.v1",
            authority="none",
            profile="body",
            status="clear",
            before=dict(status="proved"),
            after=dict(status="proved"),
            contracts=dict(status="compatible"),
            delta=dict(
                counts=dict(lost=0, recovered=0, removed=0, added=0, unchanged=2),
                changes=[],
            ),
        )
        raw = trial.wire(doc)
        short = dict(
            schema="semaprax.compact-edit-preview.v1",
            full=trial.m.k.sha256(raw),
            status="clear",
            proofs=["proved", "proved"],
            contracts="compatible",
            counts=dict(unchanged=2),
        )
        trial.validate_pair("unchanged", vera, raw, trial.wire(short))
        for change in (
            dict(full="tampered"),
            dict(counts={"lost": 1}),
            dict(status="refuted"),
        ):
            with self.assertRaises(ValueError):
                trial.validate_pair("unchanged", vera, raw, trial.wire(short | change))
        wrong = copy.deepcopy(vera)
        wrong["proof_delta"]["proof_regressions"].append({})
        with self.assertRaises(ValueError):
            trial.validate_pair("unchanged", wrong, raw, trial.wire(short))
