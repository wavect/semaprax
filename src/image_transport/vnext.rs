//! Additive v5 session with an explicit host policy and recoverable source refresh.
use super::*;
use crate::project::{CandidateTestPolicy, ProjectFrontendCache};
use crate::project_transport::codec::RequestId;
use std::path::PathBuf;

fn report_sha256(report: &str) -> String {
    crate::audit_capsule::sha256_digest(report.as_bytes())
}

mod analysis_boundary_bundle;
mod analysis_coverage;
mod candidate_archive_store;
mod candidate_dependency_navigation;
mod candidate_function_facets;
mod candidate_impact_navigation;
mod cleanup_dependencies;
mod commit;
mod contract_holes;
mod dependencies;
mod deployment_contract_evidence;
mod discovery;
mod draft_archive;
mod draft_merge;
mod draft_rebase;
mod draft_recovery;
mod environment_consumer_review;
mod environment_review;
mod explorer;
mod external_api_contract_delta;
mod external_api_contract_evidence;
mod function_instances;
mod function_reference;
mod generated_file_provenance;
mod hole_navigation;
mod hole_suggestions;
mod mcp;
mod mcp_catalog;
mod merge_preview;
mod package_graph;
mod projections;
mod read_batch;
mod read_batch_rpc;
mod recovery;
mod retained_reads;
mod retained_subjects;
mod retention_lifecycle;
mod review_facets;
mod source_review;
pub(super) mod symbol_diagnostics;
mod task_economics;
mod test_tasks;
pub use commit::GitCommitHost;
pub use mcp::{
    serve_mcp, McpSession, MAX_MCP_REQUEST_BYTES, MAX_MCP_RESPONSE_BYTES, MCP_PROTOCOL_VERSION,
};

pub const VNEXT_PROTOCOL_SCHEMA: &str = "semaprax.image-agent-protocol.v5";
pub const VNEXT_RESULT_SCHEMA: &str = "semaprax.image-agent-result.v5";
pub const VNEXT_APPLICATION_ERROR_DATA_SCHEMA: &str =
    "semaprax.image-agent-application-error-data.v1";

/// Structured final-session diagnostics retained inside `io::Error`.
#[derive(Debug)]
pub struct VNextSessionFailure {
    diagnostics: Vec<Diagnostic>,
}
impl VNextSessionFailure {
    pub fn diagnostics(&self) -> &[Diagnostic] {
        &self.diagnostics
    }
}
impl std::fmt::Display for VNextSessionFailure {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for (index, diagnostic) in self.diagnostics.iter().enumerate() {
            if index != 0 {
                formatter.write_str("; ")?;
            }
            write!(formatter, "{}: {}", diagnostic.code, diagnostic.message)?;
        }
        Ok(())
    }
}
impl std::error::Error for VNextSessionFailure {}

#[derive(Clone, Copy)]
enum PublicationOutcome {
    Published,
    Uncertain,
}

/// Selected by the host before opening a session; requests cannot change it.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct VNextPolicy {
    pub candidate_prepare: bool,
    pub diagnostics: bool,
    pub test_policy: Option<CandidateTestPolicy>,
    pub build_enabled: bool,
}

#[derive(Clone, Copy)]
pub(super) enum Action {
    ReadBatch,
    RetainedSubjects,
    Refresh,
    RefreshPreview,
    Commit,
    Targets,
    Build,
    ArtifactDelta,
    AnalysisArtifactEvidence,
    ContractExpressionCatalog,
    ContractHoleOpen,
    InterfaceDelta,
    ContractDelta,
    OwnershipDelta,
    SourceReview,
    CandidateMergePreview,
    HoleSummary,
    HolePage,
    HoleFillSuggestions,
    DraftExpressionCatalog,
    SymbolDiagnostics,
    DraftRecoveryExport,
    DraftRecoveryRestore,
    DraftArchiveExport,
    DraftArchiveRestore,
    DraftRebase,
    DraftMerge,
    Dependencies,
    AnalysisCoverage,
    CandidateAnalysisCoverage,
    CandidateAnalysisBoundaryBundle,
    CandidateDeploymentContractEvidence,
    CandidateEnvironmentReview,
    CandidateEnvironmentConsumerReview,
    CandidateExternalApiContractDelta,
    CandidateExternalApiContractEvidence,
    CandidateGeneratedFileProvenanceEvidence,
    PackageSummary,
    PackageConsumers,
    CleanupDependencies,
    CandidateCleanupDependencies,
    CandidateDependencySummary,
    CandidateDependencyPage,
    CandidateFunctionSummary,
    CandidateFunctionFacet,
    CandidateImpactSummary,
    CandidateImpactPage,
    CandidateArchiveStore,
    DraftArchiveStore,
    DependencySummary,
    DependencyPage,
    FunctionInstances,
    FunctionInstanceFacet,
    FunctionReferenceExport,
    FunctionReferenceResolve,
    CandidateTestTaskStart,
    CandidateTestTaskStatus,
    CandidateTestTaskCancel,
    CandidateTestTaskResult,
    AgentTaskComparison,
    ExplorerSummary,
    ExplorerPage,
    CandidateExplorerSummary,
    CandidateExplorerPage,
}

const REFRESH: Method = Method {
    name: "workspace/refresh",
    operation: Operation::VNext(Action::Refresh),
    parameters: &[
        REVISION,
        Parameter {
            name: "expected_new_project_revision",
            kind: ParameterKind::Digest,
            required: true,
        },
    ],
    query: false,
    payload_schema: "semaprax.image-workspace-refresh.v1",
};
const REFRESH_PREVIEW: Method = Method {
    name: "workspace/refresh-preview",
    operation: Operation::VNext(Action::RefreshPreview),
    parameters: &[REVISION],
    query: true,
    payload_schema: "semaprax.image-workspace-refresh-preview.v1",
};

