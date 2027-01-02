//! #111 source-feedback bridge for explicit OpenCode transport.
//!
//! `CompiledIterativeLifecycle::run_live` remains the sole source proposal
//! decoder and retry owner. This bridge serializes its actual checked context
//! with the lifecycle's existing canonical retained-value encoding, then asks
//! the configured host transport for raw proposal text.

use semaprax::agent_lifecycle::canonical_retained_value_json;
use semaprax::agent_lifecycle::iterative::driver::{ProposalRequest, ProposalSource};
use semaprax::diagnostic::{quote_json, Diagnostic};
use semaprax::live_invocation::{
    ModelFailure, ModelInvocationOutcome, ModelInvocationRequest, ModelInvokeCapability,
};

use super::accounting::{
    OpenCodeAccountingRefusal, OpenCodeSourceAccounting, OpenCodeSourceAttemptReceipt,
};
use super::{OpenCodeGrammar, OpenCodeModelHandler, OpenCodeRunner};

const SOURCE_CONTEXT_SCHEMA: &str = "semaprax.opencode-source-proposal-context.v1";
const MAX_CONTEXT_BYTES: usize = 65_536;

#[path = "durable_source.rs"]
mod durable_source;
#[path = "source_checkpoint.rs"]
mod source_checkpoint;

pub use durable_source::OpenCodeDurableProposalSource;

/// One explicitly selected local model transport. The implementation owns
/// endpoint admission and wire decoding; this seam carries only the prepared
/// prompt, the journal-bound response limit, and the closed outcome.
pub(crate) trait LocalProposalHandler: Send + Sync {
    fn uncertain(&self) -> bool;
    fn invoke_local(&mut self, prompt: &str, max_response_bytes: usize) -> ModelInvocationOutcome;
}

/// The one transport behind a source bridge. A local transport has no OpenCode
/// receipt, provider category, or cancellation token, and never gains one here.
enum SourceHandler<'a, R> {
    OpenCode(&'a mut OpenCodeModelHandler<R>),
    Local(&'a mut dyn LocalProposalHandler),
}

impl<R> SourceHandler<'_, R> {
    fn reborrow(&mut self) -> SourceHandler<'_, R> {
        match self {
            Self::OpenCode(handler) => SourceHandler::OpenCode(&mut **handler),
            Self::Local(handler) => SourceHandler::Local(&mut **handler),
        }
    }

    /// Missing local usage stays unknown rather than becoming zero.
    fn reported_usage(&self) -> Option<super::OpenCodeUsage> {
        match self {
            Self::OpenCode(handler) => handler
                .last_receipt
                .as_ref()
                .and_then(|receipt| receipt.usage.clone()),
            Self::Local(_) => None,
        }
    }

    fn provider_failure(&self) -> Option<&super::provider_error::OpenCodeProviderFailure> {
        match self {
            Self::OpenCode(handler) => handler.last_provider_failure.as_ref(),
            Self::Local(_) => None,
        }
    }

    /// The shared bridge words its refusals for OpenCode. Name the local route
    /// instead when OpenCode was never involved; codes and reasons are kept.
    fn attribute(&self, mut diagnostic: Diagnostic) -> Diagnostic {
        if matches!(self, Self::Local(_)) {
            if let Some(rest) = diagnostic.message.strip_prefix("OpenCode ") {
                diagnostic.message = format!("Local model {rest}").into();
            }
        }
        diagnostic
    }
}

impl<R: OpenCodeRunner> SourceHandler<'_, R> {
    fn cancelled(&self) -> bool {
        match self {
            Self::OpenCode(handler) => handler.runner.cancelled(&handler.config),
            Self::Local(_) => false,
        }
    }

    fn invoke_prompt(&mut self, prompt: &str, max_response_bytes: usize) -> ModelInvocationOutcome {
        match self {
            Self::OpenCode(handler) => handler.invoke_prompt(prompt, max_response_bytes),
            Self::Local(handler) => {
                let outcome = handler.invoke_local(prompt, max_response_bytes);
                bounded_local_outcome(outcome, max_response_bytes)
            }
        }
    }
}

/// Holds a local transport to the same response bound as OpenCode: an
/// oversized answer is malformed, and measurements never exceed the limit.
fn bounded_local_outcome(
    outcome: ModelInvocationOutcome,
    max_response_bytes: usize,
) -> ModelInvocationOutcome {
    match outcome {
        ModelInvocationOutcome::Settled(bytes) if bytes.len() > max_response_bytes => {
            ModelInvocationOutcome::Failed {
                failure: ModelFailure::MalformedResponse,
                attempted_bytes: max_response_bytes,
            }
        }
        ModelInvocationOutcome::Failed {
            failure,
            attempted_bytes,
        } => ModelInvocationOutcome::Failed {
            failure,
            attempted_bytes: attempted_bytes.min(max_response_bytes),
        },
        settled => settled,
    }
}

