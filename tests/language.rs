//! Source-level language semantics: scalars, records, variants, generics,
//! patterns and matching, mutation, ownership, control flow, and the widened
//! Copy-scalar surface as it reaches the interop, interpreter, schema,
//! property-generation, and public Wasm scalar export projections.
//!
//! One harness binary for the language surface itself, as opposed to a
//! subsystem such as the graph, the HIR, or a backend. Each module below was
//! its own integration test binary, and every one statically linked the whole
//! compiler, so this family cost thirty-four executables to express one
//! subject.
//!
//! Module names drop the `_v1` suffix, which marks a first and only revision;
//! `string_ops_v1` and `string_ops_v2` keep theirs because both revisions are
//! present and the bare stem would be ambiguous.
//!
//! `mod` in a test crate root resolves against `tests/`, so each module names
//! its file explicitly.

#[path = "support/backend_tools.rs"]
mod backend_tools;
#[path = "language/call_sugar.rs"]
mod call_sugar;
#[path = "language/casts.rs"]
mod casts;
#[path = "language/checked_bounds.rs"]
mod checked_bounds;
#[path = "language/command_exit_status_v1.rs"]
mod command_exit_status_v1;
#[path = "language/declaration_sugar.rs"]
mod declaration_sugar;
#[path = "language/file_defaults.rs"]
mod file_defaults;
#[path = "support/native_names.rs"]
mod native_names;
#[path = "support/native_probe.rs"]
mod native_probe;
#[path = "support/node_probe.rs"]
mod node_probe;
#[path = "language/outcome_field_assignment.rs"]
mod outcome_field_assignment;
#[path = "language/parameter_modes.rs"]
mod parameter_modes;
#[path = "language/pattern_sugar.rs"]
mod pattern_sugar;
#[path = "support/plain_graph.rs"]
mod plain_graph;
#[path = "language/prelude_shorthand.rs"]
mod prelude_shorthand;
#[path = "language/probes.rs"]
mod probes;
#[path = "language/receiver_class_routes.rs"]
mod receiver_class_routes;
#[path = "support/report.rs"]
mod report_support;
#[path = "language/resolved_expr_children.rs"]
mod resolved_expr_children;
#[path = "language/returned_operands.rs"]
mod returned_operands;
#[path = "language/returned_parameters.rs"]
mod returned_parameters;
#[path = "language/self_tail_calls.rs"]
mod self_tail_calls;
#[path = "support/temp_dir.rs"]
mod temp_dir;
#[path = "support/temp_source.rs"]
mod temp_source;
#[path = "language/test_assertions.rs"]
mod test_assertions;