pub struct VNextSession {
    manifest: PathBuf,
    snapshot: ProjectSnapshot,
    image: Arc<ProjectSemanticImage>,
    registry: candidates::Registry,
    policy: VNextPolicy,
    commit: Option<GitCommitHost>,
    started: bool,
    terminal: bool,
    frontend: Option<ProjectFrontendCache>,
    initial_frontend_work: Option<Value>,
    package_graph: Option<Arc<crate::package_semantic_graph::PackageSemanticGraph>>,
    package_attachment_closed: bool,
    read_batch_workers: Option<usize>,
    test_tasks: test_tasks::Registry,
    retention_lifecycle: Option<crate::semantic_retention_lifecycle::RetentionLifecycleCoordinator>,
    retention_lifecycle_outcome:
        Option<crate::semantic_retention_lifecycle::RetentionLifecycleOutcome>,
    candidate_archive_store: Option<crate::candidate_archive_store::CandidateArchiveStore>,
}

impl VNextSession {
    pub fn open(manifest: &Path, policy: VNextPolicy) -> Result<Self, Vec<Diagnostic>> {
        Self::open_inner(manifest, policy, None)
    }

    /// Opt-in invocation-owned AST reuse. Every load still authenticates source
    /// files and performs complete semantic, linking, and profile admission.
    pub fn open_with_frontend_cache(
        manifest: &Path,
        policy: VNextPolicy,
    ) -> Result<Self, Vec<Diagnostic>> {
        Self::open_inner(manifest, policy, Some(ProjectFrontendCache::new()))
    }

    /// Opt-in invocation-owned checked-module reuse as well as frontend reuse.
    /// Fresh source authority, invalidation, linking, and profile admission stay
    /// mandatory; requests cannot select or seed this host-created cache.
    pub fn open_with_semantic_cache(
        manifest: &Path,
        policy: VNextPolicy,
    ) -> Result<Self, Vec<Diagnostic>> {
        Self::open_inner(
            manifest,
            policy,
            Some(ProjectFrontendCache::new_with_semantic_cache()),
        )
    }

    /// Reuse opaque compiler-created or store-authenticated cache state. Live
    /// source authentication and exact-input admission still occur on opening.
    pub fn open_with_retained_semantic_cache(
        manifest: &Path,
        policy: VNextPolicy,
        cache: ProjectFrontendCache,
    ) -> Result<Self, Vec<Diagnostic>> {
        if !cache.is_semantic_cache_enabled() {
            return Err(failure(
                "SPX-G280",
                "retained semantic cache requires explicit checked-module mode",
            ));
        }
        Self::open_inner(manifest, policy, Some(cache))
    }

    /// Retain a historical compiler cache through the live source boundary.
    /// This host API does not write storage, grant approval or publish source.
    pub fn retained_semantic_cache(&mut self) -> Result<ProjectFrontendCache, Vec<Diagnostic>> {
        if self.terminal {
            return Err(failure(
                "SPX-G280",
                "terminal sessions cannot export a semantic cache",
            ));
        }
        let cache = self
            .frontend
            .as_ref()
            .filter(|cache| cache.is_semantic_cache_enabled())
            .ok_or_else(|| failure("SPX-G280", "semantic cache export requires its host opt-in"))?;
        self.snapshot
            .with_authenticated_request(|_| Ok(cache.fork()))
    }

    fn open_inner(
        manifest: &Path,
        policy: VNextPolicy,
        cache: Option<ProjectFrontendCache>,
    ) -> Result<Self, Vec<Diagnostic>> {
        if !manifest.is_absolute()
            || (!policy.candidate_prepare
                && (policy.diagnostics || policy.test_policy.is_some() || policy.build_enabled))
        {
            return Err(failure("SPX-G280", "v5 requires an absolute host manifest and candidate preparation for diagnostics, tests, or builds"));
        }
        let (mut snapshot, frontend, initial_frontend_work) = if let Some(cache) = cache {
            let (snapshot, cache, work) =
                crate::project::load_snapshot_with_frontend(manifest, cache)?;
            (snapshot, Some(cache), Some(work))
        } else {
            (crate::project::load_snapshot(manifest)?, None, None)
        };
        if manifest != snapshot.root().join("semaprax.toml") {
            return Err(failure(
                "SPX-G280",
                "v5 manifest must be its exact authenticated canonical absolute path",
            ));
        }
        let image = snapshot.with_authenticated_request(|snapshot| {
            ProjectSemanticImage::derive(snapshot.retain_revision(), snapshot.project_revision())
        })?;
        Ok(Self {
            manifest: manifest.to_owned(),
            snapshot,
            image: Arc::new(image),
            registry: candidates::Registry::default(),
            policy,
            commit: None,
            started: false,
            terminal: false,
            frontend,
            initial_frontend_work,
            package_graph: None,
            package_attachment_closed: false,
            read_batch_workers: None,
            test_tasks: test_tasks::Registry::new(),
            retention_lifecycle: None,
            retention_lifecycle_outcome: None,
            candidate_archive_store: None,
        })
    }

    /// Attach source-publication authority only before accepting any frame.
    pub fn with_git_commit_host(mut self, host: GitCommitHost) -> Result<Self, Vec<Diagnostic>> {
        if self.started
            || self.commit.is_some()
            || !self.policy.candidate_prepare
            || host.manifest() != self.manifest
        {
            return Err(failure("SPX-G280", "Git publication host must be attached once before requests and match the session manifest"));
        }
        self.commit = Some(host);
        Ok(self)
    }

