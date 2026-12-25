//! Immutable, source-derived semantic candidates. No path or commit authority.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, OnceLock};

use serde_json::{json, Value};

use crate::ast::Program;
use crate::diagnostic::Diagnostic;
use crate::semantic_workspace::SemanticWorkspaceSource;
use crate::workspace_analysis::{WorkspaceAnalysisTargetKind, WorkspaceImpactOptions};

use super::{build, ProjectRevision, MAX_TOTAL_SOURCE_BYTES};

mod abi_delta;
mod analysis_artifact_evidence;
mod analysis_boundary_bundle;
mod analysis_coverage;
mod analysis_coverage_change;
mod analysis_evidence;
mod analysis_runtime_evidence;
mod archive;
mod artifact_delta;
mod assurance_selection;
mod candidate_assurance;
mod catalog;
mod cleanup_dependencies;
mod contract_delta;
mod declaration;
mod deletion;
mod delta;
mod dependency_navigation;
mod deployment_contract_evidence;
mod diagnostic_intent;
mod diagnostics;
mod draft;
mod draft_navigation;
mod draft_suggestions;
mod environment_consumer_review;
mod environment_review;
mod explorer;
pub use explorer::CandidateExplorerView;
mod expression;

/// Re-authenticate a body-expression selection across a replacement by its
/// compiler-derived AST path, for the Universal Semantic Transaction v2
/// comment-preserving route. Never selects by source text.
pub(crate) fn remap_expression_selection(
    before: &ProjectRevision,
    after: &ProjectRevision,
    target: &str,
    expression_id: &str,
) -> Result<String, Vec<crate::diagnostic::Diagnostic>> {
    expression::remap_selection(before, after, target, expression_id)
}
mod external_api_contract_delta;
mod external_api_contract_evidence;
mod extraction;
mod facet_navigation;
mod function_reference_rebind;
mod generated_file_provenance;
mod generic_rename;
mod git_publication;
mod impact_navigation;
mod intent;
mod interface;
mod interface_delta;
mod law_rewrite;
mod merge_preview;
mod movement;
mod multi_agent_coordination;
mod owned_workflow_approval;
mod ownership_delta;
mod patch_receipt;
pub use patch_receipt::{
    ProjectPatchReceiptComparisonInput, ProjectPatchReceiptEvidence,
    ProjectPatchReceiptEvidencePageOptions, MAX_PROJECT_PATCH_RECEIPT_BYTES,
    MAX_PROJECT_PATCH_RECEIPT_COMPARISON_BYTES, MAX_PROJECT_PATCH_RECEIPT_COMPARISON_INPUTS,
    MAX_PROJECT_PATCH_RECEIPT_EVIDENCE_PAGE_BYTES,
    MAX_PROJECT_PATCH_RECEIPT_EVIDENCE_SUMMARY_BYTES, PROJECT_PATCH_RECEIPT_COMPARISON_SCHEMA,
    PROJECT_PATCH_RECEIPT_EVIDENCE_PAGE_SCHEMA, PROJECT_PATCH_RECEIPT_EVIDENCE_SUMMARY_SCHEMA,
    PROJECT_PATCH_RECEIPT_SCHEMA, PROJECT_PATCH_RECEIPT_SET_COMPARISON_SCHEMA,
    PROJECT_PATCH_RECEIPT_VERIFICATION_SCHEMA,
};
mod package_consumer_replay;
mod protected_laws;
mod public_generic_delta;
pub use protected_laws::apply_protected_law_publication;
mod publication;
mod rebase;
mod record_field;
mod recovery;
mod schemas;
mod source_comments;
mod source_review;
mod source_type;
mod strict_law_assurance;
pub use strict_law_assurance::{
    apply_strict_law_publication, prepare_strict_law_publication, StrictCandidateLawInputs,
    StrictLawPublication, STRICT_CANDIDATE_LAW_SCHEMA, STRICT_LAW_PUBLICATION_SCHEMA,
};
mod testing;
mod type_declaration;
mod type_rename;
mod variant_case;
mod wire;

/// Reuse the candidate wire's iterative caller-value bounds before another
/// Project subsystem clones or serializes a typed intention value.
pub(super) fn validate_transaction_value(value: &Value) -> Result<(), Vec<Diagnostic>> {
    wire::validate_value(value)
}

