//! Durable-only model identity admission for the generic retry scheduler.

use crate::agent_deployment::DeploymentModelSelection;
use crate::agent_interaction_schema::CompiledInteractionSchema;
use crate::live_invocation::model_invoke::ModelInvocationRequest;
use crate::model_budget_policy::{ModelLimitGrant, ModelLimitRefusal};
use crate::provider_adapter_sdk::bridge::adapter_request_for;
use crate::provider_adapter_sdk::{negotiate, AdapterCapabilities, ProviderAdapter};

use super::{
    AdapterAttemptPlan, FailureClassifier, RetryAttemptJournal, RetryBackoff, RetryCursor,
    RetryFailoverRun, RetryFailoverScheduler, SchedulerRefusal, MAX_ADAPTER_REQUEST_BYTES,
};

impl<'a> RetryFailoverScheduler<'a> {
    /// Attaches granted metadata to the scheduler's ledger. Query it with
    /// `scheduler.ledger().request_limits(..)`.
    pub fn with_model_limits(mut self, grant: ModelLimitGrant) -> Result<Self, ModelLimitRefusal> {
        self.ledger = self.ledger.with_model_limits(grant)?;
        Ok(self)
    }

    /// Runs the durable profile with exact deployment model rows. A returned
    /// adapter must declare the matching host-selected row before `start`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn run_compiled_durable_from(
        &mut self,
        schema: &CompiledInteractionSchema,
        invocation_request: &ModelInvocationRequest,
        plan: &AdapterAttemptPlan,
        models: &[DeploymentModelSelection],
        classifier: &mut dyn FailureClassifier,
        backoff: &mut dyn RetryBackoff,
        cursor: RetryCursor,
        journal: Option<&mut dyn RetryAttemptJournal>,
    ) -> RetryFailoverRun {
        if models.len() != self.providers.len()
            || models.iter().enumerate().any(|(index, model)| {
                self.providers
                    .slot(index)
                    .is_none_or(|slot| slot.id != model.provider_id())
            })
        {
            return self.refused(
                Vec::new(),
                Vec::new(),
                None,
                SchedulerRefusal::ModelIdentityMismatch {
                    provider: "deployment".to_owned(),
                    model: "selection".to_owned(),
                },
            );
        }
        if invocation_request.proposal_grammar_digest != schema.schema().digest() {
            return self.refused(
                Vec::new(),
                Vec::new(),
                None,
                SchedulerRefusal::GrammarBindingMismatch,
            );
        }
        if invocation_request
            .task
            .len()
            .saturating_add(invocation_request.observation.len())
            > MAX_ADAPTER_REQUEST_BYTES
        {
            return self.refused(
                Vec::new(),
                Vec::new(),
                None,
                SchedulerRefusal::RequestBytesExceeded {
                    requested: invocation_request
                        .task
                        .len()
                        .saturating_add(invocation_request.observation.len()),
                    max: MAX_ADAPTER_REQUEST_BYTES,
                },
            );
        }
        let provider_schema = schema.provider_json_schema();
        if provider_schema.len() > 262_144 {
            return self.refused(
                Vec::new(),
                Vec::new(),
                None,
                SchedulerRefusal::SchemaBytesExceeded {
                    requested: provider_schema.len(),
                    max: 262_144,
                },
            );
        }
        let adapter_request = adapter_request_for(invocation_request, &provider_schema);
        self.run_projected(
            invocation_request,
            &adapter_request,
            plan,
            classifier,
            backoff,
            Some(schema),
            Some(models),
            cursor,
            journal,
        )
    }
}

/// Last check before `start`: capability negotiation, then the constructed
/// adapter's own token ceilings, which may be tighter than granted metadata.
pub(super) fn require_adapter_limits(
    capabilities: &AdapterCapabilities,
    plan: &AdapterAttemptPlan,
) -> Result<(), SchedulerRefusal> {
    negotiate(capabilities, &plan.required).map_err(SchedulerRefusal::Negotiation)?;
    for (dimension, requested, max) in [
        (
            "context_tokens",
            plan.context_tokens,
            capabilities.max_context_tokens,
        ),
        (
            "output_tokens",
            plan.requested_output_tokens,
            capabilities.max_output_tokens,
        ),
    ] {
        if requested > max {
            return Err(SchedulerRefusal::ProviderTokenCeiling {
                dimension,
                requested,
                max,
            });
        }
    }
    Ok(())
}

/// Requires the exact deployed model identity and keeps context plus output
/// inside its deployed window. Deployments do not say whether output has a
/// separate allowance, so the window is treated as shared.
pub(super) fn require_deployed_model(
    adapter: &dyn ProviderAdapter,
    provider_id: &str,
    expected: &DeploymentModelSelection,
    plan: &AdapterAttemptPlan,
) -> Result<(), SchedulerRefusal> {
    let Some(declared) = adapter.model_identity() else {
        return Err(SchedulerRefusal::ModelIdentityUnavailable {
            provider: provider_id.to_owned(),
        });
    };
    if declared.provider_id != expected.provider_id()
        || declared.model_id != expected.model_id()
        || declared.capabilities.as_slice() != expected.capabilities()
    {
        return Err(SchedulerRefusal::ModelIdentityMismatch {
            provider: provider_id.to_owned(),
            model: expected.model_id().to_owned(),
        });
    }
    let requested = plan
        .context_tokens
        .saturating_add(plan.requested_output_tokens);
    if requested > expected.max_context_tokens() {
        return Err(SchedulerRefusal::ProviderTokenCeiling {
            dimension: "context_window_tokens",
            requested,
            max: expected.max_context_tokens(),
        });
    }
    Ok(())
}