    /// Select the wire read-batch method once before any request is accepted.
    /// Request bytes cannot choose workers or expand the immutable read subset.
    pub fn with_read_batch_workers(mut self, workers: usize) -> Result<Self, Vec<Diagnostic>> {
        if !(1..=4).contains(&workers)
            || self.started
            || self.terminal
            || self.package_attachment_closed
            || self.read_batch_workers.is_some()
        {
            return Err(failure(
                "SPX-G294",
                "wire read batches require one startup selection of one through four workers",
            ));
        }
        self.read_batch_workers = Some(workers);
        Ok(self)
    }

    /// Out-of-band host approval; deliberately not a protocol method.
    pub fn approve_git_commit(
        &mut self,
        candidate_digest: &str,
    ) -> Result<String, Vec<Diagnostic>> {
        if self.started {
            return Err(failure(
                "SPX-G280",
                "v5 host approvals must precede the first frame",
            ));
        }
        self.commit
            .as_mut()
            .ok_or_else(|| {
                failure(
                    "SPX-G280",
                    "v5 source-publication authority was not selected",
                )
            })?
            .approve(candidate_digest)
    }

    pub fn image_revision(&self) -> &str {
        self.image.image_digest()
    }
    pub fn is_terminal(&self) -> bool {
        self.terminal
    }
    pub fn policy(&self) -> VNextPolicy {
        self.policy
    }

    /// Exact compiler-work report from the authenticated source admission that
    /// opened this session. It is observational data and carries no retained
    /// cache, source handle, storage selector, or publication authority.
    pub fn initial_frontend_work(&self) -> Option<&Value> {
        self.initial_frontend_work.as_ref()
    }

    /// Notifications and invalid frames never perform semantic work or refresh.
    pub fn handle_frame(&mut self, frame: &[u8]) -> Option<Vec<u8>> {
        self.package_attachment_closed = true;
        if self.terminal || frame.is_empty() {
            return None;
        }
        self.started = true;
        if frame.len() > MAX_REQUEST_BYTES {
            self.terminal = true;
            return Some(codec::bounded_error_response(
                None,
                codec::PARSE_ERROR,
                "request exceeds configured byte limit",
                MAX_RESPONSE_BYTES,
            ));
        }
        let request = match codec::decode_request(frame) {
            Ok(request) => request,
            Err(error) => {
                return (!error.suppress_response).then(|| {
                    codec::bounded_error_response(
                        error.response_id.as_ref(),
                        error.code,
                        &error.message,
                        MAX_RESPONSE_BYTES,
                    )
                })
            }
        };
        let RequestKind::Call(id) = request.kind else {
            return None;
        };
        let available = session_methods(
            &self.policy,
            self.commit.is_some(),
            self.package_graph.is_some(),
            self.read_batch_workers.is_some(),
            self.candidate_archive_store.is_some(),
        );
        let Some(method) = available
            .iter()
            .copied()
            .find(|method| method.name == request.method)
        else {
            return Some(codec::bounded_error_response(
                Some(&id),
                -32601,
                "method is unavailable in the host-selected v5 session",
                MAX_RESPONSE_BYTES,
            ));
        };
        let params = request.params.unwrap_or_default();
        if let Err(message) = validate_parameters(method, &params) {
            return Some(codec::bounded_error_response(
                Some(&id),
                codec::INVALID_PARAMS,
                &message,
                MAX_RESPONSE_BYTES,
            ));
        }
        // This check precedes every extension or historical candidate lookup.
        if params
            .get("image_revision")
            .is_some_and(|expected| expected.as_str() != Some(self.image.image_digest()))
        {
            return Some(error_response(
                &id,
                &failure("SPX-G282", "v5 expected image revision is stale"),
            ));
        }
        if self.test_tasks.is_active()
            && !matches!(
                method.operation,
                Operation::VNext(Action::Refresh | Action::RefreshPreview)
            )
        {
            if let Err(errors) = self.snapshot.with_authenticated_request(|_| Ok(())) {
                self.test_tasks.invalidate();
                self.terminal = true;
                return Some(error_response(&id, &errors));
            }
        }
        let response = match method.operation {
            Operation::VNext(Action::ReadBatch) => {
                self.read_batch_request(&id, &params, &available)
            }
            Operation::VNext(Action::Refresh) => self.refresh(&id, &params, false),
            Operation::VNext(Action::RefreshPreview) => self.refresh(&id, &params, true),
            Operation::VNext(Action::Commit) => self.commit_request(&id, method, &params),
            Operation::VNext(Action::CandidateArchiveStore) => {
                self.candidate_archive_store_request(&id, &params)
            }
            Operation::VNext(Action::DraftArchiveStore) => {
                self.draft_archive_store_request(&id, &params)
            }
            Operation::VNext(
                action @ (Action::CandidateTestTaskStart
                | Action::CandidateTestTaskStatus
                | Action::CandidateTestTaskCancel
                | Action::CandidateTestTaskResult),
            ) => self.test_task_request(&id, action, &params),
            _ => self.ordinary_request(&id, method, &params, &available),
        };
        Some(response)
    }