pub use abi_delta::{
    MAX_PROJECT_CANDIDATE_ABI_DELTA_BYTES, PROJECT_CANDIDATE_ABI_DELTA_SCHEMA,
    PROJECT_CANDIDATE_ABI_DELTA_VERIFICATION_SCHEMA,
};
pub use analysis_artifact_evidence::{
    MAX_PROJECT_CANDIDATE_ANALYSIS_ARTIFACT_EVIDENCE_BYTES,
    PROJECT_CANDIDATE_ANALYSIS_ARTIFACT_EVIDENCE_SCHEMA,
};
pub use analysis_boundary_bundle::{
    MAX_PROJECT_CANDIDATE_ANALYSIS_BOUNDARY_BUNDLE_BYTES,
    MAX_PROJECT_CANDIDATE_ANALYSIS_BOUNDARY_BUNDLE_REPORT_BYTES,
    PROJECT_CANDIDATE_ANALYSIS_BOUNDARY_BUNDLE_REPORT_SCHEMA,
    PROJECT_CANDIDATE_ANALYSIS_BOUNDARY_BUNDLE_SCHEMA,
};
pub use analysis_coverage::{
    MAX_PROJECT_CANDIDATE_ANALYSIS_COVERAGE_BYTES, PROJECT_CANDIDATE_ANALYSIS_COVERAGE_SCHEMA,
};
pub use analysis_coverage_change::{
    CandidateAnalysisCoverageBoundaryInput, CandidateAnalysisCoverageChangeInput,
    MAX_PROJECT_CANDIDATE_ANALYSIS_COVERAGE_CHANGE_BYTES,
    PROJECT_CANDIDATE_ANALYSIS_COVERAGE_CHANGE_SCHEMA,
};
pub use analysis_evidence::{
    MAX_PROJECT_CANDIDATE_ANALYSIS_EVIDENCE_BYTES, PROJECT_CANDIDATE_ANALYSIS_EVIDENCE_SCHEMA,
};
pub use analysis_runtime_evidence::{
    MAX_PROJECT_CANDIDATE_ANALYSIS_RUNTIME_EVIDENCE_BYTES,
    PROJECT_CANDIDATE_ANALYSIS_RUNTIME_EVIDENCE_SCHEMA,
};
pub use archive::{
    ProjectCandidateArchive, MAX_PROJECT_CANDIDATE_ARCHIVE_BYTES, PROJECT_CANDIDATE_ARCHIVE_SCHEMA,
};
pub use artifact_delta::{
    MAX_PROJECT_CANDIDATE_ARTIFACT_DELTA_BYTES, PROJECT_CANDIDATE_ARTIFACT_DELTA_SCHEMA,
    PROJECT_CANDIDATE_ARTIFACT_DELTA_VERIFICATION_SCHEMA,
};
pub use assurance_selection::{
    MAX_PROJECT_CANDIDATE_ASSURANCE_SELECTION_BYTES, PROJECT_CANDIDATE_ASSURANCE_SELECTION_SCHEMA,
    PROJECT_CANDIDATE_ASSURANCE_SELECTION_VERIFICATION_SCHEMA,
};
pub use candidate_assurance::{
    CandidateAssuranceInput, MAX_CANDIDATE_ACCEPTANCE_IDENTITY_BYTES,
    MAX_CANDIDATE_ASSURANCE_INPUTS, MAX_PROJECT_CANDIDATE_ACCEPTANCE_BYTES,
    MAX_PROJECT_CANDIDATE_ASSURANCE_SUMMARY_BYTES, PROJECT_CANDIDATE_ACCEPTANCE_SCHEMA,
    PROJECT_CANDIDATE_ASSURANCE_SUMMARY_SCHEMA,
};
pub use cleanup_dependencies::{
    MAX_PROJECT_CANDIDATE_CLEANUP_DEPENDENCIES_BYTES,
    PROJECT_CANDIDATE_CLEANUP_DEPENDENCIES_SCHEMA,
    PROJECT_CANDIDATE_CLEANUP_DEPENDENCIES_VERIFICATION_SCHEMA,
};
pub use contract_delta::{
    MAX_PROJECT_CANDIDATE_CONTRACT_DELTA_BYTES, PROJECT_CANDIDATE_CONTRACT_DELTA_SCHEMA,
    PROJECT_CANDIDATE_CONTRACT_DELTA_VERIFICATION_SCHEMA,
};
pub use dependency_navigation::{
    MAX_PROJECT_CANDIDATE_DEPENDENCY_PAGE_BYTES, MAX_PROJECT_CANDIDATE_DEPENDENCY_SUMMARY_BYTES,
    PROJECT_CANDIDATE_DEPENDENCY_PAGE_SCHEMA, PROJECT_CANDIDATE_DEPENDENCY_SUMMARY_SCHEMA,
};
pub use deployment_contract_evidence::{
    MAX_PROJECT_CANDIDATE_DEPLOYMENT_CONFIGURATION_KEYS,
    MAX_PROJECT_CANDIDATE_DEPLOYMENT_CONFIGURATION_KEY_BYTES,
    MAX_PROJECT_CANDIDATE_DEPLOYMENT_CONTRACT_DECLARATION_BYTES,
    MAX_PROJECT_CANDIDATE_DEPLOYMENT_CONTRACT_EVIDENCE_BYTES,
    PROJECT_CANDIDATE_DEPLOYMENT_CONTRACT_DECLARATION_SCHEMA,
    PROJECT_CANDIDATE_DEPLOYMENT_CONTRACT_EVIDENCE_SCHEMA,
};
pub use environment_consumer_review::{
    MAX_PROJECT_CANDIDATE_ENVIRONMENT_CONSUMER_REVIEW_BYTES,
    PROJECT_CANDIDATE_ENVIRONMENT_CONSUMER_COVERAGE_SCHEMA,
    PROJECT_CANDIDATE_ENVIRONMENT_CONSUMER_REVIEW_SCHEMA,
};
pub use environment_review::{
    MAX_PROJECT_CANDIDATE_ENVIRONMENT_REVIEW_BYTES, PROJECT_CANDIDATE_ENVIRONMENT_REVIEW_SCHEMA,
};
pub use external_api_contract_delta::{
    MAX_PROJECT_CANDIDATE_EXTERNAL_API_CONTRACT_DELTA_BYTES,
    PROJECT_CANDIDATE_EXTERNAL_API_CONTRACT_BASE_DECLARATION_SCHEMA,
    PROJECT_CANDIDATE_EXTERNAL_API_CONTRACT_DELTA_SCHEMA,
};
pub use external_api_contract_evidence::{
    MAX_PROJECT_CANDIDATE_EXTERNAL_API_CONTRACT_DECLARATION_BYTES,
    MAX_PROJECT_CANDIDATE_EXTERNAL_API_CONTRACT_EVIDENCE_BYTES,
    PROJECT_CANDIDATE_EXTERNAL_API_CONTRACT_DECLARATION_SCHEMA,
    PROJECT_CANDIDATE_EXTERNAL_API_CONTRACT_EVIDENCE_SCHEMA,
};
pub use facet_navigation::{
    MAX_PROJECT_CANDIDATE_FUNCTION_FACET_BYTES, MAX_PROJECT_CANDIDATE_FUNCTION_SUMMARY_BYTES,
    PROJECT_CANDIDATE_FUNCTION_FACET_ITEM_SCHEMA, PROJECT_CANDIDATE_FUNCTION_FACET_SCHEMA,
    PROJECT_CANDIDATE_FUNCTION_SUMMARY_SCHEMA,
};
pub use function_reference_rebind::{
    MAX_PROJECT_CANDIDATE_FUNCTION_REFERENCE_REBIND_BYTES,
    PROJECT_CANDIDATE_FUNCTION_REFERENCE_REBIND_SCHEMA,
};
pub use generated_file_provenance::{
    MAX_PROJECT_CANDIDATE_GENERATED_FILE_PROVENANCE_DECLARATION_BYTES,
    MAX_PROJECT_CANDIDATE_GENERATED_FILE_PROVENANCE_EVIDENCE_BYTES,
    MAX_PROJECT_CANDIDATE_GENERATED_FILE_PROVENANCE_FILES,
    PROJECT_CANDIDATE_GENERATED_FILE_PROVENANCE_DECLARATION_SCHEMA,
    PROJECT_CANDIDATE_GENERATED_FILE_PROVENANCE_EVIDENCE_SCHEMA,
};
pub use owned_workflow_approval::{
    apply_approved_owned_workflow_publication, prepare_approved_owned_workflow_publication,
    require_owned_targets_unchanged, reselect_owned_workflow, OwnedWorkflowApproval,
    OwnedWorkflowCandidate, MAX_OWNED_WORKFLOW_APPROVAL_BYTES, OWNED_WORKFLOW_APPROVAL_SCHEMA,
};
pub use ownership_delta::{
    MAX_PROJECT_CANDIDATE_OWNERSHIP_DELTA_BYTES, PROJECT_CANDIDATE_OWNERSHIP_DELTA_SCHEMA,
    PROJECT_CANDIDATE_OWNERSHIP_DELTA_VERIFICATION_SCHEMA,
};
pub use package_consumer_replay::{
    CandidatePackageConsumerMigrationInput, CandidatePackageConsumerReplayInput,
    CandidatePackageSignatureConflictInput, MAX_PROJECT_CANDIDATE_PACKAGE_CONSUMER_MIGRATION_BYTES,
    MAX_PROJECT_CANDIDATE_PACKAGE_CONSUMER_REPLAY_BYTES,
    MAX_PROJECT_CANDIDATE_PACKAGE_SIGNATURE_CONFLICTS_BYTES,
    PROJECT_CANDIDATE_PACKAGE_CONSUMER_MIGRATION_SCHEMA,
    PROJECT_CANDIDATE_PACKAGE_CONSUMER_REPLAY_SCHEMA,
    PROJECT_CANDIDATE_PACKAGE_SIGNATURE_CONFLICTS_SCHEMA,
};

pub use testing::{
    CandidateTestPolicy, CandidateTestReport, ProjectCandidateTestTaskOutcome,
    MAX_CANDIDATE_TEST_STEPS, MAX_PROJECT_CANDIDATE_TEST_PLAN_BYTES,
    MAX_PROJECT_CANDIDATE_TEST_REPORT_BYTES, PROJECT_CANDIDATE_TEST_PLAN_SCHEMA,
    PROJECT_CANDIDATE_TEST_REPORT_SCHEMA,
};