/// Uses the actual #111 state, observation and feedback values as canonical,
/// read-only provider context. It holds the explicit model capability; source
/// text and a model response cannot create that authority.
pub struct OpenCodeProposalSource<'a, R> {
    handler: SourceHandler<'a, R>,
    capability: &'a ModelInvokeCapability,
    deployment_binding: String,
    grammar: OpenCodeGrammar,
    max_response_bytes: usize,
    accounting: OpenCodeSourceAccounting<'a>,
    last_checkpoint_dispatches: u32,
}

impl<'a, R> OpenCodeProposalSource<'a, R> {
    // Preserve the existing public constructor diagnostic type.
    #[allow(clippy::result_large_err)]
    pub fn new(
        handler: &'a mut OpenCodeModelHandler<R>,
        capability: &'a ModelInvokeCapability,
        deployment_binding: String,
        grammar: OpenCodeGrammar,
        max_response_bytes: usize,
        accounting: OpenCodeSourceAccounting<'a>,
    ) -> Result<Self, Diagnostic> {
        Self::from_handler(
            SourceHandler::OpenCode(handler),
            capability,
            deployment_binding,
            grammar,
            max_response_bytes,
            accounting,
        )
    }

    #[allow(clippy::result_large_err)]
    fn from_handler(
        handler: SourceHandler<'a, R>,
        capability: &'a ModelInvokeCapability,
        deployment_binding: String,
        grammar: OpenCodeGrammar,
        max_response_bytes: usize,
        accounting: OpenCodeSourceAccounting<'a>,
    ) -> Result<Self, Diagnostic> {
        if max_response_bytes == 0 {
            return Err(Diagnostic::io(
                "SPX-I239",
                "OpenCode source response limit must be positive",
            ));
        }
        Ok(Self {
            handler,
            capability,
            deployment_binding,
            grammar,
            max_response_bytes,
            accounting,
            last_checkpoint_dispatches: 0,
        })
    }

    /// Redacted host-only attempt observations. This in-memory slice is not
    /// a durable journal and cannot support recovery or migration.
    #[must_use]
    pub fn receipts(&self) -> &[OpenCodeSourceAttemptReceipt] {
        self.accounting.receipts()
    }

    fn checkpoint_dispatches(&self) -> u32 {
        self.last_checkpoint_dispatches
    }

    fn reported_usage(&self) -> Option<super::OpenCodeUsage> {
        self.handler.reported_usage()
    }

    fn prepare_request(
        &self,
        context: &ProposalRequest<'_>,
    ) -> Result<(String, ModelInvocationRequest), Box<Diagnostic>> {
        prepare_source_request(
            &self.deployment_binding,
            &self.grammar,
            self.max_response_bytes,
            self.accounting.reservation_units(),
            context,
        )
    }
}

fn prepare_source_request(
    deployment_binding: &str,
    grammar: &OpenCodeGrammar,
    max_response_bytes: usize,
    reservation_units: i64,
    context: &ProposalRequest<'_>,
) -> Result<(String, ModelInvocationRequest), Box<Diagnostic>> {
    if context.proposal_schema_digest != grammar.digest {
        return Err(Diagnostic::io(
            "SPX-I239",
            "OpenCode grammar does not bind the source proposal schema",
        )
        .into());
    }
    let encoded_context = context_bytes(context)?;
    let prompt = format!(
            "SEMAPRAX source proposal v1\nsource_context={}\ndeployment={}\nproposal_schema_digest={}\ncanonical_agent_proposal_schema={}\nReturn one canonical semaprax.agent-proposal.v1 document for the supplied proposal schema. End the document with exactly one literal LF (U+000A); a missing LF is rejected by the compiler.\n",
            String::from_utf8(encoded_context).expect("canonical source context is UTF-8"), deployment_binding,
            grammar.digest, grammar.canonical_schema,
        );
    if prompt.len() > super::MAX_PROMPT_BYTES {
        return Err(
            Diagnostic::io("SPX-I239", "OpenCode source prompt exceeds its byte limit").into(),
        );
    }
    let turn = u32::try_from(context.turn).map_err(|_| {
        Diagnostic::io(
            "SPX-I239",
            "OpenCode source turn exceeds the accounting bound",
        )
    })?;
    Ok((
        prompt.clone(),
        ModelInvocationRequest {
            turn,
            task: context.task.objective.clone(),
            observation: prompt.into_bytes(),
            proposal_grammar_digest: grammar.digest.clone(),
            deployment_binding: deployment_binding.to_owned(),
            max_response_bytes,
            effective_budget: reservation_units,
        },
    ))
}

