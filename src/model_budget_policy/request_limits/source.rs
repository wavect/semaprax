//! The planning query as a checked `yields` request and answer.
//!
//! Source asks by yielding a `ModelLimitRequest`; the function suspends and
//! gains no authority. The host answers from a grant it already holds through
//! [`answer_source_query`], then resumes with the typed `RequestLimits` value.

use crate::hir::{DeclarationId, DeclarationIndex};
use crate::interpreter::resumable::{ChannelField, ResumableChannelValue};
use crate::interpreter::ArgumentValue;

use super::{
    AttemptRefusal, ModelLimitQuery, ModelLimitRefusal, ModelRequestLimits, ProviderCeiling,
};

/// The declarations a checked program includes to ask for request limits.
/// Persistent identities select every value, so display names and field order
/// may change. Each case fits the eight-field `yields` aggregate bound, and an
/// unknown provider ceiling has no field to misread as a limit.
pub const REQUEST_LIMITS_DECLARATIONS: &str = r#"@id("model.limit-request")
record ModelLimitRequest {
    @id("model.limit-request.name") name: Bytes,
    @id("model.limit-request.output-reservation") output_reservation: i64,
}
@id("model.request-limits")
variant RequestLimits {
    @id("model.request-limits.known")
    Known {
        @id("model.request-limits.known.provider-context") provider_context: i64,
        @id("model.request-limits.known.provider-output") provider_output: i64,
        @id("model.request-limits.known.policy-context") policy_context: i64,
        @id("model.request-limits.known.policy-output") policy_output: i64,
        @id("model.request-limits.known.remaining-calls") remaining_calls: i64,
        @id("model.request-limits.known.remaining-tokens") remaining_tokens: i64,
        @id("model.request-limits.known.remaining-cost") remaining_cost: i64,
        @id("model.request-limits.known.max-context") max_context: i64,
    },
    @id("model.request-limits.output-unknown")
    OutputUnknown {
        @id("model.request-limits.output-unknown.provider-context") provider_context: i64,
        @id("model.request-limits.output-unknown.policy-context") policy_context: i64,
        @id("model.request-limits.output-unknown.policy-output") policy_output: i64,
        @id("model.request-limits.output-unknown.remaining-calls") remaining_calls: i64,
        @id("model.request-limits.output-unknown.remaining-tokens") remaining_tokens: i64,
        @id("model.request-limits.output-unknown.remaining-cost") remaining_cost: i64,
        @id("model.request-limits.output-unknown.max-context") max_context: i64,
    },
    @id("model.request-limits.context-unknown")
    ContextUnknown {
        @id("model.request-limits.context-unknown.provider-output") provider_output: i64,
        @id("model.request-limits.context-unknown.policy-context") policy_context: i64,
        @id("model.request-limits.context-unknown.policy-output") policy_output: i64,
        @id("model.request-limits.context-unknown.remaining-calls") remaining_calls: i64,
        @id("model.request-limits.context-unknown.remaining-tokens") remaining_tokens: i64,
        @id("model.request-limits.context-unknown.remaining-cost") remaining_cost: i64,
        @id("model.request-limits.context-unknown.max-context") max_context: i64,
    },
    @id("model.request-limits.provider-unknown")
    ProviderUnknown {
        @id("model.request-limits.provider-unknown.policy-context") policy_context: i64,
        @id("model.request-limits.provider-unknown.policy-output") policy_output: i64,
        @id("model.request-limits.provider-unknown.remaining-calls") remaining_calls: i64,
        @id("model.request-limits.provider-unknown.remaining-tokens") remaining_tokens: i64,
        @id("model.request-limits.provider-unknown.remaining-cost") remaining_cost: i64,
        @id("model.request-limits.provider-unknown.max-context") max_context: i64,
    },
    @id("model.request-limits.blocked")
    Blocked {
        @id("model.request-limits.blocked.reason") reason: i64,
        @id("model.request-limits.blocked.remaining-calls") remaining_calls: i64,
        @id("model.request-limits.blocked.remaining-tokens") remaining_tokens: i64,
        @id("model.request-limits.blocked.remaining-cost") remaining_cost: i64,
    },
    @id("model.request-limits.refused")
    Refused {
        @id("model.request-limits.refused.reason") reason: i64,
    },
}
"#;

const REQUEST: &str = "model.limit-request";
const ANSWER: &str = "model.request-limits";