pub use diagnostics::{
    ProjectCandidateAttempt, ProjectCandidateAttemptOutcome, PROJECT_CANDIDATE_ATTEMPT_SCHEMA,
    PROJECT_CANDIDATE_REPAIR_CATALOG_SCHEMA,
};

pub use delta::{
    MAX_PROJECT_CANDIDATE_SEMANTIC_DELTA_BYTES, MAX_PROJECT_CANDIDATE_SEMANTIC_DELTA_CATALOG_BYTES,
    PROJECT_CANDIDATE_SEMANTIC_DELTA_CATALOG_SCHEMA, PROJECT_CANDIDATE_SEMANTIC_DELTA_SCHEMA,
};

pub use impact_navigation::{
    CandidateImpactPageOptions, CandidateImpactView, MAX_PROJECT_CANDIDATE_IMPACT_PAGE_BYTES,
    MAX_PROJECT_CANDIDATE_IMPACT_SUMMARY_BYTES, PROJECT_CANDIDATE_IMPACT_ITEM_SCHEMA,
    PROJECT_CANDIDATE_IMPACT_PAGE_SCHEMA, PROJECT_CANDIDATE_IMPACT_SUMMARY_SCHEMA,
};
pub use interface_delta::{
    MAX_PROJECT_CANDIDATE_INTERFACE_DELTA_BYTES, PROJECT_CANDIDATE_INTERFACE_DELTA_SCHEMA,
    PROJECT_CANDIDATE_INTERFACE_DELTA_VERIFICATION_SCHEMA,
};

pub use draft::{
    ProjectCandidateDraft, ProjectCandidateDraftArchive, ProjectCandidateDraftMerge,
    ProjectCandidateDraftRebase, MAX_PROJECT_CANDIDATE_DRAFT_ARCHIVE_BYTES,
    MAX_PROJECT_CANDIDATE_DRAFT_LINEAGE, MAX_PROJECT_CANDIDATE_DRAFT_MERGE_BYTES,
    MAX_PROJECT_CANDIDATE_DRAFT_REBASE_BYTES, MAX_PROJECT_CANDIDATE_DRAFT_RECOVERY_BYTES,
    MAX_PROJECT_CANDIDATE_HOLES, MAX_PROJECT_DRAFT_EXPRESSION_CATALOG_BYTES,
    PROJECT_CANDIDATE_DRAFT_ARCHIVE_COMPATIBILITY, PROJECT_CANDIDATE_DRAFT_ARCHIVE_SCHEMA,
    PROJECT_CANDIDATE_DRAFT_LINEAGE_MERGE_SCHEMA, PROJECT_CANDIDATE_DRAFT_LINEAGE_REBASE_SCHEMA,
    PROJECT_CANDIDATE_DRAFT_LINEAGE_RECOVERY_COMPATIBILITY,
    PROJECT_CANDIDATE_DRAFT_LINEAGE_RECOVERY_SCHEMA, PROJECT_CANDIDATE_DRAFT_LINEAGE_SCHEMA,
    PROJECT_CANDIDATE_DRAFT_MERGE_SCHEMA, PROJECT_CANDIDATE_DRAFT_REBASE_SCHEMA,
    PROJECT_CANDIDATE_DRAFT_RECOVERY_COMPATIBILITY, PROJECT_CANDIDATE_DRAFT_RECOVERY_SCHEMA,
    PROJECT_CANDIDATE_DRAFT_SCHEMA, PROJECT_CANDIDATE_HOLE_CONTEXT_SCHEMA,
    PROJECT_DRAFT_EXPRESSION_CATALOG_SCHEMA,
};
pub use git_publication::{
    apply_candidate_git_publication, CandidateGitAuthority, CandidateGitCommitMetadata,
    CandidateGitObject, CandidateGitObjectKind, CandidateGitProcessAuthority,
    CandidateGitRefUpdate, CandidateGitRepository, CandidateGitTarget, GitObjectFormat,
    PROJECT_CANDIDATE_GIT_PUBLICATION_SCHEMA,
};
pub use public_generic_delta::{
    MAX_PROJECT_CANDIDATE_PUBLIC_GENERIC_DELTA_BYTES,
    PROJECT_CANDIDATE_PUBLIC_GENERIC_DELTA_SCHEMA,
    PROJECT_CANDIDATE_PUBLIC_GENERIC_DELTA_VERIFICATION_SCHEMA,
};
pub use publication::{
    apply_candidate_publication, prepare_candidate_publication, ProjectCandidatePublication,
    MAX_PROJECT_CANDIDATE_PUBLICATION_BYTES, PROJECT_CANDIDATE_PUBLICATION_SCHEMA,
};

pub use draft_navigation::{
    MAX_PROJECT_HOLE_NAVIGATION_BYTES, MAX_PROJECT_HOLE_NAVIGATION_ITEMS, PROJECT_HOLE_PAGE_SCHEMA,
    PROJECT_HOLE_SUMMARY_SCHEMA,
};
pub use draft_suggestions::{
    MAX_PROJECT_HOLE_FILL_SUGGESTIONS_BYTES, PROJECT_HOLE_FILL_SUGGESTIONS_SCHEMA,
};
pub use merge_preview::{
    MAX_PROJECT_CANDIDATE_MERGE_PREVIEW_BYTES, PROJECT_CANDIDATE_MERGE_PREVIEW_SCHEMA,
    PROJECT_CANDIDATE_MERGE_PREVIEW_VERIFICATION_SCHEMA,
};
pub use multi_agent_coordination::{
    record_scheduling_comparison, AgentProposal, CoordinationParticipant, OperationClass,
    SchedulingObservation, COORDINATION_EVALUATION_SCHEMA, COORDINATION_SESSION_SCHEMA,
    MAX_COORDINATION_EVALUATION_BYTES, MAX_COORDINATION_IDENTITY_BYTES,
    MAX_COORDINATION_PARTICIPANTS, MAX_COORDINATION_SESSION_BYTES, MAX_INTENTION_BYTES,
    MAX_PROPOSALS, MAX_SCHEDULING_COMPARISON_BYTES, MAX_SCHEDULING_METRIC,
    MAX_SCOPE_IDS_PER_PARTICIPANT, MAX_TARGET_IDS_PER_PROPOSAL, SCHEDULING_COMPARISON_SCHEMA,
};
pub use rebase::{ProjectCandidateRebase, PROJECT_CANDIDATE_REBASE_SCHEMA};
pub use recovery::{
    MAX_PROJECT_CANDIDATE_RECOVERY_BYTES, PROJECT_CANDIDATE_RECOVERY_COMPATIBILITY,
    PROJECT_CANDIDATE_RECOVERY_SCHEMA,
};
pub use source_review::{
    MAX_PROJECT_CANDIDATE_SOURCE_REVIEW_BYTES, PROJECT_CANDIDATE_SOURCE_REVIEW_SCHEMA,
};

pub const SEMANTIC_CHANGE_SCHEMA: &str = "semaprax.semantic-change.v1";
pub const PROJECT_CANDIDATE_SCHEMA: &str = "semaprax.project-candidate.v1";
pub const MAX_SEMANTIC_CHANGE_BYTES: usize = 1024 * 1024;
pub const MAX_PROJECT_CANDIDATE_BYTES: usize = 64 * 1024 * 1024;
const MAX_CHANGES: usize = 32;

