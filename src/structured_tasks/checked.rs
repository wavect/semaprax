//! Pure invocation and failure normalization shared by checked task adapters.
use super::pipeline::Failure;
use crate::diagnostic::Diagnostic;
use crate::hir::ResolvedProgram;
use crate::interpreter::retained_call::{
    evaluate_retained_call, PreparedRetainedCall, RetainedCallEvaluation, RetainedCallOutcome,
    RetainedValue,
};
use std::panic::{catch_unwind, AssertUnwindSafe};

pub(super) fn call(
    program: &ResolvedProgram,
    prepared: &PreparedRetainedCall,
    arguments: &[RetainedValue],
    max_steps: usize,
) -> Result<RetainedValue, Failure> {
    let evaluation = catch_unwind(AssertUnwindSafe(|| {
        evaluate_retained_call(program, prepared, arguments, max_steps)
    }))
    .map_err(|_| Failure::Panicked)?;
    normalize(evaluation)
}

pub(super) fn normalize(
    evaluation: Result<RetainedCallEvaluation, Vec<Diagnostic>>,
) -> Result<RetainedValue, Failure> {
    let evaluation = evaluation.map_err(|errors| refusal(&errors))?;
    match evaluation.outcome {
        RetainedCallOutcome::Returned(value) => Ok(value),
        RetainedCallOutcome::LanguageFailure(status) => Err(Failure::Language(status)),
        RetainedCallOutcome::FuelExhausted => Err(Failure::Steps),
        RetainedCallOutcome::CallDepthExceeded => Err(Failure::Depth),
        RetainedCallOutcome::GuardError(_) => Err(Failure::Rejected),
    }
}

/// An identity found in neither function inventory fails closed.
pub(super) fn closure_is_pure(program: &ResolvedProgram, prepared: &PreparedRetainedCall) -> bool {
    prepared.function_ids().all(|id| {
        program
            .functions
            .iter()
            .find(|f| f.id.as_str() == id)
            .or_else(|| {
                program
                    .function_instances
                    .iter()
                    .find(|instance| instance.id.as_str() == id)
                    .map(|instance| &instance.function)
            })
            .is_some_and(|f| f.effects.is_empty() && f.yields.is_none())
    })
}

/// The retained-call worker catches its own panic and reports it only as an
/// `SPX-F105` guard diagnostic, so that text is the one available distinction.
fn refusal(errors: &[Diagnostic]) -> Failure {
    let panicked = errors
        .iter()
        .any(|error| error.code == "SPX-F105" && error.message.contains("thread panicked"));
    if panicked {
        Failure::Panicked
    } else {
        Failure::Rejected
    }
}