/// Answers one yielded `ModelLimitRequest` with `query`, which the host binds
/// to its own ledger, live hook or approved profile. Returns `None`, without
/// calling `query`, when the request is some other type. It also returns
/// `None` when the program's declarations do not match
/// [`REQUEST_LIMITS_DECLARATIONS`]. A refused query is an answer, not `None`.
pub fn answer_source_query(
    declarations: &DeclarationIndex,
    request: &ResumableChannelValue,
    query: impl FnOnce(&ModelLimitQuery<'_>) -> Result<ModelRequestLimits, ModelLimitRefusal>,
) -> Option<ResumableChannelValue> {
    let (name, reservation) = decode(declarations, request)?;
    let result = match (std::str::from_utf8(name), u64::try_from(reservation)) {
        (Ok(name), Ok(reservation)) => query(&ModelLimitQuery::fresh(name, reservation)),
        _ => Err(ModelLimitRefusal::InvalidRequest),
    };
    encode(declarations, &result)
}

fn decode<'v>(
    declarations: &DeclarationIndex,
    request: &'v ResumableChannelValue,
) -> Option<(&'v [u8], i64)> {
    let ResumableChannelValue::RecordBytes {
        declaration,
        fields,
    } = request
    else {
        return None;
    };
    let declared = declarations.record_fields(declaration)?;
    if declaration.as_str() != REQUEST || declared.len() != 2 || fields.len() != 2 {
        return None;
    }
    let (mut name, mut reservation) = (None, None);
    for (field, value) in declared.iter().zip(fields) {
        match (field.id.as_str(), value) {
            ("model.limit-request.name", ChannelField::Bytes(bytes)) => {
                name = Some(bytes.as_slice());
            }
            (
                "model.limit-request.output-reservation",
                ChannelField::Scalar(ArgumentValue::Int(tokens)),
            ) => reservation = Some(*tokens),
            _ => return None,
        }
    }
    Some((name?, reservation?))
}

fn encode(
    declarations: &DeclarationIndex,
    result: &Result<ModelRequestLimits, ModelLimitRefusal>,
) -> Option<ResumableChannelValue> {
    let (case, values) = match result {
        Ok(limits) => report(limits),
        Err(refusal) => ("refused", vec![("reason", refusal_reason(*refusal))]),
    };
    let case = format!("{ANSWER}.{case}");
    let case_id = DeclarationId::new(case.clone());
    let declared = declarations.case_fields(&case_id)?;
    if declared.len() != values.len() {
        return None;
    }
    // Follow the program's declared order: every payload is an `i64`, so a
    // positional answer could silently swap two limits.
    let fields = declared
        .iter()
        .map(|field| {
            let name = field.id.as_str().strip_prefix(&case)?.strip_prefix('.')?;
            let (_, value) = values.iter().find(|(key, _)| *key == name)?;
            Some(ArgumentValue::Int(*value))
        })
        .collect::<Option<Vec<_>>>()?;
    Some(ResumableChannelValue::Variant {
        declaration: DeclarationId::new(ANSWER),
        case: case_id,
        fields,
    })
}

/// Values above `i64::MAX` saturate, which can only narrow a limit.
fn report(limits: &ModelRequestLimits) -> (&'static str, Vec<(&'static str, i64)>) {
    let tokens = |value: u64| i64::try_from(value).unwrap_or(i64::MAX);
    let mut values = vec![
        ("remaining-calls", i64::from(limits.remaining_calls)),
        (
            "remaining-tokens",
            tokens(limits.remaining_aggregate_tokens),
        ),
        ("remaining-cost", limits.remaining_cost_micros),
    ];
    if let Some(refusal) = &limits.blocked {
        values.push(("reason", blocked_reason(refusal)));
        return ("blocked", values);
    }
    values.extend([
        ("policy-context", tokens(limits.policy_context_tokens)),
        ("policy-output", tokens(limits.policy_output_tokens)),
        ("max-context", tokens(limits.max_context_tokens)),
    ]);
    if let ProviderCeiling::Known(max) = limits.provider_context_tokens {
        values.push(("provider-context", tokens(max)));
    }
    if let ProviderCeiling::Known(max) = limits.provider_output_tokens {
        values.push(("provider-output", tokens(max)));
    }
    let case = match (
        limits.provider_context_tokens,
        limits.provider_output_tokens,
    ) {
        (ProviderCeiling::Known(_), ProviderCeiling::Known(_)) => "known",
        (ProviderCeiling::Known(_), ProviderCeiling::Unknown) => "output-unknown",
        (ProviderCeiling::Unknown, ProviderCeiling::Known(_)) => "context-unknown",
        (ProviderCeiling::Unknown, ProviderCeiling::Unknown) => "provider-unknown",
    };
    (case, values)
}

fn blocked_reason(refusal: &AttemptRefusal) -> i64 {
    match refusal {
        AttemptRefusal::Cancelled => 1,
        AttemptRefusal::DeadlineExceeded => 2,
        AttemptRefusal::CallsExhausted { .. } => 3,
        AttemptRefusal::OutputTokensExceeded { .. } => 4,
        AttemptRefusal::ProviderTokensExceeded { .. } => 5,
        AttemptRefusal::AggregateTokensExhausted { .. } => 6,
        // Not reachable for a fresh attempt with no context and no cost.
        AttemptRefusal::RetriesExhausted { .. }
        | AttemptRefusal::ProvidersExhausted { .. }
        | AttemptRefusal::PriorOutcomeNotRetryable { .. }
        | AttemptRefusal::ProviderRefused(_)
        | AttemptRefusal::ContextTokensExceeded { .. }
        | AttemptRefusal::CostExhausted { .. } => 7,
    }
}

fn refusal_reason(refusal: ModelLimitRefusal) -> i64 {
    match refusal {
        ModelLimitRefusal::InvalidRequest => 1,
        ModelLimitRefusal::NotGranted => 2,
        ModelLimitRefusal::AmbiguousName => 3,
        ModelLimitRefusal::NotSelectable => 4,
        ModelLimitRefusal::InvalidGrant | ModelLimitRefusal::DeadlineOverflow => 5,
    }
}