    fn test_task_request(
        &mut self,
        id: &RequestId,
        action: Action,
        params: &Map<String, Value>,
    ) -> Vec<u8> {
        let authenticated = self.snapshot.with_authenticated_request(|_| Ok(()));
        if let Err(errors) = authenticated {
            self.test_tasks.invalidate();
            self.terminal = true;
            return error_response(id, &errors);
        }
        let Some(policy) = self.policy.test_policy.as_ref() else {
            return error_response(
                id,
                &failure("SPX-G365", "candidate test task policy is unavailable"),
            );
        };
        match self
            .test_tasks
            .request(action, params, &self.image, &self.registry, policy)
        {
            Ok(payload) => response(id, &self.image, payload),
            Err(errors) => error_response(id, &errors),
        }
    }

    fn ordinary_request(
        &mut self,
        id: &RequestId,
        method: &Method,
        params: &Map<String, Value>,
        available: &[&'static Method],
    ) -> Vec<u8> {
        let image = &self.image;
        let registry = &self.registry;
        let package_graph = self.package_graph.as_deref();
        let policy = &self.policy;
        let commit_enabled = self.commit.is_some();
        let prepared = self.snapshot.with_authenticated_request(|_| {
            let (payload, mutation) = match method.operation {
                Operation::Capabilities
                | Operation::Schemas
                | Operation::Instructions
                | Operation::Client
                | Operation::Catalog => (
                    discovery::payload(method, params, available, policy, commit_enabled)?,
                    candidates::Mutation::None,
                ),
                Operation::VNext(
                    action @ (Action::Targets
                    | Action::Build
                    | Action::ArtifactDelta
                    | Action::AnalysisArtifactEvidence),
                ) => (
                    projections::prepare(action, params, image, registry)?,
                    candidates::Mutation::None,
                ),
                Operation::VNext(Action::InterfaceDelta) => (
                    review_facets::interface_delta(params, image, registry)?,
                    candidates::Mutation::None,
                ),
                Operation::VNext(Action::ContractDelta) => (
                    review_facets::contract_delta(params, image, registry)?,
                    candidates::Mutation::None,
                ),
                Operation::VNext(Action::OwnershipDelta) => (
                    review_facets::ownership_delta(params, image, registry)?,
                    candidates::Mutation::None,
                ),
                Operation::VNext(Action::SourceReview) => (
                    source_review::prepare(params, image, registry)?,
                    candidates::Mutation::None,
                ),
                Operation::VNext(Action::CandidateMergePreview) => (
                    merge_preview::prepare(params, image, registry)?,
                    candidates::Mutation::None,
                ),
                Operation::VNext(
                    action @ (Action::HoleSummary
                    | Action::HolePage
                    | Action::DraftExpressionCatalog),
                ) => (
                    hole_navigation::prepare(action, params, image, registry)?,
                    candidates::Mutation::None,
                ),
                Operation::VNext(Action::SymbolDiagnostics) => (
                    symbol_diagnostics::prepare(params, image, registry)?,
                    candidates::Mutation::None,
                ),
                Operation::VNext(Action::RetainedSubjects) => (
                    retained_subjects::prepare(params, image, registry)?,
                    candidates::Mutation::None,
                ),
                Operation::VNext(Action::HoleFillSuggestions) => (
                    hole_suggestions::prepare(params, image, registry)?,
                    candidates::Mutation::None,
                ),
                Operation::VNext(
                    action @ (Action::ContractExpressionCatalog | Action::ContractHoleOpen),
                ) => contract_holes::prepare(action, params, image, registry)?,
                Operation::VNext(Action::Dependencies) => (
                    dependencies::prepare(params, image)?,
                    candidates::Mutation::None,
                ),
                Operation::VNext(action @ (Action::PackageSummary | Action::PackageConsumers)) => (
                    package_graph::prepare(action, params, image, package_graph)?,
                    candidates::Mutation::None,
                ),
                Operation::VNext(Action::AnalysisCoverage) => (
                    analysis_coverage::prepare(params, image)?,
                    candidates::Mutation::None,
                ),
                Operation::VNext(Action::CandidateAnalysisCoverage) => (
                    analysis_coverage::prepare_candidate(params, image, registry)?,
                    candidates::Mutation::None,
                ),
                Operation::VNext(Action::CandidateAnalysisBoundaryBundle) => (
                    analysis_boundary_bundle::prepare(params, image, registry)?,
                    candidates::Mutation::None,
                ),
                Operation::VNext(Action::CandidateDeploymentContractEvidence) => (
                    deployment_contract_evidence::prepare(params, image, registry)?,
                    candidates::Mutation::None,
                ),
                Operation::VNext(Action::CandidateEnvironmentReview) => (
                    environment_review::prepare(params, image, registry)?,
                    candidates::Mutation::None,
                ),
                Operation::VNext(Action::CandidateEnvironmentConsumerReview) => (
                    environment_consumer_review::prepare(params, image, registry, package_graph)?,
                    candidates::Mutation::None,
                ),
                Operation::VNext(Action::CandidateExternalApiContractDelta) => (
                    external_api_contract_delta::prepare(params, image, registry)?,
                    candidates::Mutation::None,
                ),
                Operation::VNext(Action::CandidateExternalApiContractEvidence) => (
                    external_api_contract_evidence::prepare(params, image, registry)?,
                    candidates::Mutation::None,
                ),
                Operation::VNext(Action::CandidateGeneratedFileProvenanceEvidence) => (
                    generated_file_provenance::prepare(params, image, registry)?,
                    candidates::Mutation::None,
                ),
                Operation::VNext(Action::AgentTaskComparison) => (
                    task_economics::prepare(params, image)?,
                    candidates::Mutation::None,
                ),
                Operation::VNext(
                    action @ (Action::FunctionInstances | Action::FunctionInstanceFacet),
                ) => (
                    function_instances::prepare(action, params, image)?,
                    candidates::Mutation::None,
                ),
                Operation::VNext(
                    action @ (Action::FunctionReferenceExport | Action::FunctionReferenceResolve),
                ) => (
                    function_reference::prepare(action, params, image)?,
                    candidates::Mutation::None,
                ),
                Operation::VNext(Action::CleanupDependencies) => (
                    cleanup_dependencies::prepare(params, image)?,
                    candidates::Mutation::None,
                ),
                Operation::VNext(Action::CandidateCleanupDependencies) => (
                    cleanup_dependencies::prepare_candidate(params, image, registry)?,
                    candidates::Mutation::None,
                ),
                Operation::VNext(
                    action @ (Action::CandidateDependencySummary | Action::CandidateDependencyPage),
                ) => (
                    candidate_dependency_navigation::prepare(action, params, image, registry)?,
                    candidates::Mutation::None,
                ),
                Operation::VNext(
                    action @ (Action::CandidateFunctionSummary | Action::CandidateFunctionFacet),
                ) => (
                    candidate_function_facets::prepare(action, params, image, registry)?,
                    candidates::Mutation::None,
                ),
                Operation::VNext(
                    action @ (Action::CandidateImpactSummary | Action::CandidateImpactPage),
                ) => (
                    candidate_impact_navigation::prepare(action, params, image, registry)?,
                    candidates::Mutation::None,
                ),
                Operation::VNext(action @ (Action::ExplorerSummary | Action::ExplorerPage)) => (
                    explorer::image(action, params, image)?,
                    candidates::Mutation::None,
                ),
                Operation::VNext(
                    action @ (Action::CandidateExplorerSummary | Action::CandidateExplorerPage),
                ) => (
                    explorer::candidate(
                        action,
                        params,
                        image,
                        registry.candidate(text(params, "candidate_revision"))?,
                    )?,
                    candidates::Mutation::None,
                ),
                Operation::VNext(action @ (Action::DependencySummary | Action::DependencyPage)) => {
                    (
                        dependencies::prepare_navigation(action, params, image)?,
                        candidates::Mutation::None,
                    )
                }
                Operation::VNext(
                    action @ (Action::DraftRecoveryExport | Action::DraftRecoveryRestore),
                ) => draft_recovery::prepare(action, params, image, registry)?,
                Operation::VNext(
                    action @ (Action::DraftArchiveExport | Action::DraftArchiveRestore),
                ) => draft_archive::prepare(action, params, image, registry)?,
                Operation::VNext(Action::DraftRebase) => {
                    draft_rebase::prepare(params, image, registry)?
                }
                Operation::VNext(Action::DraftMerge) => {
                    draft_merge::prepare(params, image, registry)?
                }
                Operation::Candidate(candidates::Action::Diagnostic(_)) => {
                    candidates::diagnostics::prepare(
                        method,
                        params,
                        image,
                        registry,
                        policy.test_policy.as_ref(),
                    )?
                }
                Operation::Candidate(_) => candidates::prepare(
                    method,
                    params,
                    image,
                    registry,
                    policy.test_policy.as_ref(),
                )?,
                _ => (dispatch(method, params, image)?, candidates::Mutation::None),
            };
            registry.admit(&mutation)?;
            let response = response(id, image, payload);
            let mutation = if codec::is_overflow_response(&response) {
                candidates::Mutation::None
            } else {
                mutation
            };
            Ok((response, mutation))
        });
        match prepared {
            Ok((response, mutation)) => {
                self.registry.commit(mutation);
                response
            }
            Err(errors) => error_response(id, &errors),
        }
    }

    fn refresh(&mut self, id: &RequestId, params: &Map<String, Value>, preview: bool) -> Vec<u8> {
        // Do not touch/revive the old absorbing snapshot. Recovery independently
        // opens the one host-bound manifest and requires the expected new subject.
        let prepared = (|| {
            // Fork only compiler-owned AST/optional checked-module entries;
            // newly held handles and bytes are authenticated independently even
            // for unchanged sources. Preview and failures never adopt this fork.
            let (mut snapshot, frontend, frontend_work) = match &self.frontend {
                Some(cache) => {
                    let (snapshot, cache, work) =
                        crate::project::load_snapshot_with_frontend(&self.manifest, cache.fork())?;
                    (snapshot, Some(cache), Some(work))
                }
                None => (crate::project::load_snapshot(&self.manifest)?, None, None),
            };
            if self.manifest != snapshot.root().join("semaprax.toml")
                || snapshot.manifest().to_canonical_toml()
                    != self.image.revision().manifest().to_canonical_toml()
            {
                return Err(failure(
                    "SPX-G283",
                    "v5 refresh cannot change its host-bound canonical manifest configuration",
                ));
            }
            if !preview
                && snapshot.project_revision() != text(params, "expected_new_project_revision")
            {
                return Err(failure(
                    "SPX-G282",
                    "v5 refresh source revision differs from the caller expectation",
                ));
            }
            let (image, bytes) = snapshot.with_authenticated_request(|fresh| {
                let candidate_image = ProjectSemanticImage::derive(fresh.retain_revision(), fresh.project_revision())?;
                let reused = candidate_image.image_digest() == self.image.image_digest();
                if reused && candidate_image.to_json() != self.image.to_json() {
                    return Err(failure("SPX-G283", "v5 unchanged image identity has inconsistent canonical bytes"));
                }
                let image = if reused { Arc::clone(&self.image) } else { Arc::new(candidate_image) };
                if preview {
                    let mut payload = json!({"schema":"semaprax.image-workspace-refresh-preview.v1",
                        "old_image_revision":self.image.image_digest(),"observed_image_revision":image.image_digest(),
                        "observed_project_revision":image.revision().project_revision(),"workspace_revision":image.revision().workspace_revision(),
                        "manifest_changed":false,"source_authority":false,"current_state_replaced":false,"requires_explicit_refresh":true});
                    if let Some(work) = &frontend_work { payload["frontend_work"] = work.clone(); }
                    let bytes = response(id, &self.image, payload);
                    if codec::is_overflow_response(&bytes) { return Err(failure("SPX-G281", "v5 refresh preview response exceeds its byte bound")); }
                    return Ok((image, bytes));
                }
                let inventory = self.registry.refresh_inventory();
                let mut payload = json!({"schema":"semaprax.image-workspace-refresh.v1",
                    "old_image_revision":self.image.image_digest(),"image_revision":image.image_digest(),
                    "old_project_revision":self.image.revision().project_revision(),"project_revision":image.revision().project_revision(),
                    "workspace_revision":image.revision().workspace_revision(),"image_arc_reused":reused,
                    "retained_candidates":inventory["retained_candidates"],"cleared_drafts":inventory["cleared_drafts"],"cleared_attempts":inventory["cleared_attempts"],
                    "manifest_changed":false,"source_authority":false,"recovery":"explicit_fresh_snapshot",
                    "nonclaims":["no_implicit_candidate_rebase","no_draft_or_attempt_remapping","no_source_publication","no_incremental_build_claim"]});
                if let Some(work) = &frontend_work { payload["frontend_work"] = work.clone(); }
                let bytes = response(id, &image, payload);
                if codec::is_overflow_response(&bytes) { return Err(failure("SPX-G281", "v5 refresh response exceeds its byte bound")); }
                Ok((image, bytes))
            })?;
            Ok((snapshot, image, frontend, bytes))
        })();
        match prepared {
            Ok((snapshot, image, frontend, response)) => {
                if !preview {
                    self.test_tasks.invalidate();
                    self.snapshot = snapshot;
                    self.image = image;
                    self.frontend = frontend;
                    self.registry.clear_transients();
                }
                response
            }
            Err(errors) => error_response(id, &errors),
        }
    }

    fn commit_request(
        &mut self,
        id: &RequestId,
        method: &Method,
        params: &Map<String, Value>,
    ) -> Vec<u8> {
        let Some(host) = self.commit.as_mut() else {
            return error_response(
                id,
                &failure("SPX-G280", "v5 source-publication authority is unavailable"),
            );
        };
        let result = match method.name {
            // Immutable outcome/status remain inspectable after an uncertain
            // publication even if held source authentication now fails.
            "source-commit/status" => Ok(host.status()),
            "candidate/commit-report" => host.report(params),
            "candidate/commit" => {
                let candidate = self.snapshot.with_authenticated_request(|snapshot| {
                    let candidate = self.registry.candidate(text(params, "candidate_revision"))?;
                    if candidate.base_revision().project_revision() != snapshot.project_revision() {
                        return Err(failure("SPX-G282", "v5 publication requires a candidate based on the current held source revision"));
                    }
                    Ok(Arc::clone(candidate))
                });
                // The Git authority owns replay, one CAS, and uncertain outcome
                // checks. Generic post-request authentication must not replace
                // a post-publication G267 outcome with an ordinary stale error.
                candidate.and_then(|candidate| host.execute(&candidate, &self.manifest, params))
            }
            _ => Err(failure("SPX-G280", "unknown v5 publication operation")),
        };
        match result {
            Ok(payload) => response(id, &self.image, payload),
            Err(errors) => error_response(id, &errors),
        }
    }

    pub fn finish(&mut self) -> Result<(), Vec<Diagnostic>> {
        self.test_tasks.invalidate();
        let final_check = self.snapshot.with_authenticated_request(|_| Ok(()));
        if self.commit.as_ref().is_some_and(GitCommitHost::is_terminal) {
            let published = self
                .commit
                .as_ref()
                .is_some_and(|host| host.status()["state"] == "published");
            final_check.map_err(|mut errors| {
                let mut classified = failure("SPX-G287", if published {
                    "Git host status remains published; later final source authentication failed; retain the successful publication receipt and do not replay its commit"
                } else {
                    "Git host status remains publication_uncertain; final source authentication also failed; inspect host status and the Git ref before retrying"
                });
                classified.append(&mut errors);
                classified
            })
        } else {
            final_check
        }
    }
}

#[cfg(test)]
fn methods(policy: &VNextPolicy, commit_enabled: bool) -> Vec<&'static Method> {
    session_methods(policy, commit_enabled, false, false, false)
}