#[path = "language/automatic_callees.rs"]
mod automatic_callees;
#[path = "language/automatic_projection.rs"]
mod automatic_projection;
#[path = "language/borrowed_str_equality.rs"]
mod borrowed_str_equality;
#[path = "language/borrowed_text_byte_at.rs"]
mod borrowed_text_byte_at;
#[path = "language/byte_option_annotation.rs"]
mod byte_option_annotation;
#[path = "language/byte_outcomes.rs"]
mod byte_outcomes;
#[path = "language/byte_slice_for_traversal.rs"]
mod byte_slice_for_traversal;
#[path = "language/byte_widening.rs"]
mod byte_widening;
#[path = "language/character_scalars.rs"]
mod character_scalars;
#[path = "language/checked_literal_format.rs"]
mod checked_literal_format;
#[path = "language/class_declarations.rs"]
mod class_declarations;
#[path = "language/class_functions.rs"]
mod class_functions;
#[path = "language/class_inheritance.rs"]
mod class_inheritance;
#[path = "language/collection_law_pack.rs"]
mod collection_law_pack;
#[path = "language/control_flow.rs"]
mod control_flow;
#[path = "language/conversions.rs"]
mod conversions;
#[path = "language/copy_equality.rs"]
mod copy_equality;
#[path = "support/copy_payloads.rs"]
mod copy_payloads;
#[path = "language/copy_scalar_payloads.rs"]
mod copy_scalar_payloads;
#[path = "language/copy_try_engines.rs"]
mod copy_try_engines;
#[path = "language/copy_try_owned.rs"]
mod copy_try_owned;
#[path = "language/explicit_mutation.rs"]
mod explicit_mutation;
#[path = "language/field_mutation.rs"]
mod field_mutation;
#[path = "language/first_tries.rs"]
mod first_tries;
#[path = "language/flat_chains.rs"]
mod flat_chains;
#[path = "language/floating_point_scalars.rs"]
mod floating_point_scalars;
#[path = "language/for_mutable_source.rs"]
mod for_mutable_source;
#[path = "language/foreign_functions.rs"]
mod foreign_functions;
#[path = "language/foreign_syntax_hints.rs"]
mod foreign_syntax_hints;
#[path = "language/general_loop_match.rs"]
mod general_loop_match;
#[path = "language/generic_argument_inference.rs"]
mod generic_argument_inference;
#[path = "language/generic_functions.rs"]
mod generic_functions;
#[path = "language/generic_record_outcomes.rs"]
mod generic_record_outcomes;
#[path = "language/generic_records.rs"]
mod generic_records;
#[path = "language/generic_variants.rs"]
mod generic_variants;
#[path = "language/guarded_copy_variants.rs"]
mod guarded_copy_variants;
#[path = "language/i32_scalars.rs"]
mod i32_scalars;
#[path = "language/indexed_byte_loops_v2.rs"]
mod indexed_byte_loops_v2;
#[path = "language/inferred_spellings.rs"]
mod inferred_spellings;
#[path = "language/integer_profiles.rs"]
mod integer_profiles;
#[path = "language/internal_refusals.rs"]
mod internal_refusals;
#[path = "language/interop_scalar_widen.rs"]
mod interop_scalar_widen;
#[path = "language/interpreter_scalar_widen.rs"]
mod interpreter_scalar_widen;
#[path = "language/let_exits.rs"]
mod let_exits;
#[path = "language/list_chains.rs"]
mod list_chains;
#[path = "language/list_syntax.rs"]
mod list_syntax;
#[path = "language/loop_command_input_v1.rs"]
mod loop_command_input_v1;
#[path = "language/loop_copy_values.rs"]
mod loop_copy_values;
#[path = "language/loop_method_calls.rs"]
mod loop_method_calls;
#[path = "language/map_collections_v2.rs"]
mod map_collections_v2;
#[path = "language/map_syntax.rs"]
mod map_syntax;
#[path = "language/match_mode_graph_v21.rs"]
mod match_mode_graph_v21;
#[path = "language/match_modes_syntax.rs"]
mod match_modes_syntax;
#[path = "language/method_calls.rs"]
mod method_calls;
#[path = "language/native_if_string_temporaries.rs"]
mod native_if_string_temporaries;
#[path = "language/nested_patterns.rs"]
mod nested_patterns;
#[path = "language/option_ok_or.rs"]
mod option_ok_or;
#[path = "language/option_try_semantics.rs"]
mod option_try_semantics;
#[path = "language/owned_bounded_box_v1.rs"]
mod owned_bounded_box_v1;
#[path = "language/owned_bounded_vec_v1.rs"]
mod owned_bounded_vec_v1;
#[path = "language/owned_byte_buffer_v1.rs"]
mod owned_byte_buffer_v1;
#[path = "language/owned_match.rs"]
mod owned_match;
#[path = "language/owned_match_handoffs.rs"]
mod owned_match_handoffs;
#[path = "language/owned_postcondition_results.rs"]
mod owned_postcondition_results;
#[path = "language/owned_prelude_loops.rs"]
mod owned_prelude_loops;
#[path = "language/owned_prelude_strings.rs"]
mod owned_prelude_strings;
#[path = "language/owned_record_outcomes.rs"]
mod owned_record_outcomes;
#[path = "language/owned_record_updates.rs"]
mod owned_record_updates;
#[path = "language/owned_result_variants.rs"]
mod owned_result_variants;
#[path = "language/owned_string_loops_v1.rs"]
mod owned_string_loops_v1;
#[path = "language/owned_string_loops_v2.rs"]
mod owned_string_loops_v2;
#[path = "language/owner_arms.rs"]
mod owner_arms;
#[path = "language/ownership.rs"]
mod ownership;
#[path = "language/ownership_control_flow.rs"]
mod ownership_control_flow;
#[path = "language/ownership_help.rs"]
mod ownership_help;
#[path = "language/owning_record_outcomes.rs"]
mod owning_record_outcomes;
#[path = "language/payload_free_variants.rs"]
mod payload_free_variants;
#[path = "language/print_calls.rs"]
mod print_calls;
#[path = "language/printing_programs.rs"]
mod printing_programs;
#[path = "language/printing_web.rs"]
mod printing_web;
#[path = "language/println.rs"]
mod println;
#[path = "language/project_missing_import.rs"]
mod project_missing_import;
#[path = "language/property_data.rs"]
mod property_data;
#[path = "language/property_widen.rs"]
mod property_widen;
#[path = "language/range_for.rs"]
mod range_for;
#[path = "language/reads_beside_views.rs"]
mod reads_beside_views;
#[path = "language/record_invariants.rs"]
mod record_invariants;
#[path = "language/record_patterns.rs"]
mod record_patterns;
#[path = "language/record_variant_members.rs"]
mod record_variant_members;
#[path = "language/record_vec_traversal.rs"]
mod record_vec_traversal;
#[path = "language/records_semantics.rs"]
mod records_semantics;
#[path = "language/records_syntax.rs"]
mod records_syntax;
#[path = "language/recursive_variants.rs"]
mod recursive_variants;
#[path = "language/refused_spelling_help.rs"]
mod refused_spelling_help;
#[path = "language/refutable_match.rs"]
mod refutable_match;
#[path = "language/resource_lifecycle.rs"]
mod resource_lifecycle;
#[path = "language/result_try_semantics.rs"]
mod result_try_semantics;
#[path = "language/scalar_match_records.rs"]
mod scalar_match_records;
#[path = "language/schema_scalar_widen.rs"]
mod schema_scalar_widen;
#[path = "language/signed_minimum_literals.rs"]
mod signed_minimum_literals;
#[path = "language/stable_id_nul.rs"]
mod stable_id_nul;
#[path = "language/statement_if.rs"]
mod statement_if;
#[path = "language/statement_match.rs"]
mod statement_match;
#[path = "language/std_collections_vec_wrappers.rs"]
mod std_collections_vec_wrappers;
#[path = "language/streamed_output.rs"]
mod streamed_output;
#[path = "language/string_branch_results.rs"]
mod string_branch_results;
#[path = "language/string_collections_v1.rs"]
mod string_collections_v1;
#[path = "language/string_numeric_text.rs"]
mod string_numeric_text;
#[path = "language/string_ops_v1.rs"]
mod string_ops_v1;
#[path = "language/string_ops_v2.rs"]
mod string_ops_v2;
#[path = "language/string_plus.rs"]
mod string_plus;
#[path = "language/string_replacement.rs"]
mod string_replacement;
#[path = "language/string_scalars.rs"]
mod string_scalars;
#[path = "language/structural_list_match.rs"]
mod structural_list_match;
#[path = "language/text_contracts.rs"]
mod text_contracts;
#[path = "language/text_exits.rs"]
mod text_exits;
#[path = "language/text_for.rs"]
mod text_for;
#[path = "language/text_toolkit_v1.rs"]
mod text_toolkit_v1;
#[path = "language/text_views.rs"]
mod text_views;
#[path = "language/try_then_owned.rs"]
mod try_then_owned;
#[path = "language/tuple_match.rs"]
mod tuple_match;
#[path = "language/tuples.rs"]
mod tuples;
#[path = "language/u8_scalars.rs"]
mod u8_scalars;
#[path = "support/variant_members.rs"]
mod variant_members;
#[path = "language/variants_semantics.rs"]
mod variants_semantics;
#[path = "language/vec_for_traversal.rs"]
mod vec_for_traversal;
#[path = "language/verifier_hints.rs"]
mod verifier_hints;
#[path = "language/wasm_scalar_export_widen.rs"]
mod wasm_scalar_export_widen;
#[path = "language/while_loops.rs"]
mod while_loops;