/// These constraints are mandatory, not caller assertions that bypass checks.
pub const SEMANTIC_CHANGE_REQUIREMENTS: &[&str] = &[
    "preserve_stable_identity",
    "preserve_public_exports",
    "update_all_callers",
    "no_new_effects",
    "no_new_capabilities",
    "preserve_contracts",
    "revalidate_ownership_and_cleanup",
    "preserve_project_profile_admission",
    "preserve_admitted_core_targets",
];

/// A closed, canonical typed intention bound to one current Project revision.
#[derive(Clone)]
pub struct SemanticChange {
    base_revision: String,
    intent: Value,
    json: String,
}

impl SemanticChange {
    /// Construct canonical change bytes; semantic admission happens in apply.
    pub fn new(base_revision: &str, intent: &Value) -> Result<Self, Vec<Diagnostic>> {
        wire::validate_digest(base_revision)?;
        wire::validate_value(intent)?;
        let value = json!({
            "schema": SEMANTIC_CHANGE_SCHEMA,
            "base_revision": base_revision,
            "intent": intent,
            "requirements": SEMANTIC_CHANGE_REQUIREMENTS,
        });
        let json = wire::render(value, MAX_SEMANTIC_CHANGE_BYTES)?;
        Ok(Self {
            base_revision: base_revision.to_owned(),
            intent: intent.clone(),
            json,
        })
    }

    /// Exact canonical admission rejects duplicate/unknown keys and alternate
    /// JSON encodings before the intention can enter a candidate.
    pub fn from_json(bytes: &[u8]) -> Result<Self, Vec<Diagnostic>> {
        if bytes.len() > MAX_SEMANTIC_CHANGE_BYTES {
            return Err(capacity("semantic change exceeds its input bound"));
        }
        let value: Value = serde_json::from_slice(bytes)
            .map_err(|_| invalid("semantic change is not bounded valid JSON"))?;
        wire::validate_value(&value)?;
        let base = value
            .get("base_revision")
            .and_then(Value::as_str)
            .ok_or_else(|| invalid("semantic change requires a base revision"))?;
        let intent = value
            .get("intent")
            .ok_or_else(|| invalid("semantic change requires an intent"))?;
        let change = Self::new(base, intent)?;
        if change.json.as_bytes() != bytes {
            return Err(invalid(
                "semantic change must have exact schema, requirements, and canonical bytes",
            ));
        }
        Ok(change)
    }

    pub fn to_json(&self) -> &str {
        &self.json
    }
    pub fn base_revision(&self) -> &str {
        &self.base_revision
    }
}

/// A complete validated overlay. Applying another intent returns a new value;
/// neither its base nor any sibling candidate is modified. Dropping discards it.
pub struct ProjectCandidate {
    base: Arc<ProjectRevision>,
    revision: Arc<ProjectRevision>,
    changes: Vec<SemanticChange>,
    summaries: Vec<Value>,
    base_targets: Arc<Value>,
    targets: Value,
    json: String,
    digest: String,
    // Derived only from this immutable candidate; never serialized or authority.
    source_review_cache: OnceLock<Result<Arc<str>, Vec<Diagnostic>>>,
    // One bounded derived image per immutable candidate side. These retain
    // compiler-owned indexes for summary/page requests and are never part of
    // candidate bytes or authority.
    base_explorer_image_cache: OnceLock<Result<super::ProjectSemanticImage, Vec<Diagnostic>>>,
    candidate_explorer_image_cache: OnceLock<Result<super::ProjectSemanticImage, Vec<Diagnostic>>>,
    // Set only when this candidate's last applied change was a body-expression
    // `replace_expression`; the isolated canonical text of the new expression,
    // independent of the rest of the file. Not part of `json`/`digest`: it is
    // a Rust-only convenience for a source-preserving splice by a caller such
    // as Universal Semantic Transaction v2, never serialized or authority.
    expression_replacement_preview: Option<String>,
}

pub(super) fn target_projection_facts(
    revision: &ProjectRevision,
) -> Result<Value, Vec<Diagnostic>> {
    wire::target_facts(revision)
}

impl ProjectCandidate {
    pub fn open(
        base: Arc<ProjectRevision>,
        expected_revision: &str,
    ) -> Result<Self, Vec<Diagnostic>> {
        require_revision(&base, expected_revision)?;
        let targets = Arc::new(wire::target_facts(&base)?);
        Self::finish(
            Arc::clone(&base),
            base,
            vec![],
            vec![],
            Arc::clone(&targets),
            &targets,
        )
    }

