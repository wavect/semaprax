//! The ordered nonclaims of Context, Impact and Review, and the schemas of the
//! three for a graph that imports a generic declaration.

use crate::workspace_graph::generic_imports;

pub(super) const GENERIC_CONTEXT_SCHEMA: &str = "semaprax.workspace-semantic-context.v2";
pub(super) const GENERIC_IMPACT_SCHEMA: &str = "semaprax.workspace-semantic-impact.v2";
pub(super) const GENERIC_REVIEW_SCHEMA: &str = "semaprax.workspace-semantic-review.v2";

const COMMON_NONCLAIMS: [&str; 11] = [
    "no_generic_cross_file_composition",
    "automatic_target_identity_is_revision_scoped_not_persistent_patch_address",
    "no_cross_file_resource_interface_ownership_borrowing_or_lifetime_composition",
    "no_reexport_wildcard_implicit_or_ambiguous_imports",
    "no_target_codegen_artifact_project_test_or_execution",
    "no_exclusive_lock_stage_publish_apply_or_commit_authority",
    "not_proof_signature_provenance_approval_or_reusable_authorization",
    "no_raw_working_tree_git_editor_or_unmanaged_file_analysis",
    "no_incremental_cache_persistence_or_repository_index",
    "no_recovery_rollback_cleanup_gc_or_durability_guarantee",
    "no_external_consumer_compatibility",
];
pub(super) const CONTEXT_NONCLAIMS: [&str; 15] = prepend_nonclaims(
    [
        "no_patch_candidate_change_or_semantic_delta",
        "no_impact_or_review_claim",
        "only_six_workspace_graph_edge_families",
        "no_embedding_search_ranking_or_answer_quality",
    ],
    COMMON_NONCLAIMS,
);
pub(super) const IMPACT_NONCLAIMS: [&str; 15] = prepend_nonclaims(
    [
        "potential_structural_dependency_impact_not_patch_candidate_or_behavioral_delta",
        "no_source_consumer_span_or_authored_operation_provenance",
        "only_reverse_closure_over_six_workspace_graph_edge_families",
        "no_repair_review_ranking_or_commit_authority",
    ],
    COMMON_NONCLAIMS,
);
pub(super) const REVIEW_NONCLAIMS: [&str; 15] = prepend_nonclaims(
    [
        "dependency_review_not_patch_change_or_general_semantic_review",
        "not_human_approval_policy_or_security_audit",
        "context_and_impact_are_current_state_read_only_projections",
        "memory_ownership_target_artifact_and_unsafe_sections_are_not_analyzed",
    ],
    COMMON_NONCLAIMS,
);

const fn prepend_nonclaims(
    first: [&'static str; 4],
    rest: [&'static str; 11],
) -> [&'static str; 15] {
    [
        first[0], first[1], first[2], first[3], rest[0], rest[1], rest[2], rest[3], rest[4],
        rest[5], rest[6], rest[7], rest[8], rest[9], rest[10],
    ]
}

// The same lists for a graph that imports a generic declaration, whose schema
// is the next version. They replace `no_generic_cross_file_composition`.
pub(super) const GENERIC_CONTEXT_NONCLAIMS: [&str; 18] =
    generic_imports::replace(&CONTEXT_NONCLAIMS, 4, &generic_imports::EXCLUDED);
pub(super) const GENERIC_IMPACT_NONCLAIMS: [&str; 18] =
    generic_imports::replace(&IMPACT_NONCLAIMS, 4, &generic_imports::EXCLUDED);
pub(super) const GENERIC_REVIEW_NONCLAIMS: [&str; 18] =
    generic_imports::replace(&REVIEW_NONCLAIMS, 4, &generic_imports::EXCLUDED);
