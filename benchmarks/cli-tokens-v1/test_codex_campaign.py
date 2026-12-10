import hashlib
import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import codex_campaign
from test_campaign_resources import healthy_host


class CodexCampaignTests(unittest.TestCase):
    def setUp(self):
        # These fixtures fake model/acceptance execution; resource admission is
        # independently exercised with low-space and ENOSPC controls.
        self.enterContext(patch("campaign_resources.host_snapshot", side_effect=healthy_host))
        self.enterContext(patch("campaign_resources.snapshot", return_value=[
            {"device": 1, "path": "/fixture", "free_bytes": 10 * 1024**3}]))

    def test_stable_prompt_paths_keep_each_arm_identical_across_workspaces_and_compilers(self):
        task = Path("benchmarks/cli-tokens-v1/candidate")
        baseline = Path("/fixture/baseline/worktree")
        candidate = Path("/fixture/candidate/worktree")
        baseline_compiler = Path("/fixture/baseline/bin/semaprax")
        candidate_compiler = Path("/fixture/candidate/bin/semaprax")
        for arm in ("semaprax", "typescript"):
            with self.subTest(arm=arm):
                stable = {"stable_prompt_paths": True}
                first = codex_campaign.trial_prompt(
                    stable, arm, baseline, baseline / task, baseline_compiler)
                second = codex_campaign.trial_prompt(
                    stable, arm, candidate, candidate / task, candidate_compiler)
                self.assertEqual(first, second)
                self.assertIn(f"under `{task}`", first)
                self.assertIn("named by `$SEMAPRAX_BIN`", first)
                self.assertNotIn("/fixture/", first)
                historical = codex_campaign.trial_prompt(
                    {}, arm, baseline, baseline / task, baseline_compiler)
                self.assertIn(f"under `{baseline / task}`", historical)
                self.assertIn(f"at `{baseline_compiler}`", historical)

    def compiler_build_settings(self, root, binary):
        binary_sha256 = codex_campaign.common.digest(binary)
        log = root / "build.log"
        log.write_text("cargo build completed\n", encoding="utf-8")
        receipt = root / "compiler-build.json"
        receipt.write_text(json.dumps({
            "schema": codex_campaign.COMPILER_BUILD_RECEIPT_SCHEMA,
            "compiler_source_commit": "a" * 40,
            "compiler_binary_sha256": binary_sha256,
            "build_command": ["cargo", "build", "--locked"],
            "build_log": {"path": "build.log", "sha256": codex_campaign.common.digest(log)},
        }), encoding="utf-8")
        return {"compiler_source_commit": "a" * 40, "source_binary_sha256": binary_sha256,
                "compiler_build_receipt": codex_campaign._compiler_build_receipt(
                    receipt, "a" * 40, binary_sha256), "build_log": log}

    def test_compiler_drift_refuses_before_worktree_or_paid_dispatch(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            binary = root / "semaprax"
            binary.write_bytes(b"planned compiler")
            settings = {"source_binary_sha256": codex_campaign.common.digest(binary)}
            self.assertIsNone(codex_campaign.common.require_compiler_binding(settings, binary))
            binary.write_bytes(b"changed compiler")
            calls = [lambda: codex_campaign.launch_calibration(root, root / "artifacts", "a" * 40, settings, binary)]
            calls.extend(lambda arm=arm: codex_campaign.launch_trial(root, root / "artifacts", "a" * 40,
                {"arm": arm, "number": 1}, settings, binary) for arm in codex_campaign.ARMS)
            with patch.object(codex_campaign.legacy, "add_seed_worktree") as worktree, \
                patch.object(codex_campaign, "run_codex") as paid:
                for launch in calls:
                    row = launch()
                    self.assertEqual(row["status"], "failed")
                    self.assertTrue(row["runner_error"])
                    self.assertIn("compiler binary differs", row["failure"])
                worktree.assert_not_called()
                paid.assert_not_called()
            self.assertEqual({path.name for path in (root / "artifacts").iterdir()}, {"resource-receipts"})

    def test_compiler_binding_rejects_stale_qualification_source_or_binary(self):
        with tempfile.TemporaryDirectory() as directory:
            binary = Path(directory) / "semaprax"
            binary.write_bytes(b"planned compiler")
            digest = codex_campaign.common.digest(binary)
            settings = {"source_binary_sha256": digest, "compiler_source_commit": "a" * 40,
                        "qualification": {"compiler_source_commit": "a" * 40,
                                          "compiler_binary_sha256": digest}}
            self.assertIsNone(codex_campaign.common.require_compiler_binding(settings, binary))
            for field, stale in (("compiler_source_commit", "b" * 40),
                                 ("compiler_binary_sha256", "b" * 64)):
                with self.subTest(field=field):
                    changed = {**settings, "qualification": {**settings["qualification"], field: stale}}
                    with self.assertRaisesRegex(ValueError, "differs from qualification evidence"):
                        codex_campaign.common.require_compiler_binding(changed, binary)

    def test_compiler_build_receipt_binds_command_log_source_and_binary_before_dispatch(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory).resolve(strict=True)
            binary = root / "semaprax"
            binary.write_bytes(b"planned compiler")
            settings = self.compiler_build_settings(root, binary)
            self.assertIsNone(codex_campaign.require_compiler_build_receipt(settings, binary))
            settings["build_log"].write_text("changed build log\n", encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "build log hash differs"):
                codex_campaign.require_compiler_build_receipt(settings, binary)

    def test_compiler_build_receipt_rejects_oversize_and_symlinked_inputs_before_reading(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory).resolve(strict=True)
            binary = root / "semaprax"
            binary.write_bytes(b"planned compiler")
            settings = self.compiler_build_settings(root, binary)
            source, binary_sha256 = settings["compiler_source_commit"], settings["source_binary_sha256"]
            oversized = root / "oversized-receipt.json"
            oversized.write_bytes(b" " * (codex_campaign.MAX_COMPILER_BUILD_RECEIPT_BYTES + 1))
            with self.assertRaisesRegex(ValueError, "exceeds"):
                codex_campaign._compiler_build_receipt(oversized, source, binary_sha256)
            receipt_path = Path(settings["compiler_build_receipt"]["receipt_path"])
            receipt_link = root / "receipt-link.json"
            parent_link = root / "receipt-parent"
            log_link = root / "build-link.log"
            try:
                receipt_link.symlink_to(receipt_path)
                parent_link.symlink_to(root, target_is_directory=True)
                log_link.symlink_to(settings["build_log"])
            except OSError:
                self.skipTest("this platform does not permit test symlinks")
            with self.assertRaisesRegex(ValueError, "symlink"):
                codex_campaign._compiler_build_receipt(receipt_link, source, binary_sha256)
            with self.assertRaisesRegex(ValueError, "symlink"):
                codex_campaign._compiler_build_receipt(parent_link / receipt_path.name, source, binary_sha256)
            receipt = json.loads(receipt_path.read_text(encoding="utf-8"))
            receipt["build_log"]["path"] = log_link.name
            receipt_path.write_text(json.dumps(receipt), encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "symlink"):
                codex_campaign._compiler_build_receipt(receipt_path, source, binary_sha256)

    def test_calibration_rechecks_compiler_after_workspace_preparation(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory).resolve(strict=True)
            binary = root / "semaprax"
            binary.write_bytes(b"planned compiler")
            settings = self.compiler_build_settings(root, binary)
            def mutate_during_preparation(*_):
                binary.write_bytes(b"changed compiler")
            with patch.object(codex_campaign.legacy, "add_seed_worktree", side_effect=mutate_during_preparation), \
                 patch.object(codex_campaign, "run_codex") as paid:
                row = codex_campaign.launch_calibration(root, root / "artifacts", "a" * 40, settings, binary)
                self.assertEqual(row["status"], "failed")
                self.assertTrue(row["runner_error"])
                self.assertIn("compiler binary differs", row["failure"])
                paid.assert_not_called()

    def test_exec_parser_keeps_cached_as_subset_and_tools_are_not_turns(self):
        events = [
            {"type": "thread.started", "thread_id": "thread-a"},
            {"type": "item.completed", "item": {"type": "command_execution"}},
            {"type": "item.completed", "item": {"type": "command_execution"}},
            {"type": "item.completed", "item": {"type": "agent_message", "text": "first\u2028second"}},
            {"type": "turn.completed", "usage": {"input_tokens": 100, "cached_input_tokens": 30,
                "cache_write_input_tokens": 2, "output_tokens": 7, "reasoning_output_tokens": 3}},
        ]
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "stream.jsonl"
            path.write_text("\n".join(json.dumps(event, ensure_ascii=False) for event in events) + "\n")
            observed = codex_campaign.parse_exec_jsonl(path)
        self.assertEqual(observed["final_turn_usage"]["input_tokens"], 100)
        self.assertEqual(observed["final_turn_usage"]["cached_input_tokens"], 30)
        self.assertEqual(observed["invalid_stream_lines"], 0)
        self.assertEqual(observed["codex_outer_turns"], 1)
        self.assertEqual(observed["tool_item_counts"], {"command_execution": 2, "agent_message": 1})
        self.assertIsNone(observed["model_observed"])
        self.assertIsNone(observed["stable_context_tokens"])

    def test_trace_deduplicates_by_response_and_reconciles_final_usage(self):
        final = {"final_turn_usage": {"input_tokens": 100, "cached_input_tokens": 30,
                 "cache_write_input_tokens": 2, "output_tokens": 7, "reasoning_output_tokens": 3}}
        events = [
            {"type": "turn_context", "payload": {"model": "gpt-6.1-sol", "effort": "medium"}},
            {"type": "token_usage_record", "payload": {"response_id": "r1", "usage": final["final_turn_usage"]}},
            {"type": "token_usage_record", "payload": {"response_id": "r1", "usage": final["final_turn_usage"]}},
            {"type": "event_msg", "payload": {"type": "token_count", "info": {"model_context_window": 258400}}},
        ]
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "rollout.jsonl"
            path.write_text("\n".join(json.dumps(event) for event in events) + "\n")
            observed = codex_campaign.trace_usage(final, path)
        self.assertTrue(observed["reconciled"])
        self.assertEqual(observed["model_request_count"], 1)
        self.assertEqual(observed["model_observed"], "gpt-6.1-sol")
        self.assertEqual(observed["model_context_window"], 258400)

    def test_trace_rejects_malformed_rollout_line_even_when_usage_matches(self):
        usage = {"input_tokens": 100, "cached_input_tokens": 30,
                 "cache_write_input_tokens": 2, "output_tokens": 7,
                 "reasoning_output_tokens": 3}
        events = [
            {"type": "turn_context", "payload": {"model": "gpt-6.1-sol", "effort": "medium"}},
            {"type": "token_usage_record", "payload": {"response_id": "r1", "usage": usage}},
        ]
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "rollout.jsonl"
            path.write_text("\n".join([*(json.dumps(event) for event in events), "{malformed"]))
            observed = codex_campaign.trace_usage({"final_turn_usage": usage}, path)
        self.assertFalse(observed["reconciled"])
        self.assertEqual(observed["rollout_malformed_lines"], 1)
        self.assertEqual(observed["rollout_orphan_usage_records"], 0)
        self.assertEqual(observed["model_requests"], [])

    def test_trace_rejects_orphan_usage_record_even_when_totals_match(self):
        usage = {"input_tokens": 100, "cached_input_tokens": 30,
                 "cache_write_input_tokens": 2, "output_tokens": 7,
                 "reasoning_output_tokens": 3}
        events = [
            {"type": "turn_context", "payload": {"model": "gpt-6.1-sol", "effort": "medium"}},
            {"type": "token_usage_record", "payload": {"response_id": "r1", "usage": usage}},
            {"type": "token_usage_record", "payload": {"usage": {key: 0 for key in usage}}},
        ]
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "rollout.jsonl"
            path.write_text("\n".join(json.dumps(event) for event in events) + "\n")
            observed = codex_campaign.trace_usage({"final_turn_usage": usage}, path)
        self.assertFalse(observed["reconciled"])
        self.assertEqual(observed["rollout_malformed_lines"], 0)
        self.assertEqual(observed["rollout_orphan_usage_records"], 1)
        self.assertEqual(observed["model_requests"], [])

    def test_multi_request_uses_response_usage_not_cumulative_turn_totals(self):
        def counts(n):
            return {"input_tokens": n, "cached_input_tokens": n // 2,
                    "cache_write_input_tokens": 0, "output_tokens": n // 10, "reasoning_output_tokens": 0}
        events = [{"type": "turn_context", "payload": {"model": "gpt-6.1-sol", "effort": "medium"}},
                  {"type": "token_usage_record", "payload": {"response_id": "r1", "usage": counts(100), "turn_token_usage": counts(100)}},
                  {"type": "token_usage_record", "payload": {"response_id": "r2", "usage": counts(200), "turn_token_usage": counts(300)}}]
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "rollout.jsonl"
            path.write_text("\n".join(json.dumps(e) for e in events))
            result = codex_campaign.trace_usage({"final_turn_usage": counts(300)}, path)
        self.assertTrue(result["reconciled"])
        self.assertEqual(result["model_request_count"], 2)
        self.assertEqual(result["legacy_net_input_tokens"], 100)
        self.assertEqual(result["request_usage_sum"]["input_tokens"], 300)

    def test_task_rollout_ignores_unrelated_sessions_and_binds_cwd(self):
        thread = "01a118e1-0017-78d0-8c6f-2e391487cbc3"
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory); workspace = root / "worktree"; workspace.mkdir()
            owned = root / f"rollout-{thread}.jsonl"
            owned.write_text(json.dumps({"type": "session_meta", "payload": {
                "id": thread, "cwd": str(workspace), "creator_account_id": "private"}}) + "\n")
            (root / "unrelated.jsonl").write_text("not our session")
            output = root / "copy.jsonl"
            self.assertEqual(codex_campaign.copy_task_rollout([thread], workspace, output, root), output)
            self.assertNotIn("private", output.read_text())
            self.assertIsNone(codex_campaign.copy_task_rollout([thread], root, output, root))
        self.assertIsNone(codex_campaign._usage({"input_tokens": True})["input_tokens"])

    def test_command_disables_the_same_features_for_each_arm(self):
        command = codex_campaign.codex_command("write it")
        self.assertEqual(command[:3], ["codex", "exec", "--json"])
        self.assertIn("--ignore-user-config", command)
        self.assertIn("--ignore-rules", command)
        self.assertEqual([command[index + 1] for index, value in enumerate(command) if value == "--disable"],
                         ["apps", "plugins", "memories", "multi_agent", "skill_search"])
        self.assertNotIn("HOME", " ".join(command))

    def test_price_requires_each_request_and_does_not_double_count_cache(self):
        price = codex_campaign.list_price_estimate([{"usage": {
            "input_tokens": 100, "cached_input_tokens": 30, "cache_write_input_tokens": 2,
            "output_tokens": 7, "reasoning_output_tokens": 3,
        }}])
        self.assertEqual(price["standard_short_context_api_equivalent_usd"], 0.000214)
        self.assertEqual(price["cache_write_tokens"], 2)
        self.assertIsNone(codex_campaign.list_price_estimate([])["standard_short_context_api_equivalent_usd"])

    def test_capabilities_is_help_only(self):
        with patch("codex_campaign.subprocess.run") as run:
            run.return_value.returncode = 0
            run.return_value.stdout = "--json --model --sandbox --ignore-user-config --ignore-rules --disable --config"
            run.return_value.stderr = ""
            result = codex_campaign.capabilities("fixture-codex")
        self.assertEqual(run.call_args.args[0], ["fixture-codex", "exec", "--help"])
        self.assertEqual(result["status"], "ready")

    def test_harness_source_snapshot_copies_and_hashes_exact_closure(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            artifacts = root / "future-campaign"
            artifacts.mkdir()
            prior = root / "round5" / "campaign.json"
            prior.parent.mkdir()
            prior.write_bytes(b"saved round five bytes\n")
            prior_before = prior.read_bytes()

            inventory = codex_campaign.harness_source_inventory()
            snapshot = codex_campaign.snapshot_harness_sources(
                codex_campaign.REPO, artifacts, inventory, "frozen-spec-seed-hash",
            )

            self.assertEqual(set(inventory), set(codex_campaign.HARNESS_SOURCE_FILES))
            self.assertIn("benchmarks/codex_accounting.py", inventory)
            imported_helpers = {
                "benchmarks/cli_typescript_bootstrap.py": codex_campaign.ts_bootstrap,
                "benchmarks/webapp-tokens-v2/dependency_bundle.py": codex_campaign.ts_bootstrap._deps,
            }
            for relative, module in imported_helpers.items():
                actual = Path(module.__file__).read_bytes()
                self.assertEqual(inventory[relative], hashlib.sha256(actual).hexdigest())
                self.assertEqual((artifacts / "harness-source" / relative).read_bytes(), actual)
            self.assertEqual(snapshot["files_sha256"], inventory)
            copied = artifacts / "harness-source"
            copied_files = {
                path.relative_to(copied).as_posix()
                for path in copied.rglob("*") if path.is_file()
            }
            self.assertEqual(copied_files, {*codex_campaign.HARNESS_SOURCE_FILES, "manifest.json"})
            for relative, expected_hash in inventory.items():
                self.assertEqual(
                    hashlib.sha256((copied / relative).read_bytes()).hexdigest(),
                    expected_hash,
                )
            manifest = json.loads((copied / "manifest.json").read_text())
            self.assertEqual(manifest, snapshot)
            self.assertEqual(manifest["frozen_spec"]["sha256"], "frozen-spec-seed-hash")
            self.assertEqual(prior.read_bytes(), prior_before)

    def test_typescript_import_drift_or_absence_refuses_campaign_snapshot(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            repo = root / "repo"
            for relative in codex_campaign.HARNESS_SOURCE_FILES:
                target = repo / relative
                target.parent.mkdir(parents=True, exist_ok=True)
                target.write_bytes((codex_campaign.REPO / relative).read_bytes())
            inventory = codex_campaign.harness_source_inventory(repo)
            helpers = (
                "benchmarks/cli_typescript_bootstrap.py",
                "benchmarks/webapp-tokens-v2/dependency_bundle.py",
            )
            for index, relative in enumerate(helpers):
                path = repo / relative
                before = path.read_bytes()
                for failure in ("drift", "missing"):
                    with self.subTest(helper=relative, failure=failure):
                        artifacts = root / f"campaign-{index}-{failure}"
                        if failure == "drift":
                            path.write_bytes(before + b"\n# unplanned helper drift\n")
                            message = "source changed after the immutable plan"
                        else:
                            path.unlink()
                            message = "source is not a regular file"
                        with self.assertRaisesRegex(ValueError, message):
                            codex_campaign.snapshot_harness_sources(
                                repo, artifacts, inventory, "frozen-spec-seed-hash",
                            )
                        self.assertFalse(artifacts.exists())
                        path.write_bytes(before)
                        self.assertEqual(codex_campaign.harness_source_inventory(repo), inventory)


if __name__ == "__main__":
    unittest.main()
