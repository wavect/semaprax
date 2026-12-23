//! The lint attributes of `src/lib.rs` stay with the modules they were written for.
//!
//! A merge once put a new module between an `#[allow(...)]` and its module. The
//! code still compiled, the allowances covered the wrong module, and only a run
//! of clippy showed it. This table fails in an ordinary test run instead. Change
//! it only together with a deliberate change of an attribute.

use super::repository_root;

/// Module, then the lints of the attribute directly above it.
const ATTRIBUTES: &[(&str, &[&str])] = &[
    ("source_reflows_merge", &["clippy::items_after_test_module"]),
    (
        "agent_lifecycle",
        &[
            "dead_code",
            "unused_imports",
            "unused_mut",
            "unused_variables",
            "clippy::filter_map_bool_then",
            "clippy::large_enum_variant",
            "clippy::manual_is_multiple_of",
            "clippy::needless_option_as_deref",
            "clippy::too_many_arguments",
            "clippy::type_complexity",
        ],
    ),
    ("agent_runtime", &["unused_imports"]),
    ("agent_runtime_v2", &["clippy::assertions_on_constants"]),
    (
        "assurance_manifest",
        &[
            "unused_imports",
            "clippy::needless_lifetimes",
            "clippy::ptr_arg",
            "clippy::replace_box",
            "clippy::too_many_arguments",
            "clippy::type_complexity",
            "clippy::unnecessary_literal_unwrap",
        ],
    ),
    (
        "authentication",
        &[
            "dead_code",
            "clippy::err_expect",
            "clippy::map_identity",
            "clippy::needless_as_bytes",
        ],
    ),
    ("cleanup", &["unreachable_patterns"]),
    (
        "cleanup_plan",
        &[
            "dead_code",
            "unreachable_patterns",
            "clippy::unnecessary_lazy_evaluations",
        ],
    ),
    (
        "codegen",
        &["dead_code", "unused_variables", "clippy::needless_borrow"],
    ),
    (
        "compute_profile",
        &["unused_imports", "clippy::too_many_arguments"],
    ),
    ("construction_fusion", &["dead_code"]),
    ("execution_revision", &["dead_code", "unused_imports"]),
    ("graph", &["dead_code"]),
    (
        "hir",
        &[
            "unused_imports",
            "clippy::needless_borrows_for_generic_args",
            "clippy::too_many_arguments",
            "clippy::unnecessary_map_or",
        ],
    ),
    (
        "interpreter",
        &[
            "dead_code",
            "unused_imports",
            "unused_mut",
            "unused_variables",
            "clippy::arc_with_non_send_sync",
            "clippy::cloned_ref_to_slice_refs",
            "clippy::large_enum_variant",
            "clippy::needless_borrow",
            "clippy::too_many_arguments",
            "clippy::type_complexity",
            "clippy::unnecessary_cast",
        ],
    ),
    (
        "kernel_zero",
        &["dead_code", "unused_imports", "clippy::needless_borrow"],
    ),
    (
        "live_invocation",
        &[
            "dead_code",
            "unused_imports",
            "unused_variables",
            "clippy::arc_with_non_send_sync",
            "clippy::bool_assert_comparison",
            "clippy::clone_on_copy",
            "clippy::collapsible_if",
            "clippy::double_ended_iterator_last",
            "clippy::drop_non_drop",
            "clippy::empty_line_after_doc_comments",
            "clippy::enum_variant_names",
            "clippy::err_expect",
            "clippy::infallible_destructuring_match",
            "clippy::int_plus_one",
            "clippy::items_after_test_module",
            "clippy::large_enum_variant",
            "clippy::match_like_matches_macro",
            "clippy::needless_borrow",
            "clippy::needless_range_loop",
            "clippy::op_ref",
            "clippy::too_many_arguments",
            "clippy::type_complexity",
            "clippy::unnecessary_cast",
            "clippy::useless_vec",
        ],
    ),
    ("model_budget_policy", &["clippy::too_many_arguments"]),
    (
        "model_routing",
        &[
            "clippy::large_enum_variant",
            "clippy::manual_contains",
            "clippy::manual_is_multiple_of",
            "clippy::type_complexity",
            "clippy::unnecessary_sort_by",
        ],
    ),
    ("oci_package", &["dead_code", "unused_imports"]),
    (
        "outbound_host_adapter",
        &[
            "dead_code",
            "unused_imports",
            "unknown_lints",
            "clippy::chunks_exact_to_as_chunks",
            "clippy::len_without_is_empty",
            "clippy::manual_is_multiple_of",
            "clippy::too_many_arguments",
            "clippy::type_complexity",
        ],
    ),
    (
        "package_registry",
        &[
            "unused_imports",
            "clippy::collapsible_if",
            "clippy::type_complexity",
            "clippy::useless_vec",
        ],
    ),
    (
        "patch",
        &[
            "clippy::needless_borrow",
            "clippy::needless_borrows_for_generic_args",
        ],
    ),
    ("private_capacity_contract", &["dead_code"]),
    (
        "project",
        &[
            "dead_code",
            "unused_imports",
            "unused_mut",
            "clippy::collapsible_if",
            "clippy::manual_is_multiple_of",
            "clippy::needless_lifetimes",
            "clippy::needless_question_mark",
            "clippy::question_mark",
            "clippy::redundant_closure",
            "clippy::redundant_iter_cloned",
            "clippy::too_many_arguments",
            "clippy::type_complexity",
        ],
    ),
    ("project_transport", &["dead_code", "unused_imports"]),
    (
        "proof_export",
        &[
            "clippy::cloned_ref_to_slice_refs",
            "clippy::needless_lifetimes",
            "clippy::too_many_arguments",
            "clippy::type_complexity",
        ],
    ),
    ("provider_adapter_sdk", &["dead_code", "unused_imports"]),
    (
        "public_generic_abi",
        &[
            "unused_mut",
            "clippy::manual_repeat_n",
            "clippy::needless_borrow",
        ],
    ),
    (
        "release_provenance",
        &[
            "unknown_lints",
            "clippy::chunks_exact_to_as_chunks",
            "clippy::manual_div_ceil",
            "clippy::manual_is_multiple_of",
            "clippy::too_many_arguments",
        ],
    ),
    (
        "resumable_effects",
        &[
            "dead_code",
            "unused_imports",
            "unknown_lints",
            "clippy::chunks_exact_to_as_chunks",
            "clippy::cloned_ref_to_slice_refs",
            "clippy::items_after_test_module",
            "clippy::large_enum_variant",
            "clippy::manual_is_multiple_of",
            "clippy::manual_noop_waker",
            "clippy::needless_lifetimes",
            "clippy::redundant_async_block",
            "clippy::replace_box",
            "clippy::too_many_arguments",
        ],
    ),
    (
        "semantic_retention_lifecycle",
        &["clippy::large_enum_variant"],
    ),
    (
        "semantic_task_context",
        &["unused_mut", "clippy::doc_lazy_continuation"],
    ),
    ("trace_path_certificate", &["dead_code"]),
    (
        "wasm",
        &[
            "dead_code",
            "unused_imports",
            "clippy::cloned_ref_to_slice_refs",
            "clippy::manual_is_multiple_of",
            "clippy::needless_return",
            "clippy::unnecessary_cast",
        ],
    ),
    (
        "durable_jobs",
        &[
            "dead_code",
            "unused_imports",
            "clippy::enum_variant_names",
            "clippy::explicit_counter_loop",
            "clippy::field_reassign_with_default",
            "clippy::suspicious_open_options",
        ],
    ),
    (
        "job_runtime",
        &["clippy::filter_map_identity", "clippy::too_many_arguments"],
    ),
    ("network_provider", &["clippy::field_reassign_with_default"]),
    ("session_protocol", &["clippy::explicit_auto_deref"]),
    (
        "source_verify",
        &[
            "clippy::needless_borrows_for_generic_args",
            "clippy::needless_return",
        ],
    ),
];