    pub fn apply(
        &self,
        expected_candidate: &str,
        change: &SemanticChange,
    ) -> Result<Self, Vec<Diagnostic>> {
        self.require_candidate(expected_candidate)?;
        require_revision(&self.revision, change.base_revision())?;
        if self.changes.len() >= MAX_CHANGES {
            return Err(capacity("candidate intention count exceeds 32"));
        }
        let mut programs = parse_revision(&self.revision)?;
        let mut before_implementations = interface::inventory(&programs)?;
        let mut before = invariant_facts(&programs);
        let mut field_addition = None;
        let mut variant_case_addition = None;
        let mut movement = None;
        let mut implementation_addition = None;
        let mut type_addition = None;
        let mut deletion = None;
        let mut nominal_rename = None;
        let mut replacement_preview = None;
        let generic_rename = generic_rename::plan(&self.revision, &programs, &change.intent)?;
        let (summary, addition) = match change.intent.get("kind").and_then(Value::as_str) {
            Some("rename_declaration")
                if type_rename::selects(
                    &programs,
                    change.intent["target"].as_str().unwrap_or(""),
                )? =>
            {
                let (summary, rename) =
                    type_rename::apply(&self.revision, &mut programs, &change.intent)?;
                nominal_rename = Some(rename);
                (summary, None)
            }
            Some("implement_interface") => {
                let (summary, added) =
                    interface::apply(&self.revision, &mut programs, &change.intent)?;
                if before_implementations
                    .insert(added.id.clone(), added.fact.clone())
                    .is_some()
                {
                    return Err(interface::mismatch());
                }
                implementation_addition = Some(added);
                (summary, None)
            }
            Some("repair_diagnostic") => (
                diagnostic_intent::apply(self, &mut programs, &change.intent)?,
                None,
            ),
            Some("add_record_field") => {
                let (summary, field) =
                    record_field::apply(&self.revision, &mut programs, &change.intent)?;
                field_addition = Some(field);
                (summary, None)
            }
            Some("add_variant_case") => {
                let (summary, case) =
                    variant_case::apply(&self.revision, &mut programs, &change.intent)?;
                variant_case_addition = Some(case);
                (summary, None)
            }
            Some("move_declaration") => {
                let (summary, moved) =
                    movement::apply(&self.revision, &mut programs, &change.intent)?;
                movement = Some(moved);
                (summary, None)
            }
            Some("add_declaration") => {
                if change.intent["declaration"].get("kind").is_some() {
                    let (summary, added) =
                        type_declaration::apply(&self.revision, &mut programs, &change.intent)?;
                    type_addition = Some(added);
                    (summary, None)
                } else {
                    let (summary, addition) =
                        declaration::apply(&self.revision, &mut programs, &change.intent)?;
                    (summary, Some(addition))
                }
            }
            Some("delete_declaration") => {
                let (summary, removed) =
                    deletion::apply(&self.revision, &mut programs, &change.intent)?;
                deletion = Some(removed);
                (summary, None)
            }
            Some("extract_function") => {
                let (summary, addition) =
                    extraction::apply(&self.revision, &mut programs, &change.intent)?;
                (summary, Some(addition))
            }
            Some("replace_expression") => {
                let (summary, preview) =
                    expression::apply_with_preview(&self.revision, &mut programs, &change.intent)?;
                replacement_preview = Some(preview);
                (summary, None)
            }
            Some("replace_contract_expression") => (
                expression::apply_contract(&self.revision, &mut programs, &change.intent)?,
                None,
            ),
            _ => (
                intent::apply_with_revision(&self.revision, &mut programs, &change.intent)?,
                None,
            ),
        };
        intent::validate_builtin_namespace(
            &programs,
            self.changes
                .iter()
                .map(|change| &change.intent)
                .chain(std::iter::once(&change.intent)),
        )?;
        if let Some(moved) = &movement {
            let fact = before[&moved.source_path]["functions"]
                .as_object_mut()
                .and_then(|functions| functions.remove(&moved.id))
                .ok_or_else(|| invalid("moved function is absent from its source inventory"))?;
            let destination = before[&moved.destination_path]["functions"]
                .as_object_mut()
                .ok_or_else(|| invalid("move destination is absent from the source inventory"))?;
            if destination.insert(moved.id.clone(), fact).is_some() {
                return Err(invalid(
                    "move destination already contains the function identity",
                ));
            }
        }
        if let Some(addition) = &addition {
            let functions = before[&addition.path]["functions"]
                .as_object_mut()
                .ok_or_else(|| {
                    invalid("declaration owner is absent from the original source inventory")
                })?;
            if functions.insert(addition.id.clone(), json!({
                "effects":addition.effects, "requires":addition.requires_count, "ensures":addition.ensures_count,
            })).is_some() {
                return Err(invalid("declaration addition replaced an existing identity"));
            }
        }
        if let Some(removed) = &deletion {
            let functions = before[&removed.path]["functions"]
                .as_object_mut()
                .ok_or_else(|| invalid("deletion owner is absent from source inventory"))?;
            if functions.remove(&removed.id).is_none() {
                return Err(invalid("deleted function is absent from source inventory"));
            }
        }
        if summary.kind == "add_contract" {
            // The exact validated intention permits one additive predicate,
            // while all prior predicates, effects and permits stay intact.
            let phase = change.intent["phase"]
                .as_str()
                .ok_or_else(|| invalid("contract phase is missing"))?;
            let owner = programs
                .iter()
                .find(|program| {
                    program
                        .functions
                        .iter()
                        .any(|function| function.stable_id == summary.target_id)
                })
                .ok_or_else(|| invalid("contract owner is missing"))?;
            let count = before[&owner.path]["functions"][&summary.target_id][phase]
                .as_u64()
                .ok_or_else(|| invalid("contract baseline inventory is missing"))?;
            before[&owner.path]["functions"][&summary.target_id][phase] = json!(count + 1);
        }
        let after = invariant_facts(&programs);
        interface::identities(&programs)?;
        if interface::inventory(&programs)? != before_implementations {
            return Err(interface::mismatch());
        }
        if before != after {
            return Err(invalid(
                "intent changed permits, effects, or contract inventory",
            ));
        }
        let sources = materialize(
            &self.revision,
            &programs,
            nominal_rename
                .as_ref()
                .map_or(&[], type_rename::NominalRename::sources),
        )?;
        source_comments::require_own_sources(&self.revision, &sources)?;
        // Candidate meaning must re-enter through canonical human source, never
        // through mutated HIR/graph fields. build_owned performs real Phase A,
        // ownership/cleanup replay, linkage and manifest-profile admission.
        let replay_sources = sources
            .iter()
            .map(|source| SemanticWorkspaceSource {
                path: source.path.clone(),
                source: source.source.clone(),
            })
            .collect();
        let built = build::build_owned(self.revision.manifest(), sources)?;
        let candidate = Arc::new(ProjectRevision::from_built(
            self.revision.manifest().clone(),
            built,
        ));
        let replay = build::build_owned(candidate.manifest(), replay_sources)?;
        if replay.project_revision != candidate.project_revision()
            || replay.semantic.graph() != candidate.semantic_graph()
            || replay.sources.len() != candidate.sources().len()
            || replay
                .sources
                .iter()
                .zip(candidate.sources())
                .any(|(a, b)| a != b)
        {
            return Err(stale(
                "candidate source replay disagrees with intended projection",
            ));
        }
        preserve_explicit_identities(
            &self.revision,
            &candidate,
            addition.as_ref(),
            field_addition.as_ref(),
            variant_case_addition.as_ref(),
            movement.as_ref(),
            type_addition.as_ref(),
            deletion.as_ref(),
        )?;
        if let Some(addition) = addition.as_ref() {
            declaration::validate_added_signature(&candidate, addition)?;
        }
        if summary.kind == "change_function_signature" {
            intent::validate_computed_signature(&candidate, &change.intent)?;
        }
        if type_addition.is_some() {
            type_declaration::validate(&self.revision, &candidate, &change.intent)?;
        }
        let rebuilt_programs = parse_revision(&candidate)?;
        if let Some(rename) = &nominal_rename {
            type_rename::validate(&candidate, &rebuilt_programs, rename)?;
        }
        if let Some(rename) = &generic_rename {
            generic_rename::validate(&candidate, rename)?;
        }
        if summary.kind == "rename_declaration" && nominal_rename.is_none() {
            // A function rename rewrites calls by module binding name, and the
            // typed-fact gates compare no display names, so a call that a local
            // value captures, or a call to a same-named local value that now
            // reaches the renamed function, is refused here with the same
            // call-target diagnostic as a Project or single-file v1 rename.
            crate::patch::validate_project_rename_targets(
                self.revision.semantic.image_modules(),
                candidate.semantic.image_modules(),
            )?;
        }
        interface::identities(&rebuilt_programs)?;
        if interface::inventory(&rebuilt_programs)? != before_implementations {
            return Err(interface::mismatch());
        }
        if summary.kind == "replace_expression" {
            expression::validate_replacement(&self.revision, &candidate, &change.intent)?;
        }
        if summary.kind == "replace_contract_expression" {
            expression::validate_contract_replacement(&self.revision, &candidate, &change.intent)?;
        }
        if summary.kind == "extract_function" {
            extraction::validate(&self.revision, &candidate, &change.intent)?;
        }
        if summary.kind == "add_record_field" {
            record_field::validate(&self.revision, &candidate, &change.intent)?;
        }
        if summary.kind == "add_variant_case" {
            variant_case::validate(&self.revision, &candidate, &change.intent)?;
        }
        if summary.kind == "move_declaration" {
            movement::validate(&self.revision, &candidate, &change.intent)?;
        }
        if self.revision.manifest().to_canonical_toml() != candidate.manifest().to_canonical_toml()
        {
            return Err(invalid(
                "candidate changed the manifest or exported identity set",
            ));
        }
        let targets = wire::target_facts(&candidate)?;
        wire::preserve_targets(&self.targets, &targets)?;
        let mut changes = self.changes.clone();
        changes.push(change.clone());
        let mut summaries = self.summaries.clone();
        let mut operation = json!({
            "kind": summary.kind,
            "target": summary.target_id,
            "migrated_calls": summary.migrated_calls,
        });
        if let Some(addition) = addition {
            operation["new_declaration"] = json!({"id":addition.id,"name":addition.name,"path":addition.path,"module":addition.module});
        }
        if let Some(addition) = type_addition {
            operation["new_declaration"] = json!({"id":addition.id,"name":addition.name,"kind":addition.kind,
                "path":addition.path,"module":addition.module,"identities":addition.expected_identities});
        }
        if let Some(field) = field_addition {
            operation["new_declaration"] = json!({"id":field.id,"name":field.name,"owner":field.owner,"kind":"field","path":field.path,"module":field.module});
        }
        if let Some(case) = variant_case_addition {
            operation["new_declaration"] = json!({"id":case.id,"name":case.name,"owner":case.owner,"kind":"variant_case","path":case.path,"module":case.module});
            operation["new_case_field"] = json!({"id":case.field_id,"name":case.field_name,"owner":case.id,"kind":"variant_field"});
        }
        if let Some(moved) = movement {
            operation["relocation"] = json!({"id":moved.id,"source_path":moved.source_path,"source_module":moved.source_module,"destination_path":moved.destination_path,"destination_module":moved.destination_module});
        }
        if let Some(added) = implementation_addition {
            operation["new_declaration"] = json!({"id":added.id,"owner":added.owner,"kind":"protocol_implementation","path":added.path,"module":added.module,"runtime_graph_declaration":false});
            operation["source_conformance"] = added.fact;
        }
        if generic_rename.is_some() {
            operation["generic_instances"] = json!({
                "preserved": true,
                "evidence": "exact_retained_checked_template_and_concrete_instance_hir",
                "target_execution": false,
            });
        }
        summaries.push(operation);
        let mut candidate = Self::finish(
            Arc::clone(&self.base),
            candidate,
            changes,
            summaries,
            Arc::clone(&self.base_targets),
            &targets,
        )?;
        candidate.expression_replacement_preview = replacement_preview;
        Ok(candidate)
    }

