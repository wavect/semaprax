import hashlib
import json
import tempfile
import unittest
from pathlib import Path
from codex_report import acceptance_times, completed_items, input_slices, recount, summarize
import codex_help_evidence


def row(arm, number, status='accepted', cost=1):
    keys = ('model_requests', 'raw_input_tokens', 'cached_input_tokens', 'cache_write_input_tokens',
            'legacy_net_input_tokens', 'output_tokens', 'final_authored_tokens_proxy', 'agent_wall_seconds', 'acceptance_wall_seconds')
    return dict.fromkeys(keys, 10) | {'arm': arm, 'number': number, 'status': status,
                                      'conditional_api_equivalent_usd': cost}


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

    def test_uncached_complement_is_not_task_only_net_or_double_counted_cache_write(self):
        self.assertEqual(input_slices({'input_tokens':100,'cached_input_tokens':30,
            'cache_write_input_tokens':20}), {
            'uncached_input_tokens_excluding_cache_reads':70,'task_only_net_input_tokens':None})
        for raw,cached in [(100,None),(None,0),(100,101),(True,0),(100,-1)]:
            self.assertIsNone(input_slices({'input_tokens':raw,'cached_input_tokens':cached})[
                'uncached_input_tokens_excluding_cache_reads'])

    def test_outer_turns_and_item_categories_keep_failures_and_unknowns(self):
        first,failed = row('semaprax',1),row('semaprax',2,'failed')
        first.update(outer_cli_turns=1,uncached_input_tokens_excluding_cache_reads=70,
                     exec_completed_item_counts={'agent_message':2,'command_execution':3})
        failed.update(outer_cli_turns=2,uncached_input_tokens_excluding_cache_reads=40,
                      exec_completed_item_counts={'command_execution':4})
        data={'campaign':{'trial_order':['semaprax','semaprax']}}
        arm=summarize(data,[first,failed])['arms']['semaprax']
        self.assertEqual(arm['additional_metrics_per_accepted_task_including_failures'][
            'outer_cli_turns'],3)
        self.assertEqual(arm['additional_metrics_per_accepted_task_including_failures'][
            'uncached_input_tokens_excluding_cache_reads'],110)
        self.assertEqual(arm['exec_completed_item_counts_all_attempts'],
            {'agent_message':2,'command_execution':7})
        self.assertIsNone(arm['task_only_net_input_tokens'])
        failed['outer_cli_turns']=None
        failed['exec_completed_item_counts']=None
        arm=summarize(data,[first,failed])['arms']['semaprax']
        self.assertIsNone(arm['additional_metrics_all_attempts']['outer_cli_turns'])
        self.assertIsNone(arm['exec_completed_item_counts_all_attempts'])
        self.assertIsNone(completed_items([{'exec_completed_item_counts':{'bad':True}}]))

    def test_exec_turn_counts_survive_a_missing_rollout_without_usage_fabrication(self):
        with tempfile.TemporaryDirectory() as directory:
            root=Path(directory)
            stream=root/'exec.jsonl'
            stream.write_text(json.dumps({'type':'turn.completed','usage':{}})+'\n'+
                json.dumps({'type':'item.completed','item':{'type':'command_execution'}})+'\n')
            path=root/'results.json'
            path.write_text(json.dumps({'campaign':{'trial_order':['semaprax']},'calibration':{},
                'trials':[{'arm':'semaprax','number':1,'status':'failed','failure':'missing trace',
                           'transcript':str(stream),'observed':{}}]}))
            trial=recount(path)['trials'][0]
            self.assertEqual(trial['outer_cli_turns'],1)
            self.assertEqual(trial['exec_completed_item_counts'],{'command_execution':1})
            for key in ('model_requests','raw_input_tokens',
                        'uncached_input_tokens_excluding_cache_reads','conditional_api_equivalent_usd'):
                self.assertIsNone(trial[key])

    def test_acceptance_subprocess_sum_does_not_claim_full_wall(self):
        receipt = {'acceptance': {'build': {'seconds': 2}, 'candidate_tests': {'seconds': 3},
            'checks': [{'seconds': 4}], 'boundary_checks': [{'seconds': 5}]}}
        self.assertEqual(acceptance_times(receipt), (None, 14))
        receipt['acceptance_elapsed_seconds'] = 17
        self.assertEqual(acceptance_times(receipt), (17, 14))
        del receipt['acceptance']['checks'][0]['seconds']
        self.assertEqual(acceptance_times(receipt), (17, None))

    def test_recount_preserves_exact_extreme_receipts_and_refuses_saved_drift(self):
        large = 10 ** 400
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            archive = root / "archive"
            archive.mkdir()
            source = archive / "candidate.txt"
            source.write_bytes(b"fixture\n")
            source_sha = hashlib.sha256(source.read_bytes()).hexdigest()
            outputs = [large + 1, large + 2]
            trials = []
            for number, tokens in enumerate(outputs, 1):
                usage = {"input_tokens": 10, "cached_input_tokens": 0, "cache_write_input_tokens": 0,
                         "output_tokens": tokens, "reasoning_output_tokens": tokens}
                stream, trace = root / f"exec-{number}.jsonl", root / f"rollout-{number}.jsonl"
                stream.write_text(json.dumps({"type": "turn.completed", "usage": usage}))
                trace.write_text(json.dumps({"type": "token_usage_record", "payload": {
                    "response_id": "r1", "usage": usage,
                }}))
                trials.append({
                    "arm": "semaprax", "number": number, "status": "accepted", "failure": None,
                    "transcript": str(stream), "rollout_trace": str(trace),
                    "observed": {"model_request_count": 1, "request_usage_sum": usage,
                                 "legacy_net_input_tokens": 0, "model_observed": None, "effort_observed": None},
                    "list_price": {"standard_short_context_api_equivalent_usd": 0.0, "actual_billed_usd": None,
                                   "cache_write_tokens": 0, "cache_write_cost_usd": 0.0, "reason": None,
                                   "assumptions": "each request input <=272k; input/cache-read/cache-write/output use published standard rates"},
                    "candidate_archive": str(archive), "candidate_files_sha256": {source.name: source_sha},
                    "final_candidate_source_metrics": {"total_tokens": 1, "files": [
                        {"path": source.name, "sha256": source_sha, "tokens": 1},
                    ]},
                    "elapsed_seconds": 1.7e308, "acceptance_elapsed_seconds": large,
                    "acceptance": {"accepted": True, "build": {"seconds": 1.7e308},
                                   "candidate_tests": {"seconds": 1.7e308}},
                    **{f"workspace_integrity_before_{phase}": {"status": "passed"}
                       for phase in ("acceptance", "archive", "cleanup")},
                })
            trials.append({"arm": "typescript", "number": 1, "status": "failed", "failure": "missing trace"})
            data = {"campaign": {"trial_order": ["semaprax", "semaprax", "typescript"], "price_book": {
                "date": "2026-10-08", "standard_short_context_usd_per_million": {
                    "input": 0.0, "cache_read": 0.0, "cache_write": 0.0, "output": 0.0,
                },
            }}, "calibration": {}, "trials": trials}
            path = root / "results.json"
            path.write_text(json.dumps(data))
            report = json.loads(json.dumps(recount(path), allow_nan=False))
            verified = report["trials"][:2]
            self.assertEqual([attempt["output_tokens"] for attempt in verified], outputs)
            self.assertEqual([attempt["acceptance_wall_seconds"] for attempt in verified], [large, large])
            self.assertEqual([attempt["acceptance_subprocess_seconds"] for attempt in verified], [None, None])
            arm = report["arms"]["semaprax"]
            token_summary = {"total": sum(outputs), "mean_per_attempt": None, "median_per_attempt": None}
            self.assertEqual(arm["metrics_all_attempts"]["output_tokens"], token_summary)
            self.assertEqual(arm["additional_metrics_all_attempts"]["reasoning_output_tokens_subset"], token_summary)
            self.assertIsNone(arm["additional_metrics_per_accepted_task_including_failures"]["reasoning_output_tokens_subset"])
            self.assertEqual(arm["wall_seconds_per_accepted_task_including_failures"], {
                "agent_wall_seconds": 1.7e308, "acceptance_wall_seconds": None,
            })
            self.assertEqual(arm["conditional_api_equivalent_usd_per_accepted_task"], 0.0)
            self.assertIsNone(report["arms"]["typescript"]["conditional_api_equivalent_usd_all_attempts"])

            trials[0]["observed"]["request_usage_sum"]["output_tokens"] = large
            path.write_text(json.dumps(data))
            with self.assertRaisesRegex(ValueError, "saved request_usage_sum differs from trace"):
                recount(path)

    def test_per_accepted_wall_includes_rejected_attempts_and_unknown_is_null(self):
        data = {'campaign': {'trial_order': ['semaprax', 'typescript', 'typescript', 'semaprax']}}
        rows = [row('semaprax', 1), row('typescript', 1), row('typescript', 2), row('semaprax', 2, 'not_accepted')]
        arm = summarize(data, rows)['arms']['semaprax']
        self.assertEqual(arm['wall_seconds_per_accepted_task_including_failures']['agent_wall_seconds'], 20)
        rows[-1]['acceptance_wall_seconds'] = None
        arm = summarize(data, rows)['arms']['semaprax']
        self.assertIsNone(arm['wall_seconds_per_accepted_task_including_failures']['acceptance_wall_seconds'])

    def test_interrupted_paid_row_keeps_unknown_usage_cost_and_wall_time(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / 'results.json'
            path.write_text(json.dumps({'campaign': {'trial_order': ['semaprax', 'typescript']},
                'calibration': {}, 'trials': [{'arm': 'semaprax', 'number': 1,
                'status': 'failed', 'failure': 'disk exhaustion', 'observed': {},
                'resource_assessment': {'contaminated': True, 'clean_comparison_eligible': False}}]}))
            report = recount(path)
            trial = report['trials'][0]
            for key in ('raw_input_tokens', 'model_requests', 'conditional_api_equivalent_usd',
                        'agent_wall_seconds', 'acceptance_wall_seconds'):
                self.assertIsNone(trial[key])
            self.assertEqual(report['recorded_attempts'], 1)
            self.assertEqual(report['resource_contaminated_attempts'], 1)
            self.assertFalse(report['clean_comparison_eligible'])

    def test_resource_incident_keeps_cost_and_acceptance_but_forbids_clean_comparison(self):
        first = row('semaprax', 1, cost=2)
        second = row('typescript', 1)
        first['resource_assessment'] = {'contaminated': True, 'clean_comparison_eligible': False}
        second['resource_assessment'] = {'contaminated': False, 'clean_comparison_eligible': True}
        report = summarize({'campaign': {'trial_order': ['semaprax', 'typescript']}}, [first, second])
        self.assertTrue(report['complete'])
        self.assertFalse(report['clean_comparison_eligible'])
        self.assertEqual(report['arms']['semaprax']['accepted'], 1)
        self.assertEqual(report['arms']['semaprax']['conditional_api_equivalent_usd_per_accepted_task'], 2)

    def test_failed_attempt_cost_is_in_accepted_task_denominator(self):
        data = {'campaign': {'trial_order': ['semaprax', 'typescript', 'typescript', 'semaprax']}}
        result = summarize(data, [row('semaprax', 1, cost=2), row('typescript', 1),
                                  row('typescript', 2), row('semaprax', 2, 'not_accepted', 4)])
        self.assertTrue(result['complete'])
        arm = result['arms']['semaprax']
        self.assertEqual(arm['accepted'], 1)
        self.assertEqual(arm['failed_or_rejected'], 1)
        self.assertEqual(arm['conditional_api_equivalent_usd_per_accepted_task'], 6)
        self.assertEqual(arm['metrics_all_attempts']['raw_input_tokens']['total'], 20)

    def test_unknown_cost_does_not_become_zero_or_lower_bound(self):
        data = {'campaign': {'trial_order': ['semaprax', 'typescript', 'semaprax']}}
        result = summarize(data, [row('semaprax', 1), row('typescript', 1), row('semaprax', 2, 'failed', None)])
        self.assertIsNone(result['arms']['semaprax']['conditional_api_equivalent_usd_per_accepted_task'])
        self.assertIsNone(result['arms']['semaprax']['actual_billed_usd_per_accepted_task'])

    def test_partial_round_keeps_unlaunched_attempts_separate(self):
        data = {'campaign': {'trial_order': ['semaprax', 'typescript', 'typescript', 'semaprax']}}
        result = summarize(data, [row('semaprax', 1)])
        self.assertFalse(result['complete'])
        self.assertEqual(result['unlaunched_order'], ['typescript', 'typescript', 'semaprax'])
        self.assertEqual(result['arms']['typescript']['attempted'], 0)
        self.assertIsNone(result['arms']['typescript']['metrics_all_attempts']['model_requests'])
        with self.assertRaisesRegex(ValueError, 'order'):
            summarize(data, [row('typescript', 1)])


if __name__ == '__main__':
    unittest.main()