/// Each `#[allow(...)]` or `#[expect(...)]` with the item that follows it.
fn attributes(source: &str) -> Vec<(String, Vec<String>)> {
    let mut found = Vec::new();
    let mut lines = source.lines().peekable();
    // The attribute still waiting for its item.
    let mut waiting: Vec<Vec<String>> = Vec::new();
    while let Some(line) = lines.next() {
        if line.starts_with("#[") {
            let mut attribute = line.to_owned();
            while !attribute.ends_with(']') {
                let Some(next) = lines.next() else { break };
                attribute.push_str(next.trim());
            }
            let body = attribute
                .strip_prefix("#[allow(")
                .or_else(|| attribute.strip_prefix("#[expect("));
            if let Some(body) = body {
                let lints = body.split("reason =").next().unwrap_or_default();
                let lints = lints.trim_end_matches(")]").split(',').map(str::trim);
                waiting.push(lints.filter(|l| !l.is_empty()).map(Into::into).collect());
            }
        } else if !line.starts_with("//") && !line.is_empty() {
            let item = line.trim_end_matches(';');
            let item = item.rsplit(' ').next().unwrap_or(item);
            found.extend(waiting.drain(..).map(|lints| (item.to_owned(), lints)));
        }
    }
    found
}

fn mismatches(source: &str) -> Vec<String> {
    let found = attributes(source);
    let expected: Vec<(String, Vec<String>)> = ATTRIBUTES
        .iter()
        .map(|(module, lints)| {
            let lints = lints.iter().map(|lint| (*lint).to_owned()).collect();
            ((*module).to_owned(), lints)
        })
        .collect();
    let text = |(module, lints): &(String, Vec<String>)| format!("{module}: {}", lints.join(", "));
    let unknown = found.iter().filter(|row| !expected.contains(row));
    let missing = expected.iter().filter(|row| !found.contains(row));
    unknown
        .map(|row| format!("not in the table: {}", text(row)))
        .chain(missing.map(|row| format!("not in src/lib.rs: {}", text(row))))
        .collect()
}

#[test]
fn library_lint_attributes_stand_on_their_modules() {
    let source = std::fs::read_to_string(repository_root().join("src/lib.rs")).unwrap();
    let wrong = mismatches(&source);
    assert!(
        wrong.is_empty(),
        "move a new module out from between an attribute and its module:\n{}",
        wrong.join("\n")
    );

    // The merge that this gate exists for.
    let moved = source.replacen("mod program_scope;\n", "", 1).replacen(
        "pub mod project;\n",
        "mod program_scope;\npub mod project;\n",
        1,
    );
    assert_ne!(moved, source);
    let wrong = mismatches(&moved);
    assert_eq!(wrong.len(), 2, "{wrong:?}");
    assert!(wrong[0].starts_with("not in the table: program_scope: dead_code"));
    assert!(wrong[1].starts_with("not in src/lib.rs: project: dead_code"));
}