    /// Reconstruct all intentions from the base and compare the complete source
    /// diff/evidence bytes. A self-consistently rehashed capsule is insufficient.
    pub fn replay(
        base: Arc<ProjectRevision>,
        expected_base: &str,
        changes: &[SemanticChange],
        bytes: &[u8],
    ) -> Result<Self, Vec<Diagnostic>> {
        if bytes.len() > MAX_PROJECT_CANDIDATE_BYTES || changes.len() > MAX_CHANGES {
            return Err(capacity("candidate replay exceeds its bound"));
        }
        let mut candidate = Self::open(base, expected_base)?;
        for change in changes {
            candidate = candidate.apply(candidate.candidate_digest(), change)?;
        }
        if candidate.to_json().as_bytes() != bytes {
            return Err(stale("candidate evidence failed exact source replay"));
        }
        Ok(candidate)
    }

    pub fn to_json(&self) -> &str {
        &self.json
    }
    pub fn candidate_digest(&self) -> &str {
        &self.digest
    }
    pub fn revision(&self) -> &Arc<ProjectRevision> {
        &self.revision
    }
    pub fn base_revision(&self) -> &Arc<ProjectRevision> {
        &self.base
    }
    /// The isolated canonical text of the new expression from this
    /// candidate's last applied `replace_expression`, if any. `None` for a
    /// freshly opened candidate or one whose last change was a different
    /// kind. See the field doc on `expression_replacement_preview`.
    pub fn expression_replacement_preview(&self) -> Option<&str> {
        self.expression_replacement_preview.as_deref()
    }

    /// Comparison is descriptive, not a semantic-merge or compatibility proof.
    pub fn compare(&self, other: &Self) -> Result<String, Vec<Diagnostic>> {
        if self.base.project_revision() != other.base.project_revision() {
            return Err(stale(
                "candidate comparison requires the same base revision",
            ));
        }
        let targets = |candidate: &Self| {
            candidate
                .summaries
                .iter()
                .filter_map(|summary| summary["target"].as_str())
                .map(str::to_owned)
                .collect::<BTreeSet<_>>()
        };
        let left = targets(self);
        let right = targets(other);
        wire::render(
            json!({
                "schema": "semaprax.project-candidate-comparison.v1",
                "base_revision": self.base.project_revision(),
                "left": self.candidate_digest(), "right": other.candidate_digest(),
                "same_source_revision": self.revision.project_revision() == other.revision.project_revision(),
                "overlapping_targets": left.intersection(&right).collect::<Vec<_>>(),
                "classification": "descriptive_requires_revalidation_before_merge",
                "commit_authority": false,
            }),
            MAX_SEMANTIC_CHANGE_BYTES,
        )
    }

    fn require_candidate(&self, expected: &str) -> Result<(), Vec<Diagnostic>> {
        wire::validate_digest(expected)?;
        if expected != self.digest {
            return Err(stale("candidate digest is stale"));
        }
        Ok(())
    }

