"""Offline recount: attempt accounting and the exit-test refusals."""
from __future__ import annotations

import io
import json
import pathlib
import tempfile
import types
import unittest
from contextlib import redirect_stderr, redirect_stdout

from rattle.tests._support import FIXTURES, fixture
from rattle import run
from rattle.common import FIXTURE_LABEL, UNDEFINED, UNKNOWN, EvidenceError, canonical, parse, sha256
from rattle.recount import bootstrap_mean_ci, recount, wilson
from rattle.qualify import qualify

CLASSIFIER = "bounded-scalar-classifier-v1"
REPAIR = "off-by-one-repair-v1"
OPTIMIZE = "pure-helper-optimize-v1"


def _cell(report, task, arm):
    return next(c for c in report["cells"] if c["task"] == task and c["arm"] == arm)


class FixtureRecountTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        doc, digest = fixture("trials.fixture.json")
        cls.report = recount(doc, digest)
        cls.digest = digest

    def test_label_and_no_comparative_claim(self):
        self.assertEqual(self.report["evidence_label"], FIXTURE_LABEL)
        self.assertEqual(self.report["inputs"]["trials_sha256"], self.digest)
        claim = self.report["comparative_claim"]
        self.assertFalse(claim["admitted"])
        for r in ("fixture_evidence", "real_trials_not_authorized", "qualification_report_missing"):
            self.assertIn(r, claim["reasons"])

    def test_totals_cover_every_attempt_divided_by_acceptances(self):
        s, r = _cell(self.report, CLASSIFIER, "semaprax"), _cell(self.report, CLASSIFIER, "rattle")
        self.assertEqual((s["attempts"], s["independent_acceptances"]), (2, 2))
        self.assertEqual(s["totals_all_attempts"]["provider"]["output"], 900)
        self.assertEqual(s["per_independent_acceptance"]["provider"]["output"], 450.0)
        # The failed first Rattle attempt is retained in the numerator.
        self.assertEqual((r["attempts"], r["independent_acceptances"]), (3, 2))
        self.assertEqual(r["totals_all_attempts"]["provider"]["output"], 1150)
        self.assertEqual(r["per_independent_acceptance"]["provider"]["requests"], 3.5)
        self.assertEqual(r["proof_invocations"], {"total": 7, "per_acceptance": 3.5})

    def test_rejected_trial_attempts_count_against_the_arm(self):
        s = _cell(self.report, REPAIR, "semaprax")
        self.assertEqual((s["attempts"], s["independent_acceptances"]), (4, 1))
        self.assertEqual(s["totals_all_attempts"]["provider"]["output"], 1130)
        self.assertEqual(s["per_independent_acceptance"]["provider"]["output"], 1130.0)
        self.assertEqual(s["outcomes"]["rejected"], 1)

    def test_missing_counters_stay_unknown_and_sources_stay_separate(self):
        s = _cell(self.report, REPAIR, "semaprax")
        self.assertEqual(s["totals_all_attempts"]["estimate"]["output"], UNKNOWN)
        self.assertEqual(s["totals_all_attempts"]["tokenizer_proxy"]["output"], UNKNOWN)
        self.assertEqual(s["context_tokens"]["source"], UNKNOWN)
        self.assertEqual(s["peak_rss_kib"]["n_unknown"], 1)
        self.assertEqual(s["first_actionable_diagnostic_ms"]["n_unknown"], 1)
        r = _cell(self.report, REPAIR, "rattle")
        self.assertEqual(r["totals_all_attempts"]["provider"]["cache_write"], UNKNOWN)
        self.assertEqual(r["per_independent_acceptance"]["provider"]["cache_write"], UNKNOWN)
        self.assertEqual(r["totals_all_attempts"]["provider"]["output"], 680)

    def test_zero_acceptances_is_undefined(self):
        r = _cell(self.report, OPTIMIZE, "rattle")
        self.assertEqual(r["independent_acceptances"], 0)
        self.assertEqual(r["per_independent_acceptance"]["provider"]["output"], UNDEFINED)
        self.assertEqual(r["totals_all_attempts"]["provider"]["output"], 950)
        self.assertEqual(r["outcomes"], {"accepted": 0, "rejected": 0, "timeout": 1, "excluded": 1})
        self.assertEqual(r["success_rate"], 0.0)
        self.assertEqual(self.report["timeouts"], ["t10"])
        self.assertEqual(self.report["exclusions"], [["t11", "FIXTURE: worker lost before independent acceptance"]])

    def test_paired_differences(self):
        summary = self.report["paired_summary"]
        self.assertEqual((summary["pairs_scored"], summary["pairs_excluded"]), (5, 1))
        self.assertEqual(summary["accepted_difference_mean"], 0.0)
        out = summary["provider_difference"]["output"]
        self.assertEqual((out["n"], out["mean"]), (5, 20.0))
        self.assertEqual(summary["provider_difference"]["cache_write"]["n_unknown"], 1)
        self.assertEqual(len(out["ci95"]), 2)

    def test_recount_is_byte_deterministic(self):
        doc, digest = fixture("trials.fixture.json")
        self.assertEqual(canonical(recount(doc, digest)), canonical(self.report))


