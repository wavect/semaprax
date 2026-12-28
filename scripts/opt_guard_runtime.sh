#!/usr/bin/env bash
# Run in the pinned, single-job OPT checkout after fetching locked dependencies.
set -euo pipefail
cases=(
  casts::casts_out_of_range_fail_checked
  status_abi::native_entry_wrapper_preserves_arithmetic_failure_compatibility
  status_abi::native_scalar_status_out_abi_preserves_poison_and_exact_failures
  status_abi::native_status_arena_exhaustion_never_returns_a_language_token
  status_abi::loop_guards_match_complete_measured_translation_units
  printing_web::scoped_pair::pair_binding_compacts_in_order_and_keeps_comments_and_generated_names
  printing_web::scoped_pair::pair_binding_keeps_explicit_projections_and_other_discards_visible
  printing_web::scoped_pair::pair_binding_revalidates_edited_projections_and_new_readers
  printing_web::scoped_pair::pair_binding_preserves_multiple_uses_and_the_canonical_graph
  printing_web::scoped_pair::pair_binding_avoids_capture_and_respects_function_shadowing
  printing_web::scoped_pair::pair_binding_keeps_shape_checks_and_first_failure
  printing_web::scoped_pair::pair_binding_right_finishes_first_without_reordering_results_or_failures
)
log="$RUNNER_TEMP/opt-1.log"
cargo test --offline --locked --color never -p semaprax --test language --test native --no-fail-fast -- --exact "${cases[@]}" --test-threads=1 --show-output --format pretty 2>&1 | tee "$log"
for name in "${cases[@]}"; do
  test "$(grep -Fxc "test $name ... ok" "$log")" = 1
done