#[path = "language/generic_owned_result.rs"]
mod generic_owned_result;

#[path = "language/generic_explicit_forwarding.rs"]
mod generic_explicit_forwarding;

#[path = "language/generic_record_composition_next.rs"]
mod generic_record_composition_next;

#[path = "language/generic_multi_owner_next.rs"]
mod generic_multi_owner_next;

#[path = "language/generic_collections_next.rs"]
mod generic_collections_next;

#[path = "language/generic_authored_variants_next.rs"]
mod generic_authored_variants_next;

#[path = "language/function_values.rs"]
mod function_values;
#[path = "language/function_values_backend.rs"]
mod function_values_backend;
#[path = "language/function_values_runtime.rs"]
mod function_values_runtime;

#[path = "language/effect_forwarding.rs"]
mod effect_forwarding;
#[path = "language/effect_pairs.rs"]
mod effect_pairs;
#[path = "language/function_values_generic.rs"]
mod function_values_generic;

#[path = "language/stream_text_command.rs"]
mod stream_text_command;

#[path = "language/owned_string_records_v1.rs"]
mod owned_string_records_v1;
#[path = "language/string_operand_reads.rs"]
mod string_operand_reads;
#[path = "language/string_ordering.rs"]
mod string_ordering;
#[path = "language/vec_pop.rs"]
mod vec_pop;
#[path = "language/wasm_host_memory.rs"]
mod wasm_host_memory;
#[path = "language/wasm_leaf_memory.rs"]
mod wasm_leaf_memory;
#[path = "language/wasm_read_windows.rs"]
mod wasm_read_windows;
#[path = "language/wasm_text_memory.rs"]
mod wasm_text_memory;
#[path = "language/wasm_vec_memory.rs"]
mod wasm_vec_memory;