fn session_methods(
    policy: &VNextPolicy,
    commit_enabled: bool,
    package_attached: bool,
    read_batch_selected: bool,
    candidate_archive_store_selected: bool,
) -> Vec<&'static Method> {
    use candidates::diagnostics::Action as DiagnosticAction;
    let mut methods = candidates::diagnostics::methods(policy.test_policy.is_some())
        .into_iter()
        .filter(|method| match method.operation {
            Operation::Candidate(candidates::Action::Diagnostic(
                DiagnosticAction::ProtocolConformance,
            )) => true,
            Operation::Candidate(candidates::Action::Diagnostic(
                DiagnosticAction::ExpressionHoleOpen
                | DiagnosticAction::InterfaceCatalog
                | DiagnosticAction::Delta
                | DiagnosticAction::DeltaCatalog,
            )) => policy.candidate_prepare,
            Operation::Candidate(candidates::Action::Diagnostic(_)) => policy.diagnostics,
            Operation::Candidate(_) => policy.candidate_prepare,
            _ => true,
        })
        .collect::<Vec<_>>();
    methods.push(&REFRESH);
    methods.push(&REFRESH_PREVIEW);
    if read_batch_selected {
        methods.push(read_batch_rpc::method());
    }
    methods.push(dependencies::method());
    methods.push(analysis_coverage::method());
    methods.push(task_economics::method());
    methods.extend(function_instances::methods());
    methods.extend(function_reference::methods());
    if package_attached {
        methods.extend(package_graph::methods());
    }
    methods.push(cleanup_dependencies::method());
    methods.extend(dependencies::navigation_methods());
    methods.extend(explorer::image_methods());
    methods.extend(projections::methods(policy.build_enabled));
    methods.extend(review_facets::methods(policy));
    if policy.test_policy.is_some() {
        methods.extend(test_tasks::methods());
    }
    if policy.candidate_prepare {
        methods.push(retained_subjects::method());
        methods.push(source_review::method());
        methods.push(merge_preview::method());
        methods.push(analysis_coverage::candidate_method());
        methods.push(analysis_boundary_bundle::method());
        methods.push(deployment_contract_evidence::method());
        methods.push(environment_review::method());
        if package_attached {
            methods.push(environment_consumer_review::method());
        }
        methods.push(external_api_contract_delta::method());
        methods.push(external_api_contract_evidence::method());
        methods.push(generated_file_provenance::method());
        methods.extend(hole_navigation::methods());
        methods.push(hole_suggestions::method());
        methods.push(cleanup_dependencies::candidate_method());
        methods.extend(candidate_dependency_navigation::methods());
        methods.extend(explorer::candidate_methods());
        methods.extend(candidate_function_facets::methods());
        methods.extend(candidate_impact_navigation::methods());
        methods.extend(draft_recovery::methods());
        methods.extend(draft_archive::methods());
        methods.push(draft_rebase::method());
        methods.push(draft_merge::method());
        methods.extend(contract_holes::methods());
        if candidate_archive_store_selected {
            methods.extend(candidate_archive_store::methods());
        }
    }
    if commit_enabled {
        methods.extend(commit::methods());
    }
    methods.sort_by_key(|method| method.name);
    methods
}

