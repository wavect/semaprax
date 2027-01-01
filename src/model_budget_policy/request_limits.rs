//! Read-only planning query for the next model request.
//!
//! A host grants limit metadata for exact models with [`ModelLimitGrant`] and
//! attaches it to a [`ModelPolicyLedger`]. [`ModelPolicyLedger::request_limits`]
//! then reports the provider ceilings, policy ceilings, remaining budget and
//! output reservation as separate facts. It reserves nothing, constructs no
//! adapter and contacts no provider. A report is a snapshot, not authority:
//! `reserve_attempt` runs the same admission check again at dispatch.

use crate::agent_runtime::AgentCancellation;

mod source;
pub use source::{answer_source_query, REQUEST_LIMITS_DECLARATIONS};

use super::{
    AttemptKind, AttemptOutcomeClass, AttemptRefusal, AttemptRequest, ModelPolicyLedger,
    ProviderPolicy,
};

pub const MAX_GRANTED_MODELS: usize = 256;
pub const MAX_MODEL_ALIASES: usize = 32;
const MAX_NAME_BYTES: usize = 256;

/// Host-declared metadata for one concrete model. `None` means the provider
/// ceiling is unknown; it never means unlimited.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ModelLimitMetadata {
    pub provider_id: String,
    pub model_id: String,
    pub aliases: Vec<String>,
    /// Maximum context tokens, or the whole window when output shares it.
    pub max_context_tokens: Option<u64>,
    /// Whether output tokens also count against `max_context_tokens`.
    pub output_shares_context: bool,
    pub max_output_tokens: Option<u64>,
}

impl ModelLimitMetadata {
    /// Refuses an attempt above a known ceiling. Unknown ceilings are left to
    /// the policy limits and the constructed adapter's own declaration.
    pub(super) fn check(&self, context: u64, output: u64) -> Result<(), AttemptRefusal> {
        let window = self
            .max_context_tokens
            .filter(|_| self.output_shares_context);
        for (dimension, requested, ceiling) in [
            ("context_tokens", context, self.max_context_tokens),
            ("output_tokens", output, self.max_output_tokens),
            (
                "context_window_tokens",
                context.saturating_add(output),
                window,
            ),
        ] {
            if let Some(max) = ceiling.filter(|max| requested > *max) {
                return Err(AttemptRefusal::ProviderTokensExceeded {
                    dimension,
                    requested,
                    max,
                });
            }
        }
        Ok(())
    }

    fn answers_to(&self, name: &str) -> bool {
        self.provider_id == name
            || self.model_id == name
            || self.aliases.iter().any(|alias| alias == name)
    }
}

/// Explicit permission to query exactly these models. It deliberately has no
/// listing operation.
#[derive(Clone, Eq, PartialEq)]
pub struct ModelLimitGrant {
    models: Vec<ModelLimitMetadata>,
}

impl std::fmt::Debug for ModelLimitGrant {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("ModelLimitGrant(..)")
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ModelLimitRefusal {
    /// The host supplied unbounded, empty or duplicate grant data.
    InvalidGrant,
    /// The name is absent or unauthorized. The two are not distinguished.
    NotGranted,
    /// The name matches more than one granted model; none is chosen.
    AmbiguousName,
    /// The model is granted but is not the provider this attempt kind would use.
    NotSelectable,
    /// The start instant plus the latency limit overflows.
    DeadlineOverflow,
    /// A source request has a name that is not UTF-8 or a negative reservation.
    InvalidRequest,
}

impl ModelLimitGrant {
    pub fn new(models: Vec<ModelLimitMetadata>) -> Result<Self, ModelLimitRefusal> {
        let bounded = |name: &String| !name.is_empty() && name.len() <= MAX_NAME_BYTES;
        let valid = !models.is_empty()
            && models.len() <= MAX_GRANTED_MODELS
            && models.iter().enumerate().all(|(index, model)| {
                bounded(&model.provider_id)
                    && bounded(&model.model_id)
                    && model.aliases.len() <= MAX_MODEL_ALIASES
                    && model.aliases.iter().all(bounded)
                    && models[..index]
                        .iter()
                        .all(|earlier| earlier.provider_id != model.provider_id)
            });
        if valid {
            Ok(Self { models })
        } else {
            Err(ModelLimitRefusal::InvalidGrant)
        }
    }

    /// Every granted provider must already be authorized by the policy, so
    /// metadata cannot widen provider authority.
    pub(super) fn check_policy(&self, policy: &ProviderPolicy) -> Result<(), ModelLimitRefusal> {
        let authorized = |id: &str| {
            (0..policy.len())
                .filter_map(|index| policy.slot(index))
                .any(|slot| slot.authorized && slot.id == id)
        };
        if self.models.iter().all(|m| authorized(&m.provider_id)) {
            Ok(())
        } else {
            Err(ModelLimitRefusal::NotGranted)
        }
    }

    pub(super) fn for_provider(&self, provider_id: &str) -> Option<&ModelLimitMetadata> {
        self.models.iter().find(|m| m.provider_id == provider_id)
    }