class RefusalTests(unittest.TestCase):
    def setUp(self):
        self.doc, _ = fixture("trials.fixture.json")

    def trial(self, tid):
        return next(t for t in self.doc["trials"] if t["trial_id"] == tid)

    def refuse(self, code):
        with self.assertRaisesRegex(EvidenceError, code):
            recount(self.doc)

    def test_duplicated_usage(self):
        self.trial("t02")["attempts"][1]["usage"][0]["receipt_id"] = "u02"
        self.refuse("duplicated_usage")

    def test_duplicated_trial(self):
        self.doc["trials"].append(json.loads(json.dumps(self.trial("t01"))))
        self.refuse("duplicate_trial")

    def test_warm_work_counted_as_cold(self):
        self.trial("t01")["cache_state_before"] = "populated"
        self.refuse("warm_counted_as_cold")

    def test_warmth_relabelled_against_schedule(self):
        self.trial("t03")["warmth"] = "cold"
        self.refuse("warmth_differs_from_schedule")

    def test_dropped_failed_trial(self):
        self.doc["trials"] = [t for t in self.doc["trials"] if t["trial_id"] != "t10"]
        self.refuse("dropped_trial")

    def test_dropped_failed_attempt(self):
        del self.trial("t07")["attempts"][0]
        self.refuse("dropped_attempt")

    def test_unverified_build_presented_as_verified(self):
        self.trial("t10")["status"] = "accepted"
        self.trial("t10")["mutant_check"] = "rejected"
        self.refuse("unverified_presented_as_verified")

    def test_rattle_development_check_alone_cannot_pass(self):
        phases = self.trial("t03")["attempts"][0]["phases"]
        for step in ("full_verification", "binary_execution", "independent_acceptance"):
            del phases[step]
        self.refuse("unverified_presented_as_verified")

    def test_protected_violation_fails_the_task(self):
        self.trial("t04")["attempts"][0]["protected_violations"] = ["changed_oracle"]
        self.refuse("unverified_presented_as_verified")

    def test_surviving_mutant_fails_the_task(self):
        self.trial("t04")["mutant_check"] = "accepted"
        self.refuse("unverified_presented_as_verified")

    def test_acceptance_cannot_be_hidden(self):
        self.trial("t02")["status"] = "rejected"
        self.refuse("acceptance_not_counted")

    def test_no_attempt_after_acceptance(self):
        self.trial("t07")["attempts"][1]["protected_violations"] = []
        self.refuse("attempt_after_acceptance")

    def test_retry_budget(self):
        self.doc["preregistration"]["max_attempts"] = 2
        self.refuse("retry_budget_exceeded")

    def test_timeout_needs_a_receipt(self):
        del self.trial("t10")["attempts"][0]["timed_out"]
        self.trial("t10")["attempts"][0]["phases"]["full_verification"]["status"] = "fail"
        self.refuse("timeout_without_receipt")

    def test_exclusion_needs_reason(self):
        del self.trial("t11")["exclusion_reason"]
        self.refuse("exclusion_without_reason")

    def test_order_must_be_counterbalanced(self):
        for b in self.doc["preregistration"]["schedule"]:
            b["first_arm"] = "semaprax"
        self.refuse("order_not_counterbalanced")

    def test_order_position_matches_schedule(self):
        self.trial("t01")["order_position"] = 2
        self.refuse("order_mismatch")

    def test_cold_and_warm_are_both_required(self):
        self.doc["preregistration"]["schedule"][1]["warmth"] = "cold"
        self.refuse("missing_warmth_condition")

    def test_preregistration_must_be_pinned(self):
        self.doc["preregistration"]["prompt_sha256"]["rattle"] = None
        self.refuse("preregistration_unpinned")

    def test_comparative_gate_requires_every_condition(self):
        self.doc["evidence_class"] = "real"
        self.doc["preregistration"]["authorized_real_trials"] = True
        self.doc["qualification_report_sha256"] = "ab" * 32
        stub = recount(self.doc, qualification=({"scoring_admitted": True}, "ab" * 32))
        self.assertFalse(stub["comparative_claim"]["admitted"])
        self.assertIn("qualification_evidence_missing", stub["comparative_claim"]["reasons"])
        self.assertIn("fixture_marker_on_real_trials", stub["comparative_claim"]["reasons"])
        # Exercise the positive path with a complete simulated worker receipt.
        # No model or worker is contacted and no trial evidence is published.
        evidence, _ = fixture("qualification.fixture.json")
        evidence.update(evidence_class="real", note="In-memory positive test only")
        env = evidence["environment"]
        env.update(hardware={"cpu": "test", "memory_bytes": 4096}, containment="test")
        for arm in env["caches"]:
            env["caches"][arm] = "/tmp/test/" + arm
            env["proof_tools"][arm] = {"test": "v1"}
            env["commands"][arm] = {step: ["test", step] for step in env["commands"][arm]}
        raw = canonical(evidence)
        qualified = qualify(evidence, sha256(raw))
        digest = sha256(canonical(qualified))
        self.doc["note"] = "In-memory positive test only"
        self.doc["preregistration"].update(model="test", effort="test")
        for trial in self.doc["trials"]:
            if trial.get("exclusion_reason"):
                trial["exclusion_reason"] = "test worker lost"
        self.doc["qualification_report_sha256"] = digest
        report = recount(self.doc, qualification=(qualified, digest), qualification_evidence=raw)
        self.assertEqual(report["comparative_claim"], {"admitted": True, "reasons": []})
        self.assertEqual(report["inputs"]["qualification_evidence_sha256"], sha256(raw))
        self.assertEqual(report["inputs"]["qualification_report_sha256"], digest)
        for changed in (raw + b" ", None):
            stale = recount(self.doc, qualification=(qualified, digest), qualification_evidence=changed)
            self.assertFalse(stale["comparative_claim"]["admitted"])
        for altered in ({"scoring_admitted": True}, dict(qualified, tasks=[]),
                        dict(qualified, all_tasks_qualified=1)):
            self.doc["qualification_report_sha256"] = sha256(canonical(altered))
            refusal = recount(self.doc, qualification=(altered, self.doc["qualification_report_sha256"]),
                              qualification_evidence=raw)
            self.assertIn("qualification_replay_mismatch", refusal["comparative_claim"]["reasons"])
        self.doc["preregistration"]["sample_size_pairs_per_task"] = 30
        self.doc["preregistration"]["acceptance_boundary"]["rattle"] = ["focused_check"]
        reasons = recount(self.doc, qualification=({"scoring_admitted": False}, "cd" * 32))["comparative_claim"]["reasons"]
        for r in ("acceptance_boundaries_not_equivalent", f"sample_size_not_met:{CLASSIFIER}",
                  "qualification_report_digest_mismatch", "tasks_not_qualified_on_real_evidence"):
            self.assertIn(r, reasons)


