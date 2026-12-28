#!/usr/bin/env bash
# Run in the pinned, single-job OPT checkout after fetching locked dependencies.
set -euo pipefail
cases=(
  manifest_hints::malformed_identity_spans_match_direct_and_transitive_project_checks
  manifest_hints::missing_module_uses_only_exact_explicit_identity_evidence
  command_policy_cli::command_policy_cli_early_stderr_and_late_stdout_settle_together
  standard_library::byte_spans::byte_spans_execute_on_all_three_backends
  owned_bytes_npm::legacy_project_v3_wasm_projection_remains_byte_pinned
  owned_bytes_npm::legacy_project_v3_leaf_guards_cover_reentry_and_exclude_mixed_modules
  byte_outcome_helpers::public_word_matches_run_real_library_exports_with_fixed_scratch_and_status
  byte_outcome_helpers::public_word_matches_refuse_storage_escape_guards_and_other_sources
  byte_outcome_helpers::a_byte_export_calls_helpers_with_an_authored_option
)
log="$RUNNER_TEMP/opt-0.log"
cargo test --offline --locked --color never -p semaprax --test project --test useful_data --no-fail-fast -- --exact "${cases[@]}" --test-threads=1 --show-output --format pretty 2>&1 | tee "$log"
for name in "${cases[@]}"; do
  test "$(grep -Fxc "test $name ... ok" "$log")" = 1
done
