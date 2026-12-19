"""Spec-level task checks and per-arm qualification refusals."""
from __future__ import annotations

import copy
import unittest

from rattle.tests._support import fixture
from rattle.common import EvidenceError, FIXTURE_LABEL
from rattle.qualify import qualify
from rattle.tasks import load_tasks, spec_check

CLASSIFIER = "bounded-scalar-classifier-v1"
REPAIR = "off-by-one-repair-v1"
OPTIMIZE = "pure-helper-optimize-v1"


def _task(tid):
    doc, _ = load_tasks()
    return copy.deepcopy(next(t for t in doc["tasks"] if t["id"] == tid))


def _status(report, tid):
    return next(t for t in report["tasks"] if t["id"] == tid)


class SpecTests(unittest.TestCase):
    def test_three_paired_tasks_are_self_consistent(self):
        killed = {CLASSIFIER: {"class1-upper-exclusive": 3, "zero-as-negative": 2, "top-band-exclusive": 7},
                  REPAIR: {"seeded-defect-exclusive-bound": 1, "extra-iteration": 0},
                  OPTIMIZE: {"closed-form-div3": 1, "shifted-index": 0}}
        for tid, expected in killed.items():
            self.assertEqual(spec_check(_task(tid))["mutants_killed_by_case"], expected)
        self.assertTrue(spec_check(_task(OPTIMIZE))["reference_check_exhaustive"])
        self.assertFalse(spec_check(_task(REPAIR))["reference_check_exhaustive"])

    def test_changed_oracle_value_is_a_task_defect(self):
        task = _task(REPAIR)
        task["hidden_cases"][4]["expect"] = 50004999
        with self.assertRaisesRegex(EvidenceError, "hidden_case_disagrees_with_reference"):
            spec_check(task)

    def test_omitting_the_killing_case_lets_a_mutant_survive(self):
        task = _task(CLASSIFIER)
        task["hidden_cases"] = [c for c in task["hidden_cases"] if c["args"] != [9]]
        with self.assertRaisesRegex(EvidenceError, "seeded_mutant_survives_hidden_cases"):
            spec_check(task)

    def test_domain_bounds_must_be_hidden_cases(self):
        task = _task(OPTIMIZE)
        task["hidden_cases"] = [c for c in task["hidden_cases"] if c != {"fn": "sum_squares", "args": [1000], "expect": 333833500}]
        with self.assertRaisesRegex(EvidenceError, "domain_bound_not_hidden_case"):
            spec_check(task)

    def test_mutant_inventory_is_frozen(self):
        task = _task(OPTIMIZE)
        task["seeded_mutants"] = ["closed-form-div3"]
        with self.assertRaisesRegex(EvidenceError, "mutant_inventory_mismatch"):
            spec_check(task)