fn response(id: &RequestId, image: &ProjectSemanticImage, payload: Value) -> Vec<u8> {
    let mut envelope = json!({"schema":VNEXT_RESULT_SCHEMA,"protocol":VNEXT_PROTOCOL_SCHEMA,
        "image_revision":image.image_digest(),"project_revision":image.revision().project_revision(),"payload":payload});
    envelope.sort_all_objects();
    codec::bounded_success_response(id, &envelope.to_string(), MAX_RESPONSE_BYTES)
}
fn failure(code: &'static str, message: &'static str) -> Vec<Diagnostic> {
    vec![Diagnostic::io(code, message)]
}
fn error_response(id: &RequestId, errors: &[Diagnostic]) -> Vec<u8> {
    if errors.is_empty() {
        return codec::bounded_error_response(Some(id), -32000, "", MAX_RESPONSE_BYTES);
    }
    let mut data = String::from("{\"schema\":");
    data.push_str(&crate::diagnostic::quote_json(
        VNEXT_APPLICATION_ERROR_DATA_SCHEMA,
    ));
    data.push_str(",\"diagnostics\":[");
    for (index, diagnostic) in errors.iter().enumerate() {
        if index != 0 {
            data.push(',');
        }
        data.push_str(&diagnostic.json());
    }
    data.push_str("]}");
    codec::bounded_application_error_response_with_data(
        id,
        &diagnostics(errors),
        &data,
        MAX_RESPONSE_BYTES,
    )
}

