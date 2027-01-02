//! Gate one host handler on a checked, pure policy over verified claims.
//!
//! The policy is an explicitly identified, effect-free function
//! `(issuer: string, subject: string, audience: string) -> bool`. It sees no
//! token bytes and gains no authority. Refusals are closed tags, so compiler
//! diagnostics, source text and claim values never reach the caller.

use std::fmt;

use super::{Claims, Refusal, Verifier};
use crate::hir::{self, OwnershipMode, ResolvedFunction, ResolvedProgram, ResolvedType};
use crate::interpreter::retained_call::{
    evaluate_retained_call, prepare_retained_call, PreparedRetainedCall, RetainedCallOutcome,
    RetainedValue,
};

const MAX_SOURCE_BYTES: usize = 64 * 1024;
const MAX_ENTRY_BYTES: usize = 256;
const MAX_STEPS: usize = 10_000;
/// Diagnostic label only; no file is opened.
const SOURCE_LABEL: &str = "identity-policy.spx";
/// Positional order. All three share one type, so the names are checked too:
/// a policy that declares them in another order would read the wrong claim.
const PARAMETERS: [&str; 3] = ["issuer", "subject", "audience"];

/// One validated policy, retained for any number of requests.
pub struct RequestPolicy {
    program: ResolvedProgram,
    prepared: PreparedRetainedCall,
}

impl fmt::Debug for RequestPolicy {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("RequestPolicy([redacted])")
    }
}

impl RequestPolicy {
    /// Check `source` once and retain its policy function `entry`, named by
    /// its explicit `@id`. Every failure is [`Refusal::Configuration`].
    pub fn compile(source: &str, entry: &str) -> Result<Self, Refusal> {
        if source.len() > MAX_SOURCE_BYTES || !entry_is_bounded(entry) {
            return Err(Refusal::Configuration);
        }
        let checked = crate::check(source, SOURCE_LABEL).map_err(|_| Refusal::Configuration)?;
        let program = hir::resolve(&checked).map_err(|_| Refusal::Configuration)?;
        let function = program
            .functions
            .iter()
            .find(|function| function.id.as_str() == entry)
            .ok_or(Refusal::Configuration)?;
        if !signature_is_exact(function) {
            return Err(Refusal::Configuration);
        }
        // Preparation validates the HIR, requires an explicit entry identity
        // and admits only effect-free functions throughout the call closure.
        let prepared =
            prepare_retained_call(&program, entry).map_err(|_| Refusal::Configuration)?;
        Ok(Self { program, prepared })
    }

    /// Verify `token`, evaluate the policy over its claims and call `handler`
    /// only when the policy returns `true`.
    ///
    /// Verifier refusals are returned unchanged, before the policy runs. A
    /// `false` result, contract failure or exhausted budget is
    /// [`Refusal::Denied`]. The caller supplies an independently trusted
    /// `current_generation` and `now` in Unix seconds.
    pub fn handle<T>(
        &self,
        verifier: &Verifier,
        token: &str,
        current_generation: u64,
        now: u64,
        handler: impl FnOnce(&Claims) -> T,
    ) -> Result<T, Refusal> {
        let claims = verifier.verify(token, current_generation, now)?;
        if !self.permits(&claims) {
            return Err(Refusal::Denied);
        }
        Ok(handler(&claims))
    }

    fn permits(&self, claims: &Claims) -> bool {
        // Same order as `PARAMETERS`.
        let arguments = [claims.issuer(), claims.subject(), claims.audience()]
            .map(|claim| RetainedValue::Bytes(claim.as_bytes().to_vec()));
        evaluate_retained_call(&self.program, &self.prepared, &arguments, MAX_STEPS).is_ok_and(
            |evaluation| {
                evaluation.outcome == RetainedCallOutcome::Returned(RetainedValue::Bool(true))
            },
        )
    }
}

fn entry_is_bounded(entry: &str) -> bool {
    !entry.is_empty() && entry.len() <= MAX_ENTRY_BYTES && !entry.chars().any(char::is_control)
}

fn signature_is_exact(function: &ResolvedFunction) -> bool {
    function.effects.is_empty()
        && function.yields.is_none()
        && function.return_type == ResolvedType::Bool
        && function.params.len() == PARAMETERS.len()
        // The resolver classifies a by-value `string` parameter as `Own`. The
        // declared type separates `string` from `Bytes`, which share a carrier.
        && function.params.iter().zip(PARAMETERS).all(|(param, name)| {
            param.name == name
                && param.ty == ResolvedType::String
                && param.ownership == OwnershipMode::Own
        })
}