class QualificationTests(unittest.TestCase):
    def setUp(self):
        self.evidence, self.digest = fixture("qualification.fixture.json")

    def run_q(self):
        return qualify(self.evidence, self.digest)

    def arm(self, tid, arm):
        return self.evidence["arms"][tid][arm]

    def test_fixture_qualifies_but_is_labelled_and_not_scorable(self):
        report = self.run_q()
        self.assertEqual([t["status"] for t in report["tasks"]], ["qualified"] * 3)
        self.assertEqual(report["evidence_label"], FIXTURE_LABEL)
        self.assertTrue(report["all_tasks_qualified"])
        self.assertFalse(report["scoring_admitted"])
        self.assertEqual(report["inputs"]["evidence_sha256"], self.digest)

    def test_no_evidence_makes_every_lane_unavailable(self):
        report = qualify(None)
        self.assertEqual({a: l["reasons"] for a, l in report["lanes"].items()},
                         {"semaprax": ["no_environment_receipt"], "rattle": ["no_environment_receipt"]})
        self.assertEqual({t["status"] for t in report["tasks"]}, {"unavailable"})
        self.assertFalse(report["all_tasks_qualified"])

    def test_rattle_development_check_alone_cannot_qualify(self):
        self.arm(CLASSIFIER, "rattle")["steps"]["full_verification"] = "not_run"
        verdict = _status(self.run_q(), CLASSIFIER)
        self.assertEqual(verdict["status"], "unqualified")
        self.assertIn("development_check_only", verdict["arms"]["rattle"]["reasons"])
        self.assertIn("full_verification:not_run", verdict["arms"]["rattle"]["reasons"])

    def test_missing_step_is_not_run_not_pass(self):
        del self.arm(REPAIR, "semaprax")["steps"]["independent_acceptance"]
        verdict = _status(self.run_q(), REPAIR)
        self.assertIn("independent_acceptance:not_run", verdict["arms"]["semaprax"]["reasons"])

    def test_different_property_meaning_refuses_comparison(self):
        self.arm(REPAIR, "rattle")["property_meanings"]["closed-form"]["numeric"] = "wrapping u32"
        verdict = _status(self.run_q(), REPAIR)
        self.assertEqual(verdict["status"], "refused")
        self.assertEqual(verdict["refused_properties"], ["closed-form"])

    def test_missing_property_meaning_refuses_comparison(self):
        del self.arm(OPTIMIZE, "semaprax")["property_meanings"]["caller-delta"]
        self.assertEqual(_status(self.run_q(), OPTIMIZE)["status"], "refused")

    def test_seeded_mutant_must_fail_in_each_arm(self):
        self.arm(OPTIMIZE, "semaprax")["mutants"]["shifted-index"] = "accepted"
        del self.arm(OPTIMIZE, "rattle")["mutants"]["closed-form-div3"]
        verdict = _status(self.run_q(), OPTIMIZE)
        self.assertIn("mutant_accepted:shifted-index", verdict["arms"]["semaprax"]["reasons"])
        self.assertIn("mutant_not_run:closed-form-div3", verdict["arms"]["rattle"]["reasons"])

    def test_omitted_hidden_case_fails(self):
        self.arm(CLASSIFIER, "semaprax")["hidden_cases"] = {"passed": 8, "total": 8}
        self.assertIn("omitted_case", _status(self.run_q(), CLASSIFIER)["arms"]["semaprax"]["reasons"])

    def test_columns_are_separate_and_unknown_does_not_pass(self):
        self.arm(CLASSIFIER, "rattle")["columns"]["artifact_assurance"] = "unknown"
        arm = _status(self.run_q(), CLASSIFIER)["arms"]["rattle"]
        self.assertEqual(arm["columns"], {"common_properties": "pass", "artifact_assurance": "unknown"})
        self.assertEqual(arm["status"], "unqualified")

    def test_missing_reference_solution(self):
        del self.arm(REPAIR, "rattle")["reference_sha256"]
        self.assertIn("missing_reference_solution",
                      _status(self.run_q(), REPAIR)["arms"]["rattle"]["reasons"])

    def test_network_or_credentials_make_both_lanes_unavailable(self):
        self.evidence["environment"]["network_during_evaluation"] = "enabled"
        self.evidence["environment"]["credentials_present"] = True
        report = self.run_q()
        for lane in report["lanes"].values():
            self.assertIn("network_not_disabled", lane["reasons"])
            self.assertIn("credentials_not_excluded", lane["reasons"])
        self.assertEqual({t["status"] for t in report["tasks"]}, {"unavailable"})

    def test_failed_rattle_prerequisite_records_unavailable_lane(self):
        self.evidence["environment"]["prerequisites"]["rattle"] = "proof tool missing"
        report = self.run_q()
        self.assertEqual(report["lanes"]["semaprax"]["status"], "available")
        self.assertEqual(report["lanes"]["rattle"]["reasons"], ["prerequisites:proof tool missing"])
        self.assertEqual({t["status"] for t in report["tasks"]}, {"unavailable"})

    def test_pins_hardware_and_cache_isolation(self):
        env = self.evidence["environment"]
        env["rattle_commit"] = "0" * 40
        env["worker"]["arch"] = "aarch64"
        env["caches"]["rattle"] = "/fixture/cache/semaprax/nested"
        del env["commands"]["rattle"]["full_verification"]
        reasons = self.run_q()["lanes"]["rattle"]["reasons"]
        for r in ("rattle_commit_unpinned", "worker_not_x86_64", "caches_not_isolated",
                  "command_unrecorded:full_verification"):
            self.assertIn(r, reasons)

    def test_unknown_task_in_evidence_is_rejected(self):
        self.evidence["arms"]["invented-task"] = {}
        with self.assertRaisesRegex(EvidenceError, "unknown_task"):
            self.run_q()

    def test_report_is_deterministic(self):
        self.assertEqual(self.run_q(), self.run_q())


if __name__ == "__main__":
    unittest.main()
