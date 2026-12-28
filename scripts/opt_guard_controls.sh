#!/usr/bin/env bash
# Run in the pinned, single-job OPT checkout after fetching locked dependencies.
set -euo pipefail
cases=(
  literal_format::tests::helper_layout::generated::generated_worker_prepays_source_and_replays_against_authored_fields
  hir::private_capacity_contract_tests::format_worker::format_worker_index_matches_ordinary_resolution_and_pays_each_collision_and_split
  hir::private_capacity_contract_tests::format_worker::format_worker_index_rejects_malformed_inventory_without_overwriting_any_entry
  literal_format::tests::helper_layout::generated::retained::lowering::worker::image::original_inventory_builds_two_private_images_with_independent_plans_and_fuel
  literal_format::tests::helper_layout::generated::retained::lowering::worker::image::original_inventory_refuses_unpaired_source_computation_and_shadowing
  workspace_graph::expected_projection::shared_local_callees::modular_session::tests::all_old_source_entries_reconstruct_complete_558_without_reinterpreting_oracles
  workspace_graph::expected_projection::import_stub::core_proofs::tests::complete_original_receivers_and_all_literal_source_inverses_remain_byte_exact
  workspace_graph::expected_projection::prelude_forecast::tests::complete_receiving_sources_reconstruct_pinned_originals
  literal_format::tests::helper_layout::generated::retained::lowering::direct_tail_rebuilds_an_ordinary_call_with_funded_source_origins
  literal_format::tests::helper_layout::generated::retained::lowering::worker::tests::constructed_worker_retains_exact_typed_pieces_commits_and_oracle_fuel
  codegen::tests::scalar_c_output_matches_the_committed_pre_resource_template_baseline
  cache_codec::carriers::tests::scoped_pair_syntax_roundtrip_keeps_binding_and_rejects_unknown_tag
  codegen::native_scalar_runtime::tests::plain_scalar_runtime_preserves_checked_code_and_refuses_other_profiles
  codegen::native_emit::emission::validation_reuse_tests::ordinary_route_matches_complete_previous_emission_and_removes_one_validation
  codegen::native_emit::emission::validation_reuse_tests::hostile_hir_and_profile_diagnostics_keep_original_precedence
  codegen::native_emit::emission::validation_reuse_tests::initial_h006_refusal_is_unchanged_and_never_reaches_abi
  codegen::native_emit::emission::validation_reuse_tests::active_budget_removes_exactly_the_duplicate_validator_debits
  codegen::native_emit::emission::validation_reuse_tests::ordinary_receivers_replay_loan_inventory_cleanup_status_and_identity
  codegen::native_emit::emission::validation_reuse_tests::inherited_ordinary_provider_receipt_refuses_foreign_programs_and_selected_profiles
  codegen::native_emit::emission::validation_reuse_tests::candidate_staged_receipt_preserves_native_bytes_and_output_refusal
  codegen::native_emit::emission::validation_reuse_tests::candidate_staged_receipt_refuses_mutated_hir_before_emission
)
log="$RUNNER_TEMP/opt-2.log"
cargo test --offline --locked --color never -p semaprax --lib -- --exact "${cases[@]}" --test-threads=1 --nocapture --format pretty 2>&1 | tee "$log"
grep -Fq "test result: ok. ${#cases[@]} passed; 0 failed; 0 ignored;" "$log"
