"""Latency distributions, sequence controls and the external timer."""
from __future__ import annotations

import os
import sys
import tempfile
import unittest

from rattle.tests._support import fixture
from rattle.common import FIXTURE_LABEL, EvidenceError
from rattle.latency import nearest_rank, resolve_sequence, summarize, timed_run


def _cell(report, route, project):
    return next(c for c in report["cells"] if c["route"] == route and c["project"] == project)


class SummaryTests(unittest.TestCase):
    def setUp(self):
        self.doc, self.digest = fixture("latency.fixture.json")

    def test_fixture_summary(self):
        report = summarize(self.doc, self.digest)
        self.assertEqual(report["evidence_label"], FIXTURE_LABEL)
        warm = _cell(report, "retained_service", "tiny-scalar")["components"]
        diag = warm["first_useful_diagnostic"]
        self.assertEqual((diag["n"], diag["p50_us"], diag["p95_us"], diag["status"]), (30, 54000, 68000, "ok"))
        self.assertEqual(diag["goal_100ms_met"], "30/30")
        self.assertEqual(diag["regression_budget_us"], 101358)
        self.assertEqual(warm["complete_policy_decision"]["goal_100ms_met"], "0/30")

    def test_small_warm_cells_are_insufficient(self):
        cell = _cell(summarize(self.doc), "selected_law_daemon", "many-caller")
        self.assertEqual({c["status"] for c in cell["components"].values()}, {"insufficient_samples"})
        self.assertNotIn("regression_budget_us", cell["components"]["first_useful_diagnostic"])
        self.assertEqual(cell["peak_rss_kib_max"], "unknown")

    def test_cold_timeouts_stay_in_denominators(self):
        cell = _cell(summarize(self.doc), "cold_cli", "tiny-scalar")
        self.assertEqual(cell["timeouts"], 1)
        diag = cell["components"]["first_useful_diagnostic"]
        self.assertEqual((diag["n"], diag["n_unknown"], diag["goal_100ms_met"]), (3, 1, "0/3"))
        self.assertIn("initialization", cell["components"])

    def test_unsupported_cell_is_explicit(self):
        cell = _cell(summarize(self.doc), "selected_law_daemon", "multi-file-app")
        self.assertEqual(cell["status"], "unsupported")

    def test_single_ranked_bottleneck_within_one_host(self):
        b = summarize(self.doc)["bottleneck"]
        self.assertEqual((b["host_id"], b["route"], b["stage"], b["median_us"]),
                         ("fixture-host", "retained_service",
                          "selected_goal_disposition->complete_policy_decision", 60000))

    def test_rapid_second_edit_drops_stale_result_that_arrived_first(self):
        seqs = {s["id"]: s for s in summarize(self.doc)["sequences"]}
        rapid = seqs["rapid-second-edit"]
        self.assertEqual(rapid["dropped_stale"], [{"generation": 1, "t_us": 20000}])
        self.assertEqual(rapid["final"]["output_sha256"], "gen2-out")
        self.assertTrue(rapid["publishable"])
        self.assertEqual(rapid["verdict"], "consistent")

    def test_selected_pass_with_required_failure_is_not_publishable(self):
        seq = {s["id"]: s for s in summarize(self.doc)["sequences"]}["selected-pass-required-fail"]
        self.assertFalse(seq["publishable"])

    def test_only_stale_result_means_no_current_result(self):
        seq = self.doc["sequences"][0]
        seq["events"] = seq["events"][:3]
        out = resolve_sequence(seq)
        self.assertEqual((out["verdict"], out["publishable"], out["final"]), ("no_current_result", False, None))

    def test_fresh_process_mismatch_and_absence(self):
        seq = self.doc["sequences"][0]
        seq["fresh_process"]["diagnostics_sha256"] = "different"
        self.assertEqual(resolve_sequence(seq)["verdict"], "fresh_process_mismatch")
        self.assertFalse(resolve_sequence(seq)["publishable"])
        del seq["fresh_process"]
        self.assertFalse(resolve_sequence(seq)["publishable"])
        self.assertEqual(resolve_sequence(seq)["verdict"], "fresh_process_missing")
        self.assertFalse(summarize(self.doc)["all_sequences_consistent"])

    def test_malformed_inputs_are_refused(self):
        self.doc["cells"][3]["samples"] = [{"milestones_us": {}}]
        with self.assertRaisesRegex(EvidenceError, "unsupported_cell_without_reason_or_with_samples"):
            summarize(self.doc)
        doc, _ = fixture("latency.fixture.json")
        doc["cells"].append(dict(doc["cells"][0]))
        with self.assertRaisesRegex(EvidenceError, "duplicate_cell"):
            summarize(doc)
        doc, _ = fixture("latency.fixture.json")
        doc["sequences"][0]["events"][2]["generation"] = 7
        with self.assertRaisesRegex(EvidenceError, "result_before_edit"):
            summarize(doc)

    def test_nearest_rank(self):
        self.assertEqual(nearest_rank([1], 95), 1)
        self.assertEqual(nearest_rank(list(range(1, 101)), 95), 95)
        self.assertEqual(nearest_rank(list(range(1, 21)), 50), 10)


@unittest.skipUnless(hasattr(os, "wait4"), "os.wait4 unavailable")
class TimerTests(unittest.TestCase):
    """Spawns only the running Python interpreter; no SEMAPRAX or Rattle tool."""

    def test_milestones_are_ordered_on_the_monotonic_clock(self):
        script = ("import time; print('diag: E001', flush=True); time.sleep(0.05); "
                  "print('policy: complete', flush=True)")
        with tempfile.TemporaryDirectory() as d:
            s = timed_run([sys.executable, "-I", "-c", script], cwd=d, env={}, timeout_s=30,
                          milestones={"first_useful_diagnostic": r"^diag:",
                                      "complete_policy_decision": r"policy: complete",
                                      "executable_available": r"never printed"})
        m = s["milestones_us"]
        self.assertEqual((s["exit_code"], s["timed_out"]), (0, False))
        self.assertLessEqual(m["first_useful_diagnostic"] + 40000, m["complete_policy_decision"])
        self.assertLessEqual(m["complete_policy_decision"], s["elapsed_us"])
        self.assertIsNone(m["executable_available"])
        self.assertGreater(s["peak_rss_kib"], 0)

    def test_timeout_is_recorded_not_scored(self):
        with tempfile.TemporaryDirectory() as d:
            s = timed_run([sys.executable, "-I", "-c", "import time; time.sleep(30)"], cwd=d, env={},
                          timeout_s=0.2, milestones={"first_useful_diagnostic": "x"})
        self.assertTrue(s["timed_out"])
        self.assertIsNone(s["exit_code"])
        self.assertIsNone(s["milestones_us"]["first_useful_diagnostic"])

    def test_capabilities_must_be_explicit(self):
        with self.assertRaisesRegex(EvidenceError, "argv0_not_absolute"):
            timed_run(["python3"], cwd="/", env={}, timeout_s=1, milestones={})
        with self.assertRaisesRegex(EvidenceError, "env_not_explicit"):
            timed_run([sys.executable], cwd="/", env=None, timeout_s=1, milestones={})
        with self.assertRaisesRegex(EvidenceError, "unknown_milestone"):
            timed_run([sys.executable], cwd="/", env={}, timeout_s=1, milestones={"binary": "x"})


if __name__ == "__main__":
    unittest.main()
