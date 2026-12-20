"""Controls for incomplete samples, sparse overlap and malformed sequences."""

import copy
import unittest

from rattle.common import EvidenceError
from rattle.latency import MIN_WARM_SAMPLES, _component_stats, resolve_sequence, summarize
from rattle.tests._support import fixture


class EvidenceTests(unittest.TestCase):
    def setUp(self):
        self.doc, _ = fixture("latency.fixture.json")

    def test_warm_boundary_and_exact_budget(self):
        result = _component_stats(list(range(29)), "warm")
        self.assertEqual(result["status"], "insufficient_samples")
        self.assertNotIn("p95_us", result)
        self.assertNotIn("regression_budget_us", result)
        result = _component_stats(list(range(30)), "warm")
        self.assertEqual(result["p95_us"], 28)
        self.assertEqual(result["regression_budget_us"], 61)
        result = _component_stats([0] * 15 + [10**18] * 15, "warm")
        self.assertEqual(result["regression_budget_us"], 3223900000000000000)

    def test_timeout_and_incomplete_never_score(self):
        cell = self.doc["cells"][0]
        cell["warmth"] = "warm"
        cell["samples"] = [
            {"milestones_us": {"first_useful_diagnostic": 1}, "timed_out": True},
            {"milestones_us": {"first_useful_diagnostic": 1}, "streams_complete": False},
        ]
        report = summarize(self.doc)
        matched = next(
            c
            for c in report["cells"]
            if all(c[k] == cell[k] for k in ("route", "project", "edit", "warmth"))
        )
        comp = matched["components"]["first_useful_diagnostic"]
        self.assertEqual(comp["status"], "no_observation")
        self.assertEqual(comp["n_unknown"], 2)
        self.assertNotIn("p95_us", comp)

    def test_sparse_stage_overlap_cannot_win(self):
        self.doc["cells"] = [
            {
                "route": "cold_cli",
                "project": "tiny-scalar",
                "edit": "comment_only",
                "warmth": "warm",
                "status": "measured",
                "samples": [],
            }
        ]
        samples = self.doc["cells"][0]["samples"]
        samples.extend({"milestones_us": {"selected_goal_disposition": 1}} for _ in range(29))
        samples.extend({"milestones_us": {"complete_policy_decision": 999999}} for _ in range(29))
        samples.append(
            {"milestones_us": {"selected_goal_disposition": 1, "complete_policy_decision": 999999}}
        )
        report = summarize(self.doc)
        stage = report["cells"][0]["stages"]["selected_goal_disposition->complete_policy_decision"]
        self.assertEqual(stage["n"], 1)
        self.assertIsNone(report["bottleneck"])
        samples.extend(
            {"milestones_us": {"selected_goal_disposition": 1, "complete_policy_decision": 999999}}
            for _ in range(MIN_WARM_SAMPLES - 1)
        )
        self.assertEqual(
            summarize(self.doc)["bottleneck"]["stage"],
            "selected_goal_disposition->complete_policy_decision",
        )

    def test_invalid_sequences_fail_closed(self):
        seq = self.doc["sequences"][0]
        for change in (
            lambda s: s.update(id=""),
            lambda s: s["events"][0].update(generation=True),
            lambda s: s["events"][0].update(t_us=-1),
            lambda s: s["events"][-1].update(required_laws="law-a"),
            lambda s: s["events"][-1].update(required_laws=["law-a", "law-a"]),
            lambda s: s["events"][-1].update(laws={"law-a": True}),
            lambda s: s["events"][-1].update(laws={"law-a": "bogus"}),
            lambda s: s["events"].append(copy.deepcopy(s["events"][-1])),
        ):
            edited = copy.deepcopy(seq)
            change(edited)
            with self.subTest(edited=edited), self.assertRaises(EvidenceError):
                resolve_sequence(edited)
        self.doc["sequences"] = []
        self.assertFalse(summarize(self.doc)["all_sequences_consistent"])

    def test_real_reports_cannot_relabel_placeholder_digests(self):
        self.doc["evidence_class"] = "real"
        with self.assertRaisesRegex(EvidenceError, "bad_result_digest"):
            summarize(self.doc)
        for seq in self.doc["sequences"]:
            for key in ("output_sha256", "diagnostics_sha256"):
                seq["fresh_process"][key] = seq["events"][-1][key] = "a" * 64
        self.assertTrue(summarize(self.doc)["sequences"][0]["publishable"])

    def test_malformed_samples_fail(self):
        self.doc["cells"][0]["samples"][0]["milestones_us"]["first_useful_diagnostic"] = True
        with self.assertRaises(EvidenceError):
            summarize(self.doc)


if __name__ == "__main__":
    unittest.main()