/// The embedding host supplies both streams and the already configured session.
pub fn serve_vnext<R: BufRead, W: Write>(
    input: R,
    output: W,
    mut session: VNextSession,
) -> io::Result<()> {
    let limits = StdioLimits::new(MAX_REQUEST_BYTES, MAX_RESPONSE_BYTES).expect("fixed v5 limits");
    let mut input = FrameReader::new(input, limits);
    let mut output = FrameWriter::new(output, limits);
    let result = (|| {
        loop {
            let response = match input.read_frame()? {
                Frame::Eof => break,
                Frame::OversizedTerminal => {
                    output.write_response(&codec::bounded_error_response(
                        None,
                        codec::PARSE_ERROR,
                        "request exceeds configured byte limit",
                        MAX_RESPONSE_BYTES,
                    ))?;
                    break;
                }
                Frame::Data(frame) => session.handle_frame(&frame),
            };
            if let Some(response) = response {
                output.write_response(&response)?;
            }
            if session.is_terminal() {
                break;
            }
        }
        Ok(())
    })();
    // Authenticate even after stream failure. Preserve the distinction between
    // an ordinary failed request and an already attempted Git publication.
    let final_check = session.finish();
    let outcome = session
        .commit
        .as_ref()
        .filter(|host| host.is_terminal())
        .map(|host| {
            if host.status()["state"] == "published" {
                PublicationOutcome::Published
            } else {
                PublicationOutcome::Uncertain
            }
        });
    finish_stream(result, final_check, outcome)
}