    fn finish(
        base: Arc<ProjectRevision>,
        revision: Arc<ProjectRevision>,
        changes: Vec<SemanticChange>,
        summaries: Vec<Value>,
        base_targets: Arc<Value>,
        targets: &Value,
    ) -> Result<Self, Vec<Diagnostic>> {
        let mut source_changes = Vec::new();
        if base.sources().len() != revision.sources().len() {
            return Err(invalid("candidate changed source inventory cardinality"));
        }
        for (before, after) in base.sources().iter().zip(revision.sources()) {
            if before.path() != after.path() {
                return Err(invalid("candidate changed declared source paths"));
            }
            if before.source() == after.source() {
                continue;
            }
            let diff = wire::source_diff(before.path(), before.source(), after.source())?;
            source_changes.push(json!({
                "path": before.path(), "base_digest": before.source_digest(),
                "candidate_digest": after.source_digest(), "replacement_source": after.source(),
                "source_diff_digest": wire::digest(b"semaprax.candidate.source-diff.v1\0", diff.as_bytes()),
                "source_diff": diff,
            }));
        }
        let introduced = summaries
            .iter()
            .filter_map(|s| s["new_declaration"]["id"].as_str())
            .chain(
                summaries
                    .iter()
                    .flat_map(|summary| {
                        summary["new_declaration"]["identities"]
                            .as_array()
                            .into_iter()
                            .flatten()
                    })
                    .filter_map(|identity| identity["id"].as_str()),
            )
            .collect::<BTreeSet<_>>();
        let deleted = summaries
            .iter()
            .filter(|summary| summary["kind"] == "delete_declaration")
            .filter_map(|summary| summary["target"].as_str())
            .collect::<BTreeSet<_>>();
        let selected = summaries
            .iter()
            .filter_map(|s| s["target"].as_str())
            .chain(introduced.iter().copied())
            .collect::<BTreeSet<_>>();
        let mut impacts = Vec::new();
        let bound_member_impacts = summaries
            .iter()
            .any(|summary| summary["new_declaration"]["identities"].is_array());
        let mut impact_bytes = 2usize;
        for id in selected {
            let options = WorkspaceImpactOptions::default();
            let before = if introduced.contains(id) && base.semantic.image_symbol(id).is_none() {
                Value::Null
            } else {
                serde_json::from_str::<Value>(&base.semantic_impact(
                    WorkspaceAnalysisTargetKind::Declaration,
                    id,
                    options,
                )?)
                .map_err(|_| invalid("invalid base impact"))?
            };
            let after = if revision.semantic.image_symbol(id).is_some() {
                serde_json::from_str::<Value>(&revision.semantic_impact(
                    WorkspaceAnalysisTargetKind::Declaration,
                    id,
                    options,
                )?)
                .map_err(|_| invalid("invalid candidate impact"))?
            } else if let Some(binding) = interface::binding(&revision, id)? {
                json!({"availability":"source_static_conformance_only","binding":binding,"cross_file_impact_available":false})
            } else if deleted.contains(id) {
                json!({"availability":"deleted_declaration","cross_file_impact_available":false})
            } else {
                return Err(invalid(
                    "candidate impact target is absent from runtime and source inventories",
                ));
            };
            let impact = json!({"target": id, "base": before, "candidate": after});
            if bound_member_impacts {
                impact_bytes = impact_bytes.saturating_add(
                    wire::render(impact.clone(), MAX_PROJECT_CANDIDATE_BYTES)?.len(),
                );
                if impact_bytes > MAX_PROJECT_CANDIDATE_BYTES {
                    return Err(capacity(
                        "type member impact inventory exceeds the candidate report bound",
                    ));
                }
            }
            impacts.push(impact);
        }
        let change_values = changes
            .iter()
            .map(|change| {
                serde_json::from_str::<Value>(change.to_json())
                    .map_err(|_| invalid("invalid retained change"))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let semantic_delta = wire::render(
            json!({"operations": summaries, "base_graph": base.semantic_graph_digest(), "candidate_graph": revision.semantic_graph_digest()}),
            MAX_SEMANTIC_CHANGE_BYTES,
        )?;
        let json = wire::render(
            json!({
                "schema": PROJECT_CANDIDATE_SCHEMA,
                "base_revision": base.project_revision(), "candidate_revision": revision.project_revision(),
                "base_graph_digest": base.semantic_graph_digest(), "candidate_graph_digest": revision.semantic_graph_digest(),
                "changes": change_values, "operations": summaries,
                "semantic_delta_digest": wire::digest(b"semaprax.candidate.semantic-delta.v1\0", semantic_delta.as_bytes()),
                "source_changes": source_changes, "impact": impacts,
                "validation": {"source_reparsed": true, "project_profile_admitted": true, "unresolved_holes": 0, "tests": "not_run"},
                "core_targets": {"base": base_targets.as_ref(), "candidate": targets},
                "requirements": SEMANTIC_CHANGE_REQUIREMENTS,
                "required_gates": ["affected_project_tests", "native_and_wasm_runtime_conformance", "full_quality_profile"],
                "nonclaims": ["no_commit_or_filesystem_authority", "not_external_consumer_compatibility", "not_behavioral_equivalence", "impact_uses_six_cross_file_edge_families_and_calls_inside_one_file", "no_target_or_test_execution", "no_typed_holes_or_semantic_merge_yet"],
            }),
            MAX_PROJECT_CANDIDATE_BYTES,
        )?;
        let digest = wire::digest(b"semaprax.project-candidate.v1\0", json.as_bytes());
        Ok(Self {
            base,
            revision,
            changes,
            summaries,
            base_targets,
            targets: targets.clone(),
            json,
            digest,
            source_review_cache: OnceLock::new(),
            base_explorer_image_cache: OnceLock::new(),
            candidate_explorer_image_cache: OnceLock::new(),
            expression_replacement_preview: None,
        })
    }
}

fn require_revision(revision: &ProjectRevision, expected: &str) -> Result<(), Vec<Diagnostic>> {
    wire::validate_digest(expected)?;
    if revision.project_revision() != expected {
        return Err(stale("semantic change base revision is stale"));
    }
    Ok(())
}

/// The rule of a method rename in a candidate, for a rename in an editor.
pub(super) fn method_rename_stands_alone(
    revision: &ProjectRevision,
    target: &str,
    name: &str,
) -> Result<(), Vec<Diagnostic>> {
    type_rename::method_stands_alone(&parse_revision(revision)?, target, name)
}

fn parse_revision(revision: &ProjectRevision) -> Result<Vec<Program>, Vec<Diagnostic>> {
    revision
        .sources()
        .iter()
        .filter(|source| source.source_graph_schema() != "semaprax.native-law.v1")
        .map(|source| crate::parse(source.source(), source.path()).map_err(|d| vec![d]))
        .collect()
}

/// Project the (possibly mutated) programs back to owned source bytes.
///
/// A source an intent never touched keeps its **exact base bytes** rather
/// than being re-derived through the canonical formatter (issue #274).
/// Re-deriving every source unconditionally was not merely wasted work: the
/// canonical formatter drops comments, so a candidate silently lost every
/// comment in every untouched source -- including compiler-bundled
/// dependency source, which `standard_dependencies::extend_sources` keeps
/// verbatim for an ordinary build and which no project can edit. That is
/// what forced the comment-free precondition to span the complete workspace,
/// making it unsatisfiable for any project depending on a commented bundled
/// package.
///
/// The preservation test is textual and exact: a program is "untouched" when
/// its canonical projection equals the canonical projection of the base
/// source at the same path. That holds for every source an intent did not
/// mutate, and it fails closed -- any intent that changes what canonical
/// source a program renders to falls through to the re-derived bytes and
/// their round-trip check, then gets back the comments of the base source
/// (`source_comments`). `planned` are sources an intent wrote itself.
fn materialize(
    base: &ProjectRevision,
    programs: &[Program],
    planned: &[SemanticWorkspaceSource],
) -> Result<Vec<SemanticWorkspaceSource>, Vec<Diagnostic>> {
    let base_sources = base
        .sources()
        .iter()
        .map(|source| (source.path(), source.source()))
        .collect::<BTreeMap<_, _>>();
    let mut total = 0usize;
    let mut sources = Vec::new();
    for program in programs {
        let (derived, overflow) = crate::bounded_output::with_limit(MAX_TOTAL_SOURCE_BYTES, || {
            crate::format::canonical(program)
        });
        if overflow {
            return Err(capacity("candidate canonical source exceeds its bound"));
        }
        let source = match preserved_base_source(&base_sources, &program.path, &derived)? {
            Some(pristine) => pristine,
            None => {
                let reparsed = crate::parse(&derived, &program.path).map_err(|d| vec![d])?;
                let (roundtrip, overflow) =
                    crate::bounded_output::with_limit(MAX_TOTAL_SOURCE_BYTES, || {
                        crate::format::canonical(&reparsed)
                    });
                if overflow {
                    return Err(stale(
                        "candidate source is not an exact canonical round trip",
                    ));
                }
                let settled = if roundtrip == derived {
                    derived
                } else {
                    // The parser read a short form of the intention (`+` on
                    // texts, a lent `str` joined to a `string`) and printed
                    // its explicit form. That text is the candidate when it
                    // is canonical itself; the checks that follow read it.
                    let settled = crate::parse(&roundtrip, &program.path).map_err(|d| vec![d])?;
                    let (again, overflow) =
                        crate::bounded_output::with_limit(MAX_TOTAL_SOURCE_BYTES, || {
                            crate::format::canonical(&settled)
                        });
                    if overflow || again != roundtrip {
                        return Err(stale(
                            "candidate source is not an exact canonical round trip",
                        ));
                    }
                    roundtrip
                };
                let base_source = base_sources.get(program.path.as_str()).copied();
                source_comments::kept(base_source, planned, program, &settled).unwrap_or(settled)
            }
        };
        total = total
            .checked_add(source.len())
            .ok_or_else(|| capacity("candidate source size overflow"))?;
        if total > MAX_TOTAL_SOURCE_BYTES {
            return Err(capacity("candidate sources exceed the Project bound"));
        }
        sources.push(SemanticWorkspaceSource {
            path: program.path.clone(),
            source,
        });
    }
    // Candidate intentions mutate executable programs. Native law modules are
    // separately selected specification sources and keep their exact base bytes.
    for source in base.sources() {
        if source.source_graph_schema() != "semaprax.native-law.v1" {
            continue;
        }
        total = total
            .checked_add(source.source().len())
            .ok_or_else(|| capacity("candidate source size overflow"))?;
        if total > MAX_TOTAL_SOURCE_BYTES {
            return Err(capacity("candidate sources exceed the Project bound"));
        }
        sources.push(SemanticWorkspaceSource {
            path: source.path().to_owned(),
            source: source.source().to_owned(),
        });
    }
    sources.sort_by(|left, right| left.path.cmp(&right.path));
    Ok(sources)
}

/// The base bytes at `path` when this intent left that program's canonical
/// projection exactly as the base source already projected to, otherwise
/// `None`. Returning `Some` is what lets an untouched commented source
/// survive a candidate unchanged; the cheap `derived == base` case covers an
/// already-canonical, comment-free base without a second parse.
fn preserved_base_source(
    base_sources: &BTreeMap<&str, &str>,
    path: &str,
    derived: &str,
) -> Result<Option<String>, Vec<Diagnostic>> {
    let Some(base_source) = base_sources.get(path).copied() else {
        return Ok(None);
    };
    if base_source == derived {
        return Ok(Some(base_source.to_owned()));
    }
    let base_program = crate::parse(base_source, path).map_err(|d| vec![d])?;
    let (base_canonical, overflow) =
        crate::bounded_output::with_limit(MAX_TOTAL_SOURCE_BYTES, || {
            crate::format::canonical(&base_program)
        });
    if overflow {
        return Err(capacity("candidate canonical source exceeds its bound"));
    }
    Ok((base_canonical == derived).then(|| base_source.to_owned()))
}

fn invariant_facts(programs: &[Program]) -> Value {
    let facts = programs.iter().map(|program| {
        let mut functions = program.functions.iter().collect::<Vec<_>>();
        for ty in &program.types {
            if let crate::ast::TypeDeclarationKind::Class { methods, .. } = &ty.kind { functions.extend(methods); }
        }
        let functions = functions.into_iter().map(|function| (function.stable_id.clone(), json!({"effects": function.effects, "requires": function.requires.len(), "ensures": function.ensures.len()}))).collect::<BTreeMap<_,_>>();
        (program.path.clone(), json!({"permits": program.permits, "functions": functions}))
    }).collect::<BTreeMap<_,_>>();
    json!(facts)
}

fn preserve_explicit_identities(
    base: &ProjectRevision,
    candidate: &ProjectRevision,
    addition: Option<&declaration::DeclarationAddition>,
    field: Option<&record_field::FieldAddition>,
    variant_case: Option<&variant_case::VariantCaseAddition>,
    movement: Option<&movement::DeclarationMove>,
    type_addition: Option<&type_declaration::TypeAddition>,
    deletion: Option<&deletion::DeclarationDeletion>,
) -> Result<(), Vec<Diagnostic>> {
    fn identities(revision: &ProjectRevision) -> Result<BTreeMap<String, Value>, Vec<Diagnostic>> {
        let graph: Value = serde_json::from_str(revision.semantic_graph())
            .map_err(|_| invalid("invalid retained graph"))?;
        Ok(graph["declarations"]
            .as_array()
            .ok_or_else(|| invalid("retained graph lacks declarations"))?
            .iter()
            .filter(|d| d["identity_origin"] == "explicit")
            .map(|d| (d["id"].as_str().unwrap_or_default().to_owned(), d.clone()))
            .collect())
    }
    let mut before = identities(base)?;
    let mut after = identities(candidate)?;
    if let Some(addition) = type_addition {
        for expected in &addition.expected_identities {
            let id = expected["id"]
                .as_str()
                .ok_or_else(|| invalid("planned type identity is invalid"))?;
            if before.contains_key(id) || after.remove(id).as_ref() != Some(expected) {
                return Err(invalid(
                    "candidate does not contain exactly the planned type and member identities",
                ));
            }
        }
    }
    if let Some(addition) = addition {
        let expected = json!({"id":addition.id,"kind":"function","identity_origin":"explicit","owner":null,"path":addition.path,"module":addition.module});
        if before.contains_key(&addition.id)
            || after.remove(&addition.id).as_ref() != Some(&expected)
        {
            return Err(invalid(
                "candidate does not contain exactly the planned added function identity",
            ));
        }
    }
    if let Some(field) = field {
        let expected = json!({"id":field.id,"kind":"field","identity_origin":"explicit","owner":field.owner,"path":field.path,"module":field.module});
        if before.contains_key(&field.id) || after.remove(&field.id).as_ref() != Some(&expected) {
            return Err(invalid(
                "candidate does not contain exactly the planned added field identity",
            ));
        }
    }
    if let Some(case) = variant_case {
        let expected_case = json!({"id":case.id,"kind":"variant_case","identity_origin":"explicit","owner":case.owner,"path":case.path,"module":case.module});
        let expected_field = json!({"id":case.field_id,"kind":"case_field","identity_origin":"explicit","owner":case.id,"path":case.path,"module":case.module});
        if before.contains_key(&case.id)
            || before.contains_key(&case.field_id)
            || after.remove(&case.id).as_ref() != Some(&expected_case)
            || after.remove(&case.field_id).as_ref() != Some(&expected_field)
        {
            return Err(invalid(
                "candidate does not contain exactly the planned variant case identities",
            ));
        }
    }
    if let Some(moved) = movement {
        let fact = before
            .get_mut(&moved.id)
            .ok_or_else(|| invalid("moved identity is absent from the original graph"))?;
        if fact["kind"] != "function"
            || !fact["owner"].is_null()
            || fact["path"] != moved.source_path
            || fact["module"] != moved.source_module
        {
            return Err(invalid(
                "moved identity does not match its exact original owner",
            ));
        }
        fact["path"] = json!(moved.destination_path);
        fact["module"] = json!(moved.destination_module);
    }
    if let Some(removed) = deletion {
        let fact = before
            .remove(&removed.id)
            .ok_or_else(|| invalid("deleted identity is absent from original graph"))?;
        if fact["kind"] != "function"
            || !fact["owner"].is_null()
            || fact["path"] != removed.path
            || after.contains_key(&removed.id)
        {
            return Err(invalid(
                "deleted identity does not match its exact original owner",
            ));
        }
    }
    if before != after {
        return Err(invalid(
            "candidate changed explicit declaration identities or ownership",
        ));
    }
    Ok(())
}

fn invalid(message: &'static str) -> Vec<Diagnostic> {
    vec![Diagnostic::io("SPX-G222", message)]
}
fn capacity(message: &'static str) -> Vec<Diagnostic> {
    vec![Diagnostic::io("SPX-G223", message)]
}
fn stale(message: &'static str) -> Vec<Diagnostic> {
    vec![Diagnostic::io("SPX-G224", message)]
}
