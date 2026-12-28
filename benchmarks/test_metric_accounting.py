"""Synthetic receipt controls only; no provider, campaign or compiler calls."""
import importlib.util
import json
from pathlib import Path
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parent
sys.path.insert(0, str(ROOT))
import codex_accounting as codex
import live_campaign_common as common


def load_campaign(folder):
    # CLI's established trusted sibling imports require its harness directory.
    sys.path.insert(0, str(ROOT / "cli-tokens-v1"))
    spec = importlib.util.spec_from_file_location("accounting_" + folder.replace("-", "_"), ROOT / folder / "codex_campaign.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


class MetricAccountingTests(unittest.TestCase):
    def receipt(self, events):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "provider.jsonl"
            path.write_text("\n".join(json.dumps(event) for event in events) + "\n")
            return common.stream_usage(path, "model-a")

    def test_first_pass_of_the_own_tests_splits_the_turns(self):
        usage = {"input_tokens": 1, "cache_creation_input_tokens": 2, "cache_read_input_tokens": 3, "output_tokens": 4}

        def call(turn, command, error=False):
            return [{"type": "assistant", "message": {"id": turn, "model": "model-a", "usage": usage, "content": [
                        {"type": "tool_use", "id": "t" + turn, "name": "Bash", "input": {"command": command}}]}},
                    {"type": "user", "message": {"content": [
                        {"type": "tool_result", "tool_use_id": "t" + turn, "is_error": error, "content": "x"}]}}]

        events = [*call("a", "chmod +x candidate/test.sh && ls"), *call("b", "cd candidate && ./test.sh", True),
                  *call("c", "./candidate/test.sh | tail -5"), *call("d", "cd candidate && bash ./test.sh 2>&1"),
                  *call("e", "cat notes"), *call("f", "sh candidate/test.sh", True)]
        observed = self.receipt(events)["first_pass"]
        self.assertEqual(observed["turns_to_first_pass"], 4)
        self.assertEqual(observed["turns_after_first_pass"], 2)
        self.assertEqual(observed["failed_runs_before_first_pass"], 1)
        self.assertEqual(observed["hidden_status_runs_before_first_pass"], 1)
        self.assertEqual(observed["through_first_pass"], {"input_plus_cache_tokens": 24, "output_tokens": 16})
        self.assertEqual(observed["after_first_pass"], {"input_plus_cache_tokens": 12, "output_tokens": 8})

        # Missing usage after the pass stays unknown; no pass stays unknown.
        del events[-2]["message"]["usage"]
        later = self.receipt(events)["first_pass"]
        self.assertEqual(later["through_first_pass"], observed["through_first_pass"])
        self.assertIsNone(later["after_first_pass"]["output_tokens"])
        never = self.receipt(events[:6])
        self.assertIsNone(never["first_pass"]["turns_to_first_pass"])
        summary = common.first_pass_summary([{"observed": {"first_pass": observed}}, {"observed": never}, {}])
        self.assertEqual(summary["turns_to_first_pass_per_attempt"], [4, None, None])
        self.assertEqual(summary["attempts_without_first_pass"], 2)
        self.assertEqual(summary["output_tokens_after_first_pass_per_attempt"], [8, None, None])

    def test_only_a_run_whose_status_shows_counts_as_an_own_test_run(self):
        for command, expected in [
            ("./test.sh", "judged"), ("cd candidate && ./build.sh && ./test.sh && echo ok", "judged"),
            ("FOO=1 bash -e '/tmp/c/test.sh' > log 2>&1", "judged"), ("ls; ./test.sh", "judged"),
            ("./test.sh;", "judged"), ("./test.sh &> log", "judged"),
            ("./test.sh; echo $?", "hidden"), ("./test.sh || true", "hidden"), ("./test.sh 2>&1 | tail", "hidden"),
            ("./test.sh &", "hidden"), ("ls || ./test.sh", "hidden"), ("./test.sh\ndate", "hidden"),
            ("cat test.sh", None), ("chmod +x test.sh", None), ("vim latest.shx", None),
        ]:
            with self.subTest(command=command):
                self.assertEqual(common.own_test_run(command), expected)

    def test_partial_message_buckets_stay_unknown_and_final_total_is_distinct(self):
        complete = {"input_tokens": 5, "cache_creation_input_tokens": 0, "cache_read_input_tokens": 2, "output_tokens": 3}
        events = [{"type": "assistant", "message": {"id": "a", "model": "model-a", "usage": complete}},
                  {"type": "assistant", "message": {"id": "b", "model": "model-a", "usage": {"input_tokens": 7}}}]
        observed = self.receipt(events)
        self.assertEqual(observed["usage"]["input_tokens"], 12)
        self.assertIsNone(observed["usage"]["output_tokens"])
        self.assertIsNone(observed["usage"]["cache_read_input_tokens"])
        self.assertIsNone(observed["legacy_net_input"]["net_input_tokens"])
        self.assertIsNone(common.rate_card_estimate_details(observed["usage"])["usd"])
        final = {**complete, "input_tokens": 12, "output_tokens": 9}
        observed = self.receipt([*events, {"type": "result", "usage": final}])
        self.assertEqual(observed["usage"]["output_tokens"], 9)
        self.assertEqual(observed["provider_result_usage"]["output_tokens"], 9)
        self.assertIsNone(observed["turn_usage_by_message"][1]["usage"]["output_tokens"])
        self.assertIsNone(observed["fixed_context_tokens_in_this_session"])
        self.assertEqual(observed["result_event"]["usage"], final)

        # Missing entire usage and mixed message models remain independent controls.
        usage = {"input_tokens": 5, "cache_creation_input_tokens": 0, "cache_read_input_tokens": 0, "output_tokens": 3}
        events = [{"type": "assistant", "message": {"id": "a", "model": "model-a", "usage": usage}},
                  {"type": "assistant", "message": {"id": "b", "model": "model-b"}}]
        observed = self.receipt(events)
        self.assertEqual(observed["turns_with_usage"], 2)
        self.assertIsNone(observed["usage"]["input_tokens"])
        self.assertIsNone(observed["usage"]["output_tokens"])
        events[1]["message"]["usage"] = usage
        observed = self.receipt(events)
        self.assertEqual(observed["usage"]["input_tokens"], 10)
        self.assertEqual(observed["pricing_model_identities_observed"], ["model-a", "model-b"])
        self.assertEqual(observed["model_usage_keys_observed"], [])
        self.assertIsNone(common.rate_card_estimate_details(observed["usage"],
            model_usage_keys=observed["pricing_model_identities_observed"])["usd"])

    def test_tool_ids_do_not_replace_message_identity_or_duplicate_visible_output(self):
        def message(text, tools):
            return {"type": "assistant", "message": {"id": "message-a", "model": "model-a", "usage": {"output_tokens": 8},
                "content": [{"type": "text", "text": text}, *[{"type": "tool_use", "id": identity} for identity in tools]]}}
        observed = self.receipt([message("partial", ["tool-1"]), message("final", ["tool-1", "tool-2"])])
        self.assertEqual(observed["visible_output_bytes"], len("final\n".encode()))
        self.assertEqual(observed["turns_with_usage"], 1)
        self.assertEqual(observed["tool_use_events"], 2)
        self.assertEqual(observed["usage_updates_per_message"], {"message-a": 2})
        self.assertEqual(observed["provider_output_tokens"], 8)

    def test_stream_counts_physical_records_and_preserves_unicode_text(self):
        text = "one\u2028two\u0085three"
        message = {"type": "assistant", "message": {"id": "m", "usage": {"output_tokens": 4},
                   "content": [{"type": "text", "text": text}]}}
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "provider.jsonl"
            path.write_bytes(b'null\r\n{invalid}\r\n' + json.dumps(message, ensure_ascii=False).encode())
            observed = common.stream_usage(path, "model-a")
        self.assertEqual(observed["invalid_stream_lines"], 1)
        self.assertEqual(observed["visible_output_bytes"], len((text + "\n").encode()))
        self.assertEqual(observed["provider_output_tokens"], 4)

    def test_multi_model_receipt_totals_all_models_without_single_model_billing(self):
        a = {"inputTokens": 2, "cacheCreationInputTokens": 0, "cacheReadInputTokens": 3, "outputTokens": 4}
        b = {"inputTokens": 5, "cacheCreationInputTokens": 1, "cacheReadInputTokens": 2, "outputTokens": 6}
        observed = self.receipt([{"type": "result", "modelUsage": {"model-a": a, "model-b": b}, "total_cost_usd": 0.25}])
        self.assertEqual(observed["usage"]["input_tokens"], 7)
        self.assertEqual(observed["usage"]["output_tokens"], 10)
        self.assertEqual(observed["model_usage_keys_observed"], ["model-a", "model-b"])
        self.assertEqual(observed["provider_reported_api_equivalent_total_cost_usd"], 0.25)
        estimate = common.rate_card_estimate_details(observed["usage"], model_usage_keys=observed["model_usage_keys_observed"])
        self.assertIsNone(estimate["usd"])
        authoritative = {"input_tokens": 8, "output_tokens": 11}
        observed = self.receipt([{"type": "result", "modelUsage": {"model-a": a, "model-b": b}, "usage": authoritative}])
        self.assertIsNone(observed["usage"]["input_tokens"])
        self.assertEqual(observed["final_total_discrepancies"]["input_tokens"], {"provider_result": 8, "all_model_usage": 7})
        self.assertEqual(observed["model_usage_totals"]["input_tokens"], 7)
        self.assertEqual(observed["result_event"]["modelUsage"], {"model-a": a, "model-b": b})

    def test_codex_corrupt_physical_lines_cannot_reconcile_valid_totals(self):
        usage = {"input_tokens": 100, "cached_input_tokens": 30,
                 "cache_write_input_tokens": 2, "output_tokens": 7, "reasoning_output_tokens": 3}
        event = json.dumps({"type": "turn.completed", "usage": usage}).encode()
        record = json.dumps({"type": "token_usage_record", "payload": {
            "response_id": "r1", "usage": usage}}).encode()
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            stream, rollout = root / "exec.jsonl", root / "rollout.jsonl"
            for bad in (b'{"truncated":', b'{"text":"\xf0\x9f'):
                for invalid_stream in (True, False):
                    with self.subTest(bad=bad, invalid_stream=invalid_stream):
                        stream.write_bytes((bad + b"\r\n" if invalid_stream else b"") + event)
                        rollout.write_bytes(record + (b"\n" + bad if not invalid_stream else b""))
                        exec_usage = codex.parse_exec_jsonl(stream)
                        self.assertEqual(exec_usage["invalid_stream_lines"], int(invalid_stream))
                        self.assertEqual(exec_usage["final_turn_usage"], usage)
                        observed = codex.trace_usage(exec_usage, rollout)
                        self.assertEqual(observed["rollout_malformed_lines"], int(not invalid_stream))
                        self.assertEqual(observed["request_usage_sum"], usage)
                        self.assertFalse(observed["reconciled"])
                        self.assertEqual(observed["model_requests"], [])

            stream.write_bytes(event + b"\r\n" + event)
            exec_usage = codex.parse_exec_jsonl(stream)
            self.assertEqual(exec_usage["codex_outer_turns"], 2)
            self.assertEqual(exec_usage["invalid_stream_lines"], 0)
            self.assertIsNone(exec_usage["final_turn_usage"])

    def test_dated_saved_rate_card_prices_cache_subsets_and_missing_card_is_unknown(self):
        usage = {"input_tokens": 100, "cached_input_tokens": 30, "cache_write_input_tokens": 2, "output_tokens": 7, "reasoning_output_tokens": 3}
        card = {"date": "2020-01-02", "standard_short_context_usd_per_million": {"input": 10, "cache_read": 1, "cache_write": 20, "output": 100}}
        for folder in ("cli-tokens-v1", "webapp-tokens-v2"):
            with self.subTest(folder=folder):
                campaign = load_campaign(folder)
                estimate = campaign.list_price_estimate([{"usage": usage}], card)
                self.assertEqual(estimate["standard_short_context_api_equivalent_usd"], 0.00145)
                self.assertEqual(estimate["cache_write_cost_usd"], 0.00004)
                self.assertIsNone(estimate["actual_billed_usd"])
                for bad in ({}, {**card, "date": None}, {**card, "standard_short_context_usd_per_million": {"input": float("nan")}}):
                    self.assertIsNone(campaign.list_price_estimate([{"usage": usage}], bad)["standard_short_context_api_equivalent_usd"])
                self.assertIsNone(campaign.list_price_estimate([{"usage": {**usage, "cache_write_input_tokens": None}}], card)["standard_short_context_api_equivalent_usd"])

    def test_codex_saved_card_and_usage_overflows_leave_estimates_unknown(self):
        usage = {"input_tokens": 100, "cached_input_tokens": 30,
                 "cache_write_input_tokens": 2, "output_tokens": 7, "reasoning_output_tokens": 3}
        rates = {"input": 2.0, "cache_read": 0.1, "cache_write": 2.5, "output": 10.0}
        beyond_float = 10 ** 400
        request = {"usage": usage}
        large_output = {"usage": {**usage, "output_tokens": beyond_float}}
        incomplete_card = {key: value for key, value in rates.items() if key != "output"}
        cases = [
            ("unrepresentable rate", {**rates, "output": beyond_float}, [request]),
            ("above short-context limit", rates, [{"usage": {**usage, "input_tokens": beyond_float}}]),
            ("unrepresentable output", rates, [large_output]),
            ("unrepresentable integer charge", {**rates, "output": 10}, [large_output]),
            ("nonfinite line charge", {**rates, "output": 1.7e308}, [request]),
            ("nonfinite final cache-write charge", {**rates, "cache_write": 8e307}, [request, request]),
            ("missing rate", incomplete_card, [request]),
            ("missing request", rates, []),
            ("missing later usage", rates, [request, {}]),
        ]
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "results.json"

            def estimate(saved_rates, requests):
                card = {"date": "2026-10-08", "standard_short_context_usd_per_million": saved_rates}
                data = {"campaign": {"price_book": card}, "requests": requests}
                path.write_text(json.dumps(data, allow_nan=False), encoding="utf-8")
                saved = json.loads(path.read_text(encoding="utf-8"))
                return codex.list_price_estimate(saved["requests"], saved["campaign"]["price_book"])

            for label, saved_rates, requests in cases:
                with self.subTest(case=label):
                    result = estimate(saved_rates, requests)
                    for field in ("standard_short_context_api_equivalent_usd", "actual_billed_usd",
                                  "cache_write_tokens", "cache_write_cost_usd"):
                        self.assertIsNone(result[field])
                    self.assertEqual(result["reason"], "missing/invalid dated rate card, per-request usage, "
                                     "bucket subset, or short-context threshold")

            for zero in (0, 0.0):
                with self.subTest(zero=zero):
                    result = estimate({**rates, "output": zero}, [large_output])
                    self.assertEqual(result["standard_short_context_api_equivalent_usd"], 0.000144)
                    self.assertEqual(result["cache_write_tokens"], 2)
                    self.assertEqual(result["cache_write_cost_usd"], 0.000005)
                    self.assertIsNone(result["actual_billed_usd"])
                    self.assertIsNone(result["reason"])


if __name__ == "__main__":
    unittest.main()
