//! Additive bounded iterative lifecycle, reusing checked retained stage calls.
use super::*;
use sha2::{Digest, Sha256};
pub mod driver;
#[allow(
    clippy::items_after_test_module,
    reason = "the effects module keeps its private test fixtures adjacent to the code they exercise"
)]
pub mod effects;
pub mod model;
pub mod model_wait;
mod owned_wait_metadata;
mod render;
pub mod source_live;
mod step;
#[cfg(test)]
mod tests;

fn bad(field: &str) -> Diagnostic {
    Diagnostic::io(
        "SPX-G582",
        format!("Agent iterative lifecycle invariant failed: {field}"),
    )
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct IterativeBudget {
    pub max_iterations: usize,
    pub max_stages: usize,
    pub max_steps_per_stage: usize,
}
impl Default for IterativeBudget {
    fn default() -> Self {
        Self {
            max_iterations: 32,
            max_stages: 97,
            max_steps_per_stage: DEFAULT_STAGE_STEPS,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum IterativeStatus {
    Complete,
    Suspend,
    Fail,
    Rejected,
    ModelFailed,
    EffectFailed,
    Cancelled,
    BudgetExhausted,
}

/// Immutable evidence and terminal carrier. A suspended carrier grants no resume authority.
pub struct IterativeRun {
    status: IterativeStatus,
    iterations: usize,
    stages: Vec<StageRecord>,
    effects: usize,
    value: Option<RetainedValue>,
    authorization_bindings: Vec<String>,
    invocation_digest: String,
    evidence: String,
    digest: String,
}
impl IterativeRun {
    pub fn invocation_digest(&self) -> &str {
        &self.invocation_digest
    }
    pub fn status(&self) -> IterativeStatus {
        self.status
    }
    pub fn iterations(&self) -> usize {
        self.iterations
    }
    pub fn stages(&self) -> &[StageRecord] {
        &self.stages
    }
    pub fn effects(&self) -> usize {
        self.effects
    }
    pub fn value(&self) -> Option<&RetainedValue> {
        self.value.as_ref()
    }
    pub fn authorization_bindings(&self) -> &[String] {
        &self.authorization_bindings
    }

    pub fn evidence(&self) -> &str {
        &self.evidence
    }
    pub fn evidence_digest(&self) -> &str {
        &self.digest
    }
    fn finish(
        mut self,
        status: IterativeStatus,
        value: Option<RetainedValue>,
        policy: &str,
    ) -> Self {
        self.status = status;
        self.value = value;
        let stage_rows: Vec<_> = self
            .stages
            .iter()
            .map(|s| {
                format!(
                    "[{}, {},{},{}]",
                    quote_json(s.role),
                    quote_json(&s.function_id),
                    quote_json(s.outcome),
                    s.steps_used
                )
            })
            .collect();
        let bindings: Vec<_> = self
            .authorization_bindings
            .iter()
            .map(|s| quote_json(s))
            .collect();
        let carrier = self.value.as_ref().map(|v| {
            digest(
                b"semaprax.agent-step.value.v2\0",
                encode_value(v).as_bytes(),
            )
        });
        self.evidence = format!("{{\"schema\":\"semaprax.agent-iterative-evidence.v2\",\"policy\":{},\"invocation_digest\":{},\"status\":{},\"iterations\":{},\"effects\":{},\"stages\":[{}],\"authorizations\":[{}],\"value_digest\":{}}}\n", quote_json(policy), quote_json(&self.invocation_digest), quote_json(&format!("{status:?}")), self.iterations, self.effects, stage_rows.join(","), bindings.join(","), carrier.as_ref().map(|s| quote_json(s)).unwrap_or_else(|| "null".into()));
        self.digest = digest(
            b"semaprax.agent-iterative-evidence.v2\0",
            self.evidence.as_bytes(),
        );
        self
    }
}

pub struct CompiledIterativeLifecycle {
    inner: CompiledAgentLifecycle,
    step: step::StepShape,
}
impl CompiledIterativeLifecycle {
    pub(crate) fn owned_wait_task_v8(&self) -> owned_wait_metadata::OwnedWaitTaskMetadataV8<'_> {
        owned_wait_metadata::task(&self.inner)
    }
    pub(crate) fn owned_wait_outcome_v8(
        &self,
    ) -> owned_wait_metadata::OwnedWaitOutcomeMetadataV8<'_> {
        owned_wait_metadata::outcome(&self.inner)
    }

    pub(crate) fn owned_wait_step_v8(&self) -> step::OwnedWaitStepMetadataV8<'_> {
        self.step.owned_wait_metadata()
    }

    pub fn digest(&self) -> &str {
        &self.inner.digest
    }
    pub fn canonical_json(&self) -> &str {
        &self.inner.source
    }
    pub fn proposal_schema(&self) -> &CompiledAgentProposalSchema {
        &self.inner.proposal
    }
    pub fn source_revision(&self) -> &str {
        &self.inner.source_revision
    }

    /// Initialize once, then observe/decode/authorize/execute/reduce in order.
    /// Every iteration mints a new opaque authorization with a turn-specific policy.
    pub fn run(
        &self,
        task: &LifecycleTask,
        proposals: &[String],
        read: &mut dyn AgentReadOperation,
        budget: IterativeBudget,
        cancellation: &AgentCancellation,
    ) -> Result<IterativeRun, Vec<Diagnostic>> {
        self.run_with_driver(
            task,
            proposals,
            &mut driver::ReadDriver { read },
            budget,
            cancellation,
        )
        .map_err(driver::DriverFailure::into_diagnostics)
    }

    /// The live route: shares the frozen route's initialize/observe/authorize/
    /// effect/reduce kernel, but asks `source` for each turn's proposal only
    /// after that turn's checked observation exists, instead of indexing a
    /// predeclared slice. See [`driver::ProposalSource`].
    pub fn run_live(
        &self,
        task: &LifecycleTask,
        source: &mut dyn driver::ProposalSource,
        read: &mut dyn AgentReadOperation,
        budget: IterativeBudget,
        cancellation: &AgentCancellation,
    ) -> Result<IterativeRun, Vec<Diagnostic>> {
        self.run_with_driver_live(
            task,
            source,
            &mut driver::ReadDriver { read },
            budget,
            cancellation,
        )
        .map_err(driver::DriverFailure::into_diagnostics)
    }
}

/// Compile the additive Step-returning reducer profile. Definition v1 bytes stay frozen.
pub fn compile_agent_lifecycle_v2(
    module_source: &str,
    module_path: impl AsRef<Path>,
    definition_source: &str,
    step_type_id: &str,
) -> Result<CompiledIterativeLifecycle, Vec<Diagnostic>> {
    let module_path = module_path.as_ref();
    let compiled = compile_agent_definition(definition_source)?;
    bind_iterative(
        Standalone::Text(module_source, module_path, definition_source),
        &compiled,
        step_type_id,
    )
}

fn bind_iterative(
    module: Standalone<'_>,
    compiled: &CompiledAgentDefinition,
    step_type_id: &str,
) -> Result<CompiledIterativeLifecycle, Vec<Diagnostic>> {
    let (program, source_revision) = module.resolve()?;
    compile_resolved_lifecycle(
        program,
        source_revision,
        compiled,
        |program, revision, definition| module.proposal(program, revision, definition),
        step_type_id,
        None,
    )
}

pub(crate) fn compile_linked_agent_lifecycle(
    linked: crate::project::agent_linked::LinkedAgentProgram,
    definition_source: &str,
    step_type_id: &str,
) -> Result<CompiledIterativeLifecycle, Vec<Diagnostic>> {
    let compiled = compile_agent_definition(definition_source)?;
    compile_resolved_lifecycle(
        linked.program,
        linked.revision,
        &compiled,
        |program, _, definition| {
            crate::agent_proposal::compile_resolved_agent_proposal_schema(
                program,
                linked.source_revision,
                definition,
            )
        },
        step_type_id,
        Some(&linked.association),
    )
}

/// Compiles one Agent's checked linked role closure from a retained Project.
/// This selects no ambient source path and grants no execution authority.
pub fn compile_project_agent_lifecycle_v2(
    project: &crate::project::ProjectRevision,
    source_path: &str,
    agent_id: &str,
    step_type_id: &str,
) -> Result<CompiledIterativeLifecycle, Vec<Diagnostic>> {
    let definition = project
        .agent_definitions()
        .iter()
        .find(|item| item.definition().agent_id() == agent_id)
        .ok_or_else(|| vec![bad("project_agent.definition")])?;
    let source = definition.definition().canonical_source();
    let linked = project.linked_agent_program(source_path, agent_id, source)?;
    compile_linked_agent_lifecycle(linked, source, step_type_id)
}

fn compile_resolved_lifecycle(
    program: hir::ResolvedProgram,
    source_revision: String,
    compiled: &crate::agent_definition::CompiledAgentDefinition,
    proposal: impl FnOnce(
        &hir::ResolvedProgram,
        &str,
        &crate::agent_definition::CompiledAgentDefinition,
    ) -> Result<CompiledAgentProposalSchema, Vec<Diagnostic>>,
    step_type_id: &str,
    linked_association: Option<&str>,
) -> Result<CompiledIterativeLifecycle, Vec<Diagnostic>> {
    hir::validate(&program).map_err(|error| vec![error])?;
    let definition = compiled.definition();
    let roles = stages::RoleIds::read(definition).map_err(|error| {
        use stages::RoleError::*;
        vec![bad(match error {
            MissingType(_) => "type.role",
            MissingOperation(_) => "operation.role",
            WrongKind(_) => "operation.kind",
        })]
    })?;
    let step = step::StepShape::bind(&program, step_type_id, roles.state(), roles.result())?;
    let binding = stages::bind_with_step_result(&program, &roles, Some(&step.id))?;
    let proposal = proposal(&program, &source_revision, compiled)?;
    let mut source = render::render(
        definition.agent_id(),
        definition.digest(),
        proposal.schema().digest(),
        &binding,
        &source_revision,
        &step,
    );
    if let Some(association) = linked_association {
        let mut document: serde_json::Value =
            serde_json::from_str(&source).map_err(|_| vec![bad("linked.document")])?;
        document["schema"] = "semaprax.agent-iterative-lifecycle.v3".into();
        document["linked_source"] =
            serde_json::from_str(association).map_err(|_| vec![bad("linked.association")])?;
        source = format!(
            "{}\n",
            serde_json::to_string(&document).map_err(|_| vec![bad("linked.document")])?
        );
    }
    if source.len() > MAX_LIFECYCLE_BYTES {
        return Err(vec![bad("lifecycle.bytes")]);
    }
    let inner = CompiledAgentLifecycle {
        agent_id: definition.agent_id().to_owned(),
        definition_digest: definition.digest().to_owned(),
        source_revision,
        program,
        proposal,
        binding,
        digest: digest(
            if linked_association.is_some() {
                b"semaprax.agent-iterative-lifecycle.v3\0"
            } else {
                b"semaprax.agent-iterative-lifecycle.v2\0"
            },
            source.as_bytes(),
        ),
        source,
    };
    Ok(CompiledIterativeLifecycle { inner, step })
}

/// Select and lower the exact checked source Agent before binding its iterative stages.
pub fn compile_source_agent_lifecycle_v2(
    module_source: &str,
    module_path: impl AsRef<Path>,
    agent_id: &str,
    step_type_id: &str,
) -> Result<CompiledIterativeLifecycle, Vec<Diagnostic>> {
    let module_path = module_path.as_ref();
    let checked = crate::check(module_source, module_path)?;
    let agent = crate::project::select_source_agent(&checked, agent_id).map_err(|error| {
        use crate::project::AgentSelectionError::*;
        vec![bad(match error {
            Missing => "source_agent.selection",
            Duplicate => "source_agent.duplicate",
        })]
    })?;
    let definition = crate::project::compile_source_agent_declaration(agent)?;
    let lifecycle = if crate::bounded_output::active_limit().is_some() {
        compile_agent_lifecycle_v2(
            module_source,
            module_path,
            definition.definition().canonical_source(),
            step_type_id,
        )?
    } else {
        bind_iterative(Standalone::Checked(&checked), &definition, step_type_id)?
    };
    if lifecycle.inner.agent_id != agent.stable_id
        || lifecycle.inner.definition_digest != definition.definition().digest()
    {
        return Err(vec![bad("source_agent.definition")]);
    }
    Ok(lifecycle)
}

/// The invocation identity of a live-route run. Live proposals are not known
/// at bind time, so this binds task, budget and the exact proposal grammar
/// the source will be asked to satisfy, rather than a predeclared sequence.
pub fn live_invocation_digest(
    task: &LifecycleTask,
    budget: IterativeBudget,
    proposal_schema_digest: &str,
) -> String {
    digest(
        b"semaprax.agent-iterative-live-invocation.v1\0",
        format!(
            "{}\0{}",
            invocation_digest(task, &[], budget),
            proposal_schema_digest
        )
        .as_bytes(),
    )
}

fn invocation_digest(
    task: &LifecycleTask,
    proposals: &[String],
    budget: IterativeBudget,
) -> String {
    let mut hash = Sha256::new();
    hash.update(b"semaprax.agent-iterative-invocation.v2\0");
    hash.update((task.objective.len() as u64).to_le_bytes());
    hash.update(&task.objective);
    hash.update(task.budget.to_le_bytes());
    for limit in [
        budget.max_iterations,
        budget.max_stages,
        budget.max_steps_per_stage,
    ] {
        hash.update((limit as u64).to_le_bytes());
    }
    hash.update((proposals.len() as u64).to_le_bytes());
    for proposal in proposals {
        hash.update((proposal.len() as u64).to_le_bytes());
        hash.update(proposal.as_bytes());
    }
    format!("sha256:{:x}", crate::digest_hex::LowerHex(hash.finalize()))
}