fn finish_stream(
    stream: io::Result<()>,
    final_check: Result<(), Vec<Diagnostic>>,
    outcome: Option<PublicationOutcome>,
) -> io::Result<()> {
    match (stream, final_check) {
        (Ok(()), Ok(())) => Ok(()),
        (Ok(()), Err(diagnostics)) => Err(io::Error::other(VNextSessionFailure { diagnostics })),
        (Err(stream_error), final_check) => {
            let mut diagnostics = match outcome {
                Some(PublicationOutcome::Published) => failure("SPX-G287", "v5 transport I/O failed after Git host status published; publication remains known successful; retain or inspect its receipt and do not replay the commit"),
                Some(PublicationOutcome::Uncertain) => failure("SPX-G287", "v5 transport I/O failed after Git host status publication_uncertain; inspect host status and the Git ref before retrying"),
                None => Vec::new(),
            };
            if let Err(mut authentication_errors) = final_check {
                diagnostics.append(&mut authentication_errors);
            }
            if diagnostics.is_empty() {
                return Err(stream_error);
            }
            diagnostics.push(Diagnostic::io(
                "SPX-G280",
                format!(
                    "v5 transport stream failed with I/O kind {:?}",
                    stream_error.kind()
                ),
            ));
            Err(io::Error::other(VNextSessionFailure { diagnostics }))
        }
    }
}

#[cfg(test)]
mod stream_failure_tests {
    use super::*;
    #[test]
    fn typed_final_failure_preserves_original_codes() {
        let error = finish_stream(
            Ok(()),
            Err(failure(
                "SPX-G287",
                "published outcome with later source drift",
            )),
            Some(PublicationOutcome::Published),
        )
        .unwrap_err();
        let retained = error
            .get_ref()
            .unwrap()
            .downcast_ref::<VNextSessionFailure>()
            .unwrap();
        assert_eq!(retained.diagnostics()[0].code, "SPX-G287");
        assert!(error.to_string().contains("published outcome"));
    }
    #[test]
    fn stream_errors_preserve_outcome_and_final_authentication() {
        for (outcome, text) in [
            (PublicationOutcome::Published, "known successful"),
            (PublicationOutcome::Uncertain, "publication_uncertain"),
        ] {
            let error = finish_stream(
                Err(io::Error::from(io::ErrorKind::BrokenPipe)),
                Err(failure("SPX-G251", "source drift")),
                Some(outcome),
            )
            .unwrap_err();
            let retained = error
                .get_ref()
                .unwrap()
                .downcast_ref::<VNextSessionFailure>()
                .unwrap();
            assert_eq!(retained.diagnostics()[0].code, "SPX-G287");
            assert!(retained.diagnostics()[0].message.contains(text));
            assert!(retained
                .diagnostics()
                .iter()
                .any(|diagnostic| diagnostic.code == "SPX-G251"));
        }
        let ordinary = finish_stream(
            Err(io::Error::from(io::ErrorKind::BrokenPipe)),
            Ok(()),
            None,
        )
        .unwrap_err();
        assert_eq!(ordinary.kind(), io::ErrorKind::BrokenPipe);
    }
}

#[cfg(test)]
mod application_error_tests {
    use super::*;

    #[test]
    fn application_errors_preserve_message_and_closed_diagnostic_facts() {
        let errors = vec![
            Diagnostic::error(
                "SPX-G282",
                "stale \"subject\"",
                crate::ast::Span {
                    line: 3,
                    column: 5,
                    start: 8,
                    end: 13,
                },
            )
            .at_path("src/core.spx")
            .with_help("open a fresh session"),
            Diagnostic::io("SPX-G280", "authority unavailable"),
        ];
        let bytes = error_response(&RequestId::Text("application".into()), &errors);
        let value: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(value["jsonrpc"], "2.0");
        assert_eq!(value["id"], "application");
        assert_eq!(value["error"]["code"], -32000);
        assert_eq!(value["error"]["message"], diagnostics(&errors));
        let data = &value["error"]["data"];
        assert_eq!(data["schema"], VNEXT_APPLICATION_ERROR_DATA_SCHEMA);
        assert_eq!(data.as_object().unwrap().len(), 2);
        assert_eq!(data["diagnostics"].as_array().unwrap().len(), 2);
        assert_eq!(data["diagnostics"][0].as_object().unwrap().len(), 6);
        assert_eq!(data["diagnostics"][0]["code"], "SPX-G282");
        assert_eq!(data["diagnostics"][0]["severity"], "error");
        assert_eq!(data["diagnostics"][0]["message"], "stale \"subject\"");
        assert_eq!(data["diagnostics"][0]["path"], "src/core.spx");
        assert_eq!(data["diagnostics"][0]["location"]["line"], 3);
        assert_eq!(data["diagnostics"][0]["location"]["column"], 5);
        assert_eq!(data["diagnostics"][0]["location"]["start"], 8);
        assert_eq!(data["diagnostics"][0]["location"]["end"], 13);
        assert_eq!(
            data["diagnostics"][0]["location"]
                .as_object()
                .unwrap()
                .len(),
            4
        );
        assert_eq!(data["diagnostics"][0]["help"], "open a fresh session");
        assert!(data["diagnostics"][1]["path"].is_null());
        assert!(data["diagnostics"][1]["location"].is_null());
        assert!(data["diagnostics"][1]["help"].is_null());
    }

    #[test]
    fn oversized_application_data_keeps_the_existing_generic_overflow() {
        let errors = vec![Diagnostic::io("SPX-G289", "x".repeat(MAX_RESPONSE_BYTES))];
        let bytes = error_response(&RequestId::Number(7), &errors);
        assert!(codec::is_overflow_response(&bytes));
        let value: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(value["error"]["code"], -32001);
        assert!(value["error"].get("data").is_none());
    }

    #[test]
    fn empty_application_diagnostics_keep_the_legacy_dataless_error() {
        let bytes = error_response(&RequestId::Number(9), &[]);
        let value: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(value["id"], 9);
        assert_eq!(value["error"]["code"], -32000);
        assert_eq!(value["error"]["message"], "");
        assert!(value["error"].get("data").is_none());
    }
}
