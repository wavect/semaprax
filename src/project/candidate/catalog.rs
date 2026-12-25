//! Target-specific constructor discovery, never a validation receipt.

use serde_json::{json, Value};

use crate::ast::{ParamMode, Type};
use crate::diagnostic::Diagnostic;

use super::{capacity, invalid, parse_revision, wire, ProjectCandidate, MAX_CHANGES};

impl ProjectCandidate {
    /// Describes available intention constructors for this exact candidate.
    /// Payload-dependent legality is decided only by `apply`; this read-only
    /// catalogue does not claim that arbitrary payloads satisfy contracts or
    /// target profiles and supplies no source or publication authority.
    pub fn change_catalog(&self, target: &str) -> Result<String, Vec<Diagnostic>> {
        if target.len() > 4096 {
            return Err(capacity("change catalogue target exceeds its byte bound"));
        }
        if target.is_empty() || target.contains('\0') {
            return Err(invalid("change catalogue requires a stable ID"));
        }
        let programs = parse_revision(&self.revision)?;
        let selected = programs
            .iter()
            .flat_map(|program| &program.functions)
            .find(|function| function.stable_id == target);
        let (aggregates, projections, matches, updates, nominal_types, builtins, field_places) =
            match selected {
                Some(function) if function.explicit_id && function.type_parameters.is_empty() => {
                    let program = programs
                        .iter()
                        .find(|program| {
                            program
                                .functions
                                .iter()
                                .any(|item| item.stable_id == target)
                        })
                        .ok_or_else(|| invalid("aggregate discovery source is unavailable"))?;
                    (
                        super::intent::aggregate_constructors(&self.revision, program)?,
                        super::intent::aggregate_projections(&self.revision, program)?,
                        super::intent::aggregate_matches(&self.revision, program)?,
                        super::intent::aggregate_updates(&self.revision, program)?,
                        super::intent::nominal_types(&self.revision, program)?,
                        super::intent::builtin_constructors(&self.revision, program)?,
                        super::intent::field_places(&self.revision, program)?,
                    )
                }
                _ => (
                    Vec::new(),
                    Vec::new(),
                    Vec::new(),
                    Vec::new(),
                    Vec::new(),
                    Vec::new(),
                    Vec::new(),
                ),
            };
        let mut operations = Vec::<Value>::new();
        let mut parameters = Vec::<Value>::new();
        let mut reason = "target_is_not_a_supported_top_level_function";
        if let Some(function) = selected {
            reason = "target_requires_explicit_identity_supported_non_main_function";
            if function.explicit_id
                && !function.type_parameters.is_empty()
                && function.name != "main"
                && self.changes.len() < MAX_CHANGES
            {
                reason = "constructor_available_payload_requires_full_candidate_admission";
                operations.push(json!({
                    "kind":"rename_declaration", "required_fields":["kind","target","name"],
                    "generic_instances":"preserve_exact_retained_checked_hir",
                    "constraints":[
                        "explicit_authored_generic_template",
                        "new_identifier_max_128_bytes",
                        "different_display_name",
                        "no_call_binding_collision",
                        "preserve_stable_template_identity",
                        "preserve_exact_concrete_instance_identities_and_type_arguments",
                        "preserve_checked_template_instance_ownership_cleanup_and_loans",
                        "preserve_cross_module_import_aliases",
                        "full_project_replay",
                    ],
                    "nonclaims":["not_generic_signature_evolution","not_all_possible_instantiations","no_external_or_dynamic_consumer_compatibility","no_target_execution"],
                }));
            }
            if function.explicit_id
                && function.type_parameters.is_empty()
                && function.name != "main"
            {
                reason = "candidate_intention_limit_reached";
                if self.changes.len() < MAX_CHANGES {
                    reason = "constructor_available_payload_requires_full_candidate_admission";
                    let ordered_parameters =
                        super::intent::ordered_signature_parameters(&self.revision, function)?;
                    parameters = function
                        .params
                        .iter()
                        .enumerate()
                        .map(|(index, param)| {
                            let mut descriptor = json!({
                                "name":param.name,
                                "type":param.ty.to_string(),
                                "mode":match param.mode {
                                    ParamMode::Value=>"value", ParamMode::Own=>"own",
                                    ParamMode::Borrow=>"borrow", ParamMode::Shared=>"shared",
                                },
                            });
                            if let Some(Some(facts)) = ordered_parameters
                                .as_ref()
                                .and_then(|parameters| parameters.get(index))
                            {
                                // The admission seam owns ownership classification
                                // and exact source-to-HIR signature matching.
                                if let Some(facts) = facts.as_object() {
                                    descriptor.as_object_mut().unwrap().extend(facts.clone());
                                }
                            }
                            descriptor
                        })
                        .collect();
                    operations.push(json!({
                        "kind":"rename_declaration", "required_fields":["kind","target","name"],
                        "constraints":["new_identifier_max_128_bytes", "different_display_name", "no_call_binding_collision", "preserve_stable_identity"],
                    }));
                    let mut forms = vec![json!({
                        "selector":"append_parameters", "minimum":1, "maximum":16,
                        "item_fields":["name","type","argument"],
                        "new_parameter_types":["i64","i32","u8","usize","bool","char","f32","f64"],
                        "argument":"matching_typed_scalar_literal",
                        "evaluation_order":"original_arguments_unchanged_then_pure_literals",
                    })];
                    if ordered_parameters.is_some() {
                        let mut constraints = vec![
                            "existing_parameter_selected_at_most_once",
                            "existing_type_mode_preserved",
                            "scope_preserving_display_rename",
                            "own_bytes_retained_or_exactly_replaced_once",
                            "new_name_distinct_from_all_old_names",
                            "removed_parameters_must_not_remain_referenced",
                            "ordinary_ownership_cleanup_admission",
                        ];
                        if parameters
                            .iter()
                            .any(|parameter| parameter["type_provenance"]["ownership"] == "own")
                        {
                            constraints.push("checked_owning_parameters_retained_exactly_once");
                        }
                        if function
                            .params
                            .iter()
                            .any(|parameter| parameter.mode == ParamMode::Borrow)
                        {
                            constraints.push("borrowed_views_retained_exactly_once");
                        }
                        forms.push(json!({
                            "selector":"parameters", "minimum":0, "maximum":4096,
                            "existing_parameter_fields":["from"],
                            "existing_parameter_rename_fields":["from","name"],
                            "new_parameter_fields":["name","type","argument"],
                            "borrowed_parameter_fields":["name","borrow_from"],
                            "borrowed_parameter":{
                                "source":"authenticated_original_borrowed_view",
                                "admitted_views":["borrow str","borrow Slice<u8>"],
                                "caller_lowering":"reuse_exact_left_to_right_staged_view",
                                "root_provenance":"ordinary_full_project_loan_and_provenance_replay",
                                "source_must_be_retained_exactly_once":true,
                                "new_root_or_lifetime":false,
                            },
                            "owner_to_borrowed_slice_fields":["name","borrow_slice_from_owner"],
                            "owner_to_borrowed_str_fields":["name","borrow_str_from_owner"],
                            "owner_to_borrowed_slice":{
                                "source":"authenticated_original_own_Bytes_parameter",
                                "provider_use":"exactly_one unprojected bytes_as_slice builtin call",
                                "result":"borrow Slice<u8>",
                            },
                            "owner_to_borrowed_str":{
                                "source":"authenticated_original_bare_owning_String_parameter",
                                "provider_use":"exactly_one unprojected string_as_str builtin call",
                                "result":"borrow str",
                            },
                            "owner_to_borrowed_view":{
                                "source":"one_to_eight_distinct_authenticated_original_own_Bytes_or_own_String_parameters",
                                "maximum_replacements":8,
                                "provider_rewrite":"replace_authenticated_builtin_view_with_new_borrowed_parameter",
                                "contracts":"no_original_owner_reference",
                                "replacement_binding":"fresh_across_complete_candidate_lexical_inventory",
                                "caller_lowering":"stage_every_original_argument_left_to_right_then_derive_views_from_staged_owners_in_mapped_parameter_order",
                                "owner_cleanup":"caller_owned_ordinary_cleanup",
                                "mixed_owner_kinds":true,
                                "excludes":["additive_owner_alias","duplicate_or_cross_owner_alias","borrow_Bytes","projected_or_nested_owner","more_than_eight_owner_conversions","external_package_source_rewrite","target_or_runtime_support_widening"],
                                "full_project_replay":true,
                            },
                            "computed_parameter_fields":["name","type","argument_expression"],
                            "computed_argument":{
                                "constructor_schema":"semaprax.typed-expression.v1",
                                "place_scope":"original_target_parameter_names",
                                "evaluation_order":"after_all_original_arguments_in_computed_mapping_order",
                                "caller_bindings":"every_affected_caller_existing_bindings",
                                "nominal_type_selector":"nominal_types",
                                "type_bindings":"provider_and_every_affected_caller_existing_bindings",
                                "nominal_admission":"rebuilt_copy_sized_resource_free_no_drop_signature",
                                "admission":"full_candidate_revalidation",
                            },
                            "new_parameter_types":["i64","i32","u8","usize","bool","char","f32","f64"],
                            "argument":"matching_typed_scalar_literal",
                            "constraints":constraints,
                            "evaluation_order":"stage_every_original_argument_once_left_to_right_including_removed_arguments",
                        }));
                        if matches!(function.return_type, Type::Bytes | Type::String)
                            && function.requires.is_empty()
                            && function.ensures.is_empty()
                            && function.stable_id.as_str()
                                != self.revision.entry_program().entrypoint.as_str()
                            && function.stable_id.as_str()
                                != self.revision.test_program().entrypoint.as_str()
                            && !self
                                .revision
                                .manifest()
                                .web_exports()
                                .iter()
                                .any(|export| export == function.stable_id.as_str())
                        {
                            forms.push(json!({
                                "selector":"parameters+wrap_return",
                                "parameters":"same_closed_ordered_mapping_as_parameters_form",
                                "wrap_return_fields":["record","field"],
                                "wrap_return_selectors":{"record":"explicit_monomorphic_record_stable_id","field":"sole_explicit_field_stable_id"},
                                "admission":"whole_owning_Bytes_or_String_result_into_visible_resource_free_one_field_owner",
                                "provider_lowering":"construct_exact_wrapper_once_at_result_commit",
                                "caller_lowering":"project_and_move_exact_field_from_every_authenticated_local_body_call",
                                "constraints":["source_and_checked_hir_authenticated_before_mutation","no_contract_calls","no_entrypoint_or_manifest_export","at_least_one_local_caller","ordinary_cleanup_and_full_project_replay","no_external_consumer_migration_claim"]
                            }));
                        }
                    }
                    operations.push(json!({
                        "kind":"change_function_signature", "required_fields":["kind","target"],
                        "exactly_one_form":forms,
                        "constraints":["all_authenticated_callers_migrated", "preserve_return_type_unless_exact_owned_result_wrapper_selected", "full_project_profile_and_target_admission"],
                    }));
                    operations.push(json!({
                        "kind":"replace_function_body", "required_fields":["kind","target","body"],
                        "constructors":["i64","i32","u8","usize","bool","string","array_u8","char","f32","f64","place","binary","unary","if","call","let"],
                        "expression_nodes_maximum":4096, "expression_depth_maximum":64,
                        "constraints":["place_selects_existing_parameter_or_active_lexical_binding", "call_selects_accessible_stable_id", "expected_return_type", "declared_effect_budget", "contracts_ownership_cleanup_and_target_revalidation"],
                    }));
                    if matches!(
                        function.return_type,
                        Type::I64 | Type::I32 | Type::U8 | Type::Usize
                    ) {
                        operations.push(json!({
                            "kind":"repair_diagnostic", "required_fields":["kind","target","rejected_intent","repair_id"],
                            "repair_class":"retag_integer_literal_to_retained_return_type",
                            "selector_source":"candidate-attempt/repair-catalog",
                            "rejected_kind":"replace_function_body",
                            "constraints":["exact_rejected_target", "integer_literal_only", "fresh_rejected_attempt_and_repair_derivation", "exact_predecessor_bound_repair_id", "full_candidate_admission", "rebase_requires_rediscovery"],
                        }));
                    }
                    operations.push(json!({
                        "kind":"repair_diagnostic", "required_fields":["kind","target","rejected_intent","repair_id"],
                        "repair_class":"borrow_owned_byte_field_without_staging",
                        "selector_source":"attempt/repair-catalog",
                        "rejected_kind":"replace_function_body",
                        "constraints":["exact_rejected_target", "recorded_SPX-T266_diagnostic", "closed_builtin_byte_view_of_direct_lexical_field_projection", "fresh_rejected_attempt_and_repair_derivation", "exact_predecessor_bound_repair_id", "full_candidate_admission", "rebase_requires_rediscovery"],
                    }));
                    operations.push(json!({
                        "kind":"replace_expression", "required_fields":["kind","target","expression_id","replacement"],
                        "selector_source":"expression/catalog",
                        "constraints":["exact_revision_scoped_hir_expression", "unambiguous_source_expression", "body_region_only", "preserve_expected_type", "authenticated_lexical_scope", "full_candidate_revalidation"],
                    }));
                    if function
                        .requires
                        .len()
                        .saturating_add(function.ensures.len())
                        < 1024
                    {
                        operations.push(json!({
                            "kind":"add_contract", "required_fields":["kind","target","phase","predicate"],
                            "phases":["requires","ensures"],
                            "constraints":["append_one_predicate", "preserve_existing_predicate_order_and_content", "pure_boolean_predicate", "parameters_in_scope", "result_only_in_ensures", "full_candidate_revalidation"],
                        }));
                    }
                }
            }
            if function.explicit_id
                && function.type_parameters.is_empty()
                && function.name == "main"
                && self.changes.len() < MAX_CHANGES
            {
                reason = "constructor_available_payload_requires_full_candidate_admission";
                operations.push(json!({
                    "kind":"replace_expression", "required_fields":["kind","target","expression_id","replacement"],
                    "selector_source":"expression/catalog",
                    "constraints":["exact_revision_scoped_hir_expression", "unambiguous_source_expression", "body_region_only", "preserve_expected_type", "authenticated_lexical_scope", "full_candidate_revalidation"],
                }));
            }
            if function.explicit_id
                && function.type_parameters.is_empty()
                && self.changes.len() < MAX_CHANGES
            {
                operations.push(json!({
                    "kind":"add_declaration", "required_fields":["kind","target","declaration"],
                    "anchor":target, "placement":"append_function_in_anchor_module",
                    "nominal_type_selector":"nominal_types",
                    "nominal_owning_admission":"checked_candidate_owning_signature",
                    "type_declaration_forms":[
                        {"kind":"record","placement":"append_record_in_anchor_module","max_fields":64,"max_combined_identities":4096,"field_types":["i64","bool","i32","u8","usize","string","Bytes"],"nominal_type_selector":"nominal_types","field_type_admission":"checked_resource_free_field_type","requires_full_candidate_validation":true},
                        {"kind":"variant","placement":"append_variant_in_anchor_module","min_cases":1,"max_cases":64,"max_fields_per_case":64,"max_combined_identities":4096,"field_types":["i64","bool","i32","u8","usize","string","Bytes"],"nominal_type_selector":"nominal_types","field_type_admission":"checked_resource_free_field_type","requires_full_candidate_validation":true},
                    ],
                    "constraints":["globally_new_explicit_identity", "non_main_monomorphic_function", "unambiguous_module_namespace", "effects_within_anchor_budget_and_module_permits", "preserve_all_existing_declarations_and_exports", "full_candidate_revalidation"],
                }));
                operations.push(json!({
                    "kind":"extract_function", "required_fields":["kind","target","expression_id","new_id","new_name"],
                    "selector_source":"expression/catalog",
                    "capture_lanes":[
                        {"kind":"copy", "admission":"immutable_checked_sized_copy_values"},
                        {"kind":"single_local_owner", "types":["own Bytes","string"], "admission":"one_exact_whole_unprojected_body_local_consuming_occurrence", "helper_parameter":"owning_hir_boundary", "caller_action":"transfer_at_original_expression_position"}
                    ],
                    "constraints":["unique_authored_body_expression", "globally_new_explicit_identity", "compiler_derived_captures", "checked_sized_copy_captures", "checked_resource_free_copy_or_owned_result", "field_reads_capture_immutable_copy_root", "single_owner_capture_excludes_parameters_conditions_lazy_operators_contracts_entrypoints_exports_and_internal_owning_storage", "internally_created_resource_free_owners_only_in_nested_authored_blocks", "preserve_nested_block_cleanup_scope", "exact_owned_result_publication", "no_owned_pattern_bindings_or_assignments", "preserve_original_lazy_position_and_evaluation_order", "no_mutable_or_escaping_owned_captures", "no_borrowed_shared_projected_resource_or_multiple_owner_capture", "no_external_or_package_consumer_migration", "rebase_requires_unchanged_target_body_signature_effects_and_fresh_helper_identity", "full_candidate_revalidation"],
                }));
                let (destinations, extended_profile) =
                    super::movement::destinations(&self.revision, target)?;
                if !destinations.is_empty() {
                    let mut constraints = vec![
                        "distinct_existing_module",
                        "preserve_exact_stable_identity",
                        "migrate_authenticated_call_bindings_and_import_origins",
                        "preserve_checked_nominal_type_identities",
                        "migrate_authenticated_type_bindings",
                        "copy_values_only",
                        "preserve_manifest_exports_and_effect_budgets",
                        "full_candidate_revalidation",
                    ];
                    if extended_profile {
                        constraints[5] = "resource_free_owned_values_and_checked_internal_views";
                        constraints.extend([
                            "unchanged_import_admission_required",
                            "exact_checked_builtin_identity",
                            "full_source_ownership_replay",
                        ]);
                    }
                    operations.push(json!({
                        "kind":"move_declaration", "required_fields":["kind","target","destination"],
                        "destination_anchors":destinations,
                        "constraints":constraints,
                    }));
                }
            }
        }
        if self.changes.len() < MAX_CHANGES
            && selected.is_some_and(|function| {
                function.explicit_id
                    && function.type_parameters.is_empty()
                    && (!function.requires.is_empty() || !function.ensures.is_empty())
            })
        {
            operations.push(json!({
                "kind":"replace_contract_expression", "required_fields":["kind","target","expression_id","replacement"],
                "selector_source":"candidate/contract-expression-catalog", "phases":["requires","ensures"],
                "constraints":["exact_revision_scoped_hir_expression", "unambiguous_source_expression", "existing_contract_region_only", "preserve_expected_type_and_ownership", "authenticated_lexical_scope", "preserve_all_other_source", "full_candidate_revalidation"],
            }));
        }
        if self.changes.len() < MAX_CHANGES
            && selected.is_none()
            && super::type_rename::eligible(&self.revision, target)?
        {
            reason = "constructor_available_payload_requires_full_candidate_admission";
            if let Some(kind) = super::type_rename::member_kind(&self.revision, target)? {
                operations.push(json!({
                    "kind":"rename_declaration", "required_fields":["kind","target","name"],
                    "member_kind":kind,
                    "constraints":["explicit_source_owner_and_member_chain", "new_identifier_max_128_bytes", "different_display_name", "unambiguous_owner_member_namespace", "preserve_stable_identity_and_member_order", "preserve_import_aliases", "migrate_authenticated_member_occurrences", "full_candidate_revalidation"],
                }));
            } else {
                let owner = super::type_rename::owner_constraint(&self.revision, target)?;
                operations.push(json!({
                    "kind":"rename_declaration", "required_fields":["kind","target","name"],
                    "constraints":[owner, "new_identifier_max_128_bytes", "different_display_name", "unambiguous_type_namespace", "preserve_stable_identity_and_member_identities", "preserve_import_aliases", "migrate_authenticated_type_occurrences", "full_candidate_revalidation"],
                }));
            }
        }
        if self.changes.len() < MAX_CHANGES
            && super::record_field::eligible(&self.revision, target)?
        {
            reason = "constructor_available_payload_requires_full_candidate_admission";
            operations.push(json!({
                "kind":"add_record_field", "required_fields":["kind","target","field"],
                "field_fields":["id","name","type","default"], "field_types":["i64","bool","i32","u8","usize","string","Bytes"],
                "owning_field_lane":{"types":["string","Bytes"],"requires":"original_copy_sized_drop_free_resource_free_record_with_authenticated_constructor_and_no_target_record_patterns","transition":"copy_to_needs_drop","bytes_default":"fresh_bytes_copy_of_bounded_array"},
                "constraints":["globally_new_explicit_field_identity", "unique_field_name", "monomorphic_checked_sized_resource_free_record", "matching_bounded_literal_default", "append_default_after_existing_field_evaluations", "migrate_all_authenticated_constructors_and_scalar_exact_patterns", "preserve_existing_field_identities_and_projection_meaning", "fresh_owner_per_owning_constructor", "reject_target_patterns_for_owning_addition", "preserve_scalar_flags_or_authenticate_exact_owning_flag_transition", "revalidate_layout_ownership_cleanup_and_targets"],
            }));
        }
        if self.changes.len() < MAX_CHANGES
            && super::variant_case::eligible(&self.revision, target)?
        {
            reason = "constructor_available_payload_requires_full_candidate_admission";
            operations.push(json!({
                "kind":"add_variant_case", "required_fields":["kind","target","case"],
                "case_fields":["id","name","field"], "field_fields":["id","name","type"],
                "field_types":["Bytes"], "unsupported_field_types":["string"],
                "constraints":["explicit_monomorphic_originally_copy_drop_free_sized_resource_free_variant", "at_least_one_authenticated_existing_constructor", "no_exact_target_variant_patterns", "globally_fresh_case_and_field_ids_and_names", "append_declaration_case_only", "preserve_all_existing_cases_constructors_and_evaluation_order", "exact_retained_hir_case_prefix", "copy_to_needs_drop_resource_free_sized_transition", "full_candidate_native_wasm_interpreter_admission"],
            }));
        }
        if self.changes.len() < MAX_CHANGES {
            let protocols = super::interface::discover(&self.revision, target)?;
            if protocols
                .iter()
                .any(|protocol| protocol["complete_mapping_available"] == true)
            {
                operations.push(json!({
                    "kind":"implement_interface","required_fields":["kind","target","protocol","id","members"],
                    "optional_cross_module_fields":["destination"],
                    "member_fields":["method","implementation"],"discovery":"ProjectCandidate::interface_catalog",
                    "placement":"append_in_exact_declared_destination_module_with_canonical_dependency_imports",
                    "constraints":["explicit_project_monomorphic_record","explicit_project_protocol_and_members","exact_complete_member_coverage","existing_project_matching_functions","exact_stable_identity_imports","fresh_explicit_implementation_identity","source_and_checked_hir_static_conformance_validation","full_candidate_revalidation"]
                }));
                reason = "constructor_available_payload_requires_full_candidate_admission";
            }
        }
        if !aggregates.is_empty()
            || !projections.is_empty()
            || !matches.is_empty()
            || !updates.is_empty()
            || !builtins.is_empty()
            || !field_places.is_empty()
        {
            for operation in &mut operations {
                if operation["kind"] == "replace_function_body" {
                    let constructors = operation["constructors"].as_array_mut().unwrap();
                    if !builtins.is_empty() {
                        constructors.push(json!("builtin_call"));
                    }
                    if !field_places.is_empty() {
                        constructors.push(json!("field_place"));
                    }
                    for kind in ["record", "variant"] {
                        if aggregates.iter().any(|item| item["kind"] == kind) {
                            constructors.push(json!(kind));
                        }
                    }
                    if !projections.is_empty() {
                        constructors.push(json!("project"));
                    }
                    if !matches.is_empty() {
                        constructors.push(json!("match"));
                    }
                    if !updates.is_empty() {
                        constructors.push(json!("update"));
                    }
                }
            }
        }
        let mut report = json!({
            "schema":"semaprax.project-change-catalog.v1",
            "candidate_digest":self.candidate_digest(),
            "project_revision":self.revision.project_revision(),
            "target":target, "parameters":parameters, "operations":operations,
            "reason":reason,
            "admission":"constructor_discovery_only",
            "requires_full_candidate_validation":true,
            "source_authority":false,
        });
        if !aggregates.is_empty() {
            report["aggregate_constructors"] = json!(aggregates);
        }
        if !projections.is_empty() {
            report["aggregate_projections"] = json!(projections);
        }
        if !matches.is_empty() {
            report["aggregate_matches"] = json!(matches);
        }
        if !updates.is_empty() {
            report["aggregate_updates"] = json!(updates);
        }
        if !nominal_types.is_empty() {
            report["nominal_types"] = json!(nominal_types);
        }
        if !builtins.is_empty() {
            report["builtin_calls"] = json!(builtins);
        }
        if !field_places.is_empty() {
            report["field_places"] = json!(field_places);
        }
        wire::render(report, 256 * 1024)
    }
}
