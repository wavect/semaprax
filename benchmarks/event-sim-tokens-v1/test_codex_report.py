import json
import sys
import tempfile
import unittest
from pathlib import Path

from codex_report import _acceptance_seconds, _acceptance_subprocess_seconds, recount, summarize
import codex_help_evidence


def row(arm, number, status="accepted", cost=1):
    return {
        "arm": arm, "number": number, "status": status,
        "model_request_turns": 2, "raw_input_tokens": 10,
        "cached_input_tokens": 3, "cache_write_input_tokens": 1,
        "output_tokens": 4, "legacy_net_input_tokens": 8,
        "final_authored_tokens_proxy": 20, "agent_wall_seconds": 1.5,
        "acceptance_wall_seconds": 0.5,
        "conditional_api_equivalent_usd": cost,
    }


class ReportTests(unittest.TestCase):
    def test_recount_binds_help_evidence_to_retained_exec(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            stream = root / "trial.jsonl"
            item = {"type": "command_execution", "command": "./tools/semaprax help authoring",
                    "id": "item_4", "aggregated_output": "bounded help"}
            event = {"type": "item.completed", "item": item}
            stream.write_text(json.dumps(event) + "\n", encoding="utf-8")
            results = root / "results.json"
            capture = codex_help_evidence.capture(stream)
            results.write_text(json.dumps({
                "calibration": {}, "campaign": {"trial_order": ["semaprax"]},
                "trials": [{"arm": "semaprax", "number": 1, "status": "failed",
                            "failure": "missing rollout", "transcript": str(stream),
                            "help_output": capture}],
            }), encoding="utf-8")
            report = recount(results)
            self.assertEqual(report["trials"][0]["help_output"], capture)
            self.assertEqual(report["arms"]["semaprax"]["help_output"]["captured_help_calls"][
                "total_all_attempts"], 1)
            item["aggregated_output"] = "edited output"
            stream.write_text(json.dumps(event) + "\n", encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "help evidence differs"):
                recount(results)

    def test_historical_subprocess_timings_cannot_establish_full_wall(self):
        receipt = {"acceptance": {"build": {"seconds": 2}, "candidate_tests": {"seconds": 3}, "checks": [{"seconds": 4}]}}
        self.assertIsNone(_acceptance_seconds(receipt))
        self.assertEqual(_acceptance_subprocess_seconds(receipt), 9)
        receipt["acceptance_elapsed_seconds"] = 11
        self.assertEqual(_acceptance_seconds(receipt), 11)
        del receipt["acceptance"]["checks"][0]["seconds"]
        self.assertIsNone(_acceptance_subprocess_seconds(receipt))
        for invalid in [True, -1, float("nan"), float("inf")]:
            receipt["acceptance_elapsed_seconds"] = invalid
            self.assertIsNone(_acceptance_seconds(receipt))

    def test_failure_wall_is_included_and_missing_or_zero_accepted_stays_null(self):
        data = {"campaign": {"trial_order": ["semaprax", "typescript", "typescript", "semaprax"]}}
        rows = [row("semaprax", 1), row("typescript", 1, "failed"), row("typescript", 2, "failed"), row("semaprax", 2, "failed")]
        arms = summarize(data, rows)["arms"]
        self.assertEqual(arms["semaprax"]["wall_seconds_per_accepted_task_including_failures"]["agent_wall_seconds"], 3)
        self.assertEqual(arms["semaprax"]["wall_seconds_per_accepted_task_including_failures"]["acceptance_wall_seconds"], 1)
        self.assertIsNone(arms["typescript"]["wall_seconds_per_accepted_task_including_failures"]["agent_wall_seconds"])
        rows[-1]["acceptance_wall_seconds"] = None
        self.assertIsNone(summarize(data, rows)["arms"]["semaprax"]["wall_seconds_per_accepted_task_including_failures"]["acceptance_wall_seconds"])

    def test_recount_uses_real_codex_trace_adapter_and_preserves_missing_trace(self):
        usage = {"input_tokens": 100, "cached_input_tokens": 30,
                 "cache_write_input_tokens": 2, "output_tokens": 7,
                 "reasoning_output_tokens": 3}
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            stream = root / "trial.jsonl"
            trace = root / "rollout.jsonl"
            stream.write_text(json.dumps({"type": "thread.started", "thread_id": "00000000-0000-0000-0000-000000000001"}) + "\n"
                              + json.dumps({"type": "turn.completed", "usage": usage}) + "\n")
            trace.write_text("\n".join(json.dumps(record) for record in (
                {"type": "session_meta", "payload": {"id": "00000000-0000-0000-0000-000000000001", "cwd": str(root)}},
                {"type": "turn_context", "payload": {"model": "gpt-6.1-sol", "effort": "medium"}},
                {"type": "token_usage_record", "payload": {"response_id": "r1", "usage": usage}},
            )) + "\n")
            results = root / "results.json"
            results.write_text(json.dumps({
                "campaign": {"trial_order": ["semaprax", "typescript"], "price_book": {
                    "date": "2026-10-08", "standard_short_context_usd_per_million": {
                        "input": 2.0, "cache_read": 0.1, "cache_write": 2.5, "output": 10.0,
                    },
                }},
                "trials": [
                    {"arm": "semaprax", "number": 1, "status": "accepted",
                     "transcript": str(stream), "rollout_trace": str(trace),
                     "elapsed_seconds": 1.25, "acceptance_elapsed_seconds": 0.5,
                     "final_candidate_source_metrics": {"total_tokens": 19}},
                    {"arm": "typescript", "number": 1, "status": "failed"},
                ],
            }))
            report = recount(results)
            recorded = report["trials"][0]
            self.assertEqual(recorded["model_request_turns"], 1)
            self.assertEqual(recorded["model_observed"], "gpt-6.1-sol")
            self.assertEqual(recorded["effort_observed"], "medium")
            self.assertIsNone(recorded["provider_resolved_model"])
            self.assertEqual(recorded["raw_input_tokens"], 100)
            self.assertEqual(recorded["cached_input_tokens"], 30)
            self.assertEqual(recorded["output_tokens"], 7)
            self.assertEqual(recorded["final_authored_tokens_proxy"], 19)
            self.assertEqual(recorded["evidence_sha256"].keys(), {"exec", "rollout"})
            self.assertIsNone(report["trials"][1]["model_request_turns"])
            self.assertEqual(recorded["conditional_api_equivalent_usd"], 0.000214)

            with stream.open("ab") as events:
                events.write(b'{"type":')
            corrupted = recount(results)["trials"][0]
            self.assertEqual(corrupted["trace_status"], "missing_or_unreconciled")
            self.assertIsNone(corrupted["model_request_turns"])
            self.assertIsNone(corrupted["raw_input_tokens"])
            self.assertIsNone(corrupted["conditional_api_equivalent_usd"])

    def test_recount_rejects_malformed_trial(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "results.json"
            path.write_text(json.dumps({"campaign": {"trial_order": []}, "trials": [None]}))
            with self.assertRaisesRegex(ValueError, "malformed trial"):
                recount(path)

    def test_recount_keeps_exact_token_counts_when_summary_fractions_overflow(self):
        large = 10 ** 400
        cases = [
            ("integral midpoint", [large, large + 2], 0.0, False, 2 * large + 2, large + 1, large + 1),
            ("unrepresentable midpoint", [large, large + 1], 10.0, False, 2 * large + 1, None, None),
            ("exact odd median", [large, large + 1, large + 1], 0.0, True, 3 * large + 2, None, large + 1),
        ]
        digit_limit = getattr(sys, "get_int_max_str_digits", lambda: 0)()
        if digit_limit:
            largest_digits = 9 * 10 ** (digit_limit - 1)
            cases.append(("total exceeds JSON digit limit", [largest_digits, largest_digits],
                          0.0, False, None, largest_digits, largest_digits))
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            results = root / "results.json"
            for label, outputs, rate, large_input, total, mean, median in cases:
                with self.subTest(case=label):
                    trials = []
                    inputs = []
                    for number, output in enumerate(outputs, 1):
                        inputs.append(large + number if large_input else 100)
                        usage = {"input_tokens": inputs[-1], "cached_input_tokens": 30,
                                 "cache_write_input_tokens": 2, "output_tokens": output,
                                 "reasoning_output_tokens": 3}
                        stream = root / f"exec-{number}.jsonl"
                        trace = root / f"rollout-{number}.jsonl"
                        stream.write_text(json.dumps({"type": "turn.completed", "usage": usage}))
                        trace.write_text(json.dumps({"type": "token_usage_record", "payload": {
                            "response_id": "r1", "usage": usage,
                        }}))
                        trials.append({"arm": "semaprax", "number": number, "status": "accepted",
                                       "transcript": str(stream), "rollout_trace": str(trace)})
                    trials.append({"arm": "typescript", "number": 1, "status": "failed"})
                    card = {"date": "2026-10-08", "standard_short_context_usd_per_million": {
                        "input": 2.0, "cache_read": 0.1, "cache_write": 2.5, "output": rate,
                    }}
                    results.write_text(json.dumps({
                        "campaign": {"trial_order": [trial["arm"] for trial in trials], "price_book": card},
                        "trials": trials,
                    }))
                    report = json.loads(json.dumps(recount(results), allow_nan=False))
                    rows = report["trials"][:-1]
                    self.assertTrue(all(record["trace_status"] == "reconciled" for record in rows))
                    self.assertEqual([record["output_tokens"] for record in rows], outputs)
                    self.assertEqual([record["raw_input_tokens"] for record in rows], inputs)
                    price = 0.000144 if rate == 0 and not large_input else None
                    self.assertEqual([record["conditional_api_equivalent_usd"] for record in rows],
                                     [price] * len(rows))
                    arm = report["arms"]["semaprax"]
                    self.assertEqual(arm["output_tokens_per_attempt"], outputs)
                    self.assertEqual(arm["raw_input_tokens_per_attempt"], inputs)
                    metrics = arm["metrics_all_recorded_attempts"]
                    self.assertEqual(metrics["raw_input_tokens"]["total"], sum(inputs))
                    self.assertEqual(metrics["output_tokens"], {
                        "total": total, "mean_per_attempt": mean, "median_per_attempt": median,
                    })
                    self.assertEqual(arm["model_request_turns_total"], len(outputs))
                    missing = report["arms"]["typescript"]["metrics_all_recorded_attempts"]
                    self.assertIsNone(missing["output_tokens"])
                    self.assertIsNone(report["trials"][-1]["conditional_api_equivalent_usd"])

    def test_unrepresentable_float_total_keeps_finite_summary_statistics(self):
        data = {"campaign": {"trial_order": ["semaprax", "semaprax"]}}
        rows = [row("semaprax", number, cost=1.7e308) for number in (1, 2)]
        for attempt in rows:
            attempt["agent_wall_seconds"] = 1.7e308
        arm = summarize(data, rows)["arms"]["semaprax"]
        self.assertEqual(arm["metrics_all_recorded_attempts"]["agent_wall_seconds"], {
            "total": None, "mean_per_attempt": 1.7e308, "median_per_attempt": 1.7e308,
        })
        self.assertEqual(arm["wall_seconds_per_accepted_task_including_failures"]["agent_wall_seconds"],
                         1.7e308)
        self.assertIsNone(arm["conditional_short_context_api_equivalent_usd_all_recorded_attempts"])
        self.assertEqual(arm["conditional_short_context_api_equivalent_usd_per_accepted_task"], 1.7e308)

    def test_failed_attempt_cost_is_in_per_accepted_denominator(self):
        data = {"campaign": {"trial_order": ["semaprax", "typescript", "typescript", "semaprax"]}}
        result = summarize(data, [row("semaprax", 1, cost=2), row("typescript", 1),
                                  row("typescript", 2), row("semaprax", 2, "failed", 4)])
        arm = result["arms"]["semaprax"]
        self.assertEqual(arm["accepted"], 1)
        self.assertEqual(arm["conditional_short_context_api_equivalent_usd_per_accepted_task"], 6)
        self.assertEqual(arm["metrics_all_recorded_attempts"]["raw_input_tokens"]["total"], 20)

    def test_unknown_cost_stays_null(self):
        data = {"campaign": {"trial_order": ["semaprax", "typescript", "semaprax"]}}
        result = summarize(data, [row("semaprax", 1), row("typescript", 1), row("semaprax", 2, "failed", None)])
        self.assertIsNone(result["arms"]["semaprax"]["conditional_short_context_api_equivalent_usd_per_accepted_task"])
        self.assertIsNone(result["arms"]["semaprax"]["actual_billed_usd"])

    def test_partial_campaign_cannot_have_winner(self):
        data = {"campaign": {"trial_order": ["semaprax", "typescript", "typescript", "semaprax"]}}
        result = summarize(data, [row("semaprax", 1)])
        self.assertFalse(result["complete"])
        self.assertFalse(result["all_arms_have_minimum_trials"])
        self.assertIsNone(result["winner"])
        self.assertEqual(result["unlaunched_order"], ["typescript", "typescript", "semaprax"])
        with self.assertRaisesRegex(ValueError, "order"):
            summarize(data, [row("typescript", 1)])


if __name__ == "__main__":
    unittest.main()