fn context_bytes(request: &ProposalRequest<'_>) -> Result<Vec<u8>, Box<Diagnostic>> {
    let previous_effect = request
        .previous_effect
        .map(|bytes| quote_json(&hex(bytes)))
        .unwrap_or_else(|| "null".into());
    let previous_rejection = request
        .previous_rejection
        .map(quote_json)
        .unwrap_or_else(|| "null".into());
    let body = format!(
        "{{\"schema\":{},\"turn\":{},\"attempt\":{},\"source_revision\":{},\"proposal_schema_digest\":{},\"task_objective\":{},\"task_budget\":{},\"state\":{},\"observation\":{},\"previous_effect\":{},\"previous_rejection\":{},\"remaining_iterations\":{}}}",
        quote_json(SOURCE_CONTEXT_SCHEMA), request.turn, request.attempt,
        quote_json(request.source_revision), quote_json(request.proposal_schema_digest),
        quote_json(&hex(&request.task.objective)), request.task.budget,
        canonical_retained_value_json(request.state), canonical_retained_value_json(request.observation),
        previous_effect, previous_rejection, request.remaining_iterations,
    );
    if body.len() > MAX_CONTEXT_BYTES {
        return Err(
            Diagnostic::io("SPX-I239", "OpenCode source context exceeds its byte limit").into(),
        );
    }
    Ok(body.into_bytes())
}

use crate::hex::hex;

impl<R: OpenCodeRunner> ProposalSource for OpenCodeProposalSource<'_, R> {
    fn check_deadline(&self) -> Result<(), Vec<Diagnostic>> {
        self.accounting
            .check_deadline()
            .map_err(|refusal| vec![accounting_diagnostic(refusal)])
    }

    fn propose(&mut self, context: ProposalRequest<'_>) -> Result<String, Vec<Diagnostic>> {
        let (prompt, request) = self
            .prepare_request(&context)
            .map_err(|error| vec![*error])?;
        if self.handler.cancelled() {
            return Err(vec![Diagnostic::io(
                "SPX-I239",
                "OpenCode source invocation was cancelled before dispatch",
            )]);
        }
        self.accounting
            .reserve(request, context.attempt, prompt.len())
            .map_err(|refusal| vec![accounting_diagnostic(refusal)])?;
        let _capability_reason = self.capability.reason();
        let outcome = self.handler.invoke_prompt(&prompt, self.max_response_bytes);
        let reported_usage = self.reported_usage();
        self.accounting
            .finish(&outcome, reported_usage)
            .map_err(|refusal| vec![accounting_diagnostic(refusal)])?;
        match outcome {
            ModelInvocationOutcome::Settled(bytes) => String::from_utf8(bytes).map_err(|_| {
                vec![Diagnostic::io(
                    "SPX-I239",
                    "OpenCode settled non-UTF-8 proposal bytes",
                )]
            }),
            ModelInvocationOutcome::Failed {
                failure,
                attempted_bytes,
            } => Err(vec![Diagnostic::io("SPX-I239", format!("OpenCode source transport failed: {}; provider category: {:?}; attempted response bytes: {attempted_bytes}", failure.as_str(), self.handler.provider_failure()))]),
        }
    }
}

fn accounting_diagnostic(refusal: OpenCodeAccountingRefusal) -> Diagnostic {
    let reason = match refusal {
        OpenCodeAccountingRefusal::BudgetExhausted => "budget_exhausted",
        OpenCodeAccountingRefusal::DeadlineExceeded => "deadline_exceeded",
        OpenCodeAccountingRefusal::InvalidBudget => "invalid_budget",
        OpenCodeAccountingRefusal::PolicyRefused => "budget_policy_refused",
        OpenCodeAccountingRefusal::AttemptCapacity => "attempt_capacity",
        OpenCodeAccountingRefusal::PendingAttempt
        | OpenCodeAccountingRefusal::UnreservedAttempt => "accounting_state",
    };
    Diagnostic::io(
        "SPX-I239",
        format!("OpenCode source accounting refused: {reason}"),
    )
}

impl super::OpenCodeGrammar {
    /// Carries the canonical Agent Proposal Schema v1 guidance for #111; it
    /// intentionally does not label it an InteractionValue envelope.
    pub fn from_proposal(
        schema: &semaprax::agent_proposal::CompiledAgentProposalSchema,
    ) -> Result<Self, String> {
        let canonical_schema = schema.schema().canonical_json().to_owned();
        if canonical_schema.len() > MAX_CONTEXT_BYTES {
            return Err("OpenCode proposal grammar exceeds its host byte budget".into());
        }
        Ok(Self {
            digest: schema.schema().digest().to_owned(),
            canonical_schema,
            provider_schema: String::new(),
        })
    }
}