#[path = "language/owned_text_loop_exits.rs"]
mod owned_text_loop_exits;

#[path = "language/generic_bodies.rs"]
mod generic_bodies;
#[path = "language/generic_borrowed_vectors.rs"]
mod generic_borrowed_vectors;
#[path = "language/generic_relay_collections.rs"]
mod generic_relay_collections;
#[path = "language/generic_type_arguments.rs"]
mod generic_type_arguments;
#[path = "language/owned_text_branch_updates.rs"]
mod owned_text_branch_updates;
#[path = "language/owned_vec_replacement.rs"]
mod owned_vec_replacement;

#[path = "language/cleanup_capacity.rs"]
mod cleanup_capacity;

#[path = "language/string_conditions.rs"]
mod string_conditions;

#[path = "language/wasm_text_toolkit_v1.rs"]
mod wasm_text_toolkit_v1;

#[path = "language/host_randomness.rs"]
mod host_randomness;
#[path = "language/web_command_input.rs"]
mod web_command_input;
#[path = "language/web_live_entries.rs"]
mod web_live_entries;

#[path = "language/wasm_map_collections_v2.rs"]
mod wasm_map_collections_v2;

#[path = "language/lexical_structured_exits.rs"]
mod lexical_structured_exits;

#[path = "language/owned_string_transfer.rs"]
mod owned_string_transfer;

#[path = "language/verified_native.rs"]
mod verified_native;