    fn resolve(&self, name: &str) -> Result<&ModelLimitMetadata, ModelLimitRefusal> {
        let mut matches = self.models.iter().filter(|model| model.answers_to(name));
        let model = matches.next().ok_or(ModelLimitRefusal::NotGranted)?;
        if matches.next().is_some() {
            return Err(ModelLimitRefusal::AmbiguousName);
        }
        Ok(model)
    }
}

/// One planned attempt. `name` is a granted provider id, model id or alias.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ModelLimitQuery<'q> {
    pub name: &'q str,
    pub kind: AttemptKind,
    pub prior_classification: Option<AttemptOutcomeClass>,
    /// Output tokens to keep available when sizing the context.
    pub output_reservation: u64,
}

impl<'q> ModelLimitQuery<'q> {
    #[must_use]
    pub fn fresh(name: &'q str, output_reservation: u64) -> Self {
        Self {
            name,
            kind: AttemptKind::Fresh,
            prior_classification: None,
            output_reservation,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProviderCeiling {
    Unknown,
    Known(u64),
}

impl From<Option<u64>> for ProviderCeiling {
    fn from(value: Option<u64>) -> Self {
        value.map_or(Self::Unknown, Self::Known)
    }
}

/// A snapshot for one planned attempt. A policy value at its integer maximum
/// means that policy declares no limit for the dimension.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ModelRequestLimits {
    pub provider_id: String,
    pub model_id: String,
    pub provider_context_tokens: ProviderCeiling,
    pub provider_output_tokens: ProviderCeiling,
    /// Whether output also counts against `provider_context_tokens`.
    pub output_shares_context: bool,
    pub policy_context_tokens: u64,
    pub policy_output_tokens: u64,
    pub remaining_calls: u32,
    pub remaining_aggregate_tokens: u64,
    pub remaining_cost_micros: i64,
    pub output_reservation: u64,
    /// Largest context that fits beside the reservation; zero when blocked.
    pub max_context_tokens: u64,
    /// Largest output with an empty context; zero when blocked.
    pub max_output_tokens: u64,
    /// The refusal dispatch would return even for an empty context.
    pub blocked: Option<AttemptRefusal>,
}

impl ModelPolicyLedger<'_> {
    /// Reports what the next attempt may use. Takes `&self`: no reservation,
    /// spending or provider access can result from a query.
    pub fn request_limits(
        &self,
        cancellation: &AgentCancellation,
        query: &ModelLimitQuery<'_>,
    ) -> Result<ModelRequestLimits, ModelLimitRefusal> {
        let model = self
            .model_limits()
            .ok_or(ModelLimitRefusal::NotGranted)?
            .resolve(query.name)?;
        let blocked = match self.check_attempt(
            cancellation,
            &AttemptRequest {
                kind: query.kind,
                provider_id: model.provider_id.clone(),
                context_tokens: 0,
                requested_output_tokens: query.output_reservation,
                estimated_cost_micros: 0,
                prior_classification: query.prior_classification,
            },
        ) {
            // The ledger's refusal names the expected provider. Do not
            // disclose an identifier the caller may not have been granted.
            Err(AttemptRefusal::ProviderRefused(_)) => {
                return Err(ModelLimitRefusal::NotSelectable)
            }
            Err(refusal) => Some(refusal),
            Ok(_) if self.remaining_aggregate_tokens() == 0 => {
                Some(AttemptRefusal::AggregateTokensExhausted {
                    requested: 0,
                    remaining: 0,
                })
            }
            Ok(_) => None,
        };
        let limits = self.limits();
        let remaining = self.remaining_aggregate_tokens();
        let provider_context = ProviderCeiling::from(model.max_context_tokens);
        let provider_output = ProviderCeiling::from(model.max_output_tokens);
        // A shared window bounds context plus output together, so the
        // reservation leaves less of it for context.
        let (context_room, output_room) = match model.max_context_tokens {
            Some(window) if model.output_shares_context => {
                (window.saturating_sub(query.output_reservation), window)
            }
            Some(max) => (max, u64::MAX),
            None => (u64::MAX, u64::MAX),
        };
        let (max_context_tokens, max_output_tokens) = if blocked.is_some() {
            (0, 0)
        } else {
            (
                context_room
                    .min(limits.max_context_tokens)
                    .min(remaining.saturating_sub(query.output_reservation)),
                output_room
                    .min(model.max_output_tokens.unwrap_or(u64::MAX))
                    .min(limits.max_output_tokens)
                    .min(remaining),
            )
        };
        Ok(ModelRequestLimits {
            provider_id: model.provider_id.clone(),
            model_id: model.model_id.clone(),
            provider_context_tokens: provider_context,
            provider_output_tokens: provider_output,
            output_shares_context: model.output_shares_context,
            policy_context_tokens: limits.max_context_tokens,
            policy_output_tokens: limits.max_output_tokens,
            remaining_calls: limits.max_calls.saturating_sub(self.calls_committed()),
            remaining_aggregate_tokens: remaining,
            remaining_cost_micros: self.remaining_cost_micros(),
            output_reservation: query.output_reservation,
            max_context_tokens,
            max_output_tokens,
            blocked,
        })
    }
}

#[cfg(test)]
mod tests;