class ParsingAndStatsTests(unittest.TestCase):
    def test_duplicate_json_keys_are_refused(self):
        with self.assertRaisesRegex(EvidenceError, "duplicate_json_key"):
            parse(b'{"output": 1, "output": 2}')

    def test_unredacted_receipts_are_refused(self):
        with self.assertRaisesRegex(EvidenceError, "unredacted_secret_key"):
            parse(b'{"headers": {"Authorization": "x"}}')
        with self.assertRaisesRegex(EvidenceError, "unredacted_secret_value"):
            parse(b'{"log": "Bearer abc.def"}')

    def test_non_finite_numbers_are_refused(self):
        with self.assertRaisesRegex(EvidenceError, "non_finite_number"):
            parse(b'{"output": NaN}')

    def test_intervals(self):
        self.assertEqual(wilson(0, 0), UNDEFINED)
        lo, hi = wilson(5, 10)
        self.assertTrue(0.2 < lo < 0.5 < hi < 0.8)
        self.assertEqual(bootstrap_mean_ci([1]), UNDEFINED)
        self.assertEqual(bootstrap_mean_ci([2, 2, 2]), [2.0, 2.0])


class CliTests(unittest.TestCase):
    def main(self, *argv):
        out, err = types.SimpleNamespace(buffer=io.BytesIO()), types.SimpleNamespace(buffer=io.BytesIO())
        with redirect_stdout(out), redirect_stderr(err):
            code = run.main(list(argv))
        return code, out.buffer.getvalue(), err.buffer.getvalue()

    def test_recount_and_replay_compare(self):
        code, first, _ = self.main("recount", str(FIXTURES / "trials.fixture.json"))
        self.assertEqual(code, 0)
        with tempfile.TemporaryDirectory() as d:
            a, b, c = (pathlib.Path(d) / n for n in ("a.json", "b.json", "c.json"))
            a.write_bytes(first)
            b.write_bytes(self.main("recount", str(FIXTURES / "trials.fixture.json"))[1])
            tampered = json.loads(first)
            tampered["cells"][0]["attempts"] += 1
            c.write_bytes(canonical(tampered))
            self.assertEqual(self.main("compare", str(a), str(b))[0], 0)
            code, out, _ = self.main("compare", str(a), str(c))
            self.assertEqual(code, 1)
            self.assertFalse(json.loads(out)["identical"])
            self.assertEqual(json.loads(self.main("compare", str(a), str(b))[1])["first_sha256"], sha256(first))

    def test_refusal_exit_code(self):
        with tempfile.TemporaryDirectory() as d:
            bad = pathlib.Path(d) / "bad.json"
            bad.write_bytes(b'{"schema": "semaprax.rattle-trials.v1", "schema": "x"}')
            code, _, err = self.main("recount", str(bad))
        self.assertEqual(code, 2)
        self.assertEqual(json.loads(err)["error"], "duplicate_json_key")

    def test_qualify_cli(self):
        code, out, _ = self.main("qualify", "--evidence", str(FIXTURES / "qualification.fixture.json"))
        self.assertEqual(code, 0)
        self.assertTrue(json.loads(out)["all_tasks_qualified"])

    def test_cli_replays_raw_evidence_but_never_scores_a_fixture(self):
        source = FIXTURES / "qualification.fixture.json"
        code, out, err = self.main("recount", str(FIXTURES / "trials.fixture.json"),
                                   "--qualification", str(FIXTURES / "qualified.fixture.json"),
                                   "--qualification-evidence", str(source))
        self.assertEqual((code, err), (0, b""))
        report = json.loads(out)
        self.assertEqual(report["inputs"]["qualification_evidence_sha256"], sha256(source.read_bytes()))
        self.assertFalse(report["comparative_claim"]["admitted"])
        self.assertIn("tasks_not_qualified_on_real_evidence", report["comparative_claim"]["reasons"])

    def test_frozen_offline_reports_still_match_byte_for_byte(self):
        for args, reference in (
            (("qualify", "--evidence", str(FIXTURES / "qualification.fixture.json")), "qualified.fixture.json"),
            (("recount", str(FIXTURES / "trials.fixture.json")), "recount.fixture.json"),
        ):
            code, out, err = self.main(*args)
            self.assertEqual((code, err), (0, b""))
            self.assertEqual(out, (FIXTURES / reference).read_bytes())


if __name__ == "__main__":
    unittest.main()
