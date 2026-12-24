//! Human text for a `run` that exhausted the interpreter's step budget.
//!
//! An effect-free run is deterministic, so running it once more with a larger
//! budget measures what it needs. JSON output keeps its pinned envelope.

use semaprax::interpreter::MAX_STEPS_LIMIT;

/// Steps one measurement may spend for a small budget; a few seconds of work.
const MEASURED_STEPS: usize = 20_000_000;

/// The larger budget worth trying after `budget` steps were not enough.
pub(crate) fn measurement(budget: usize) -> Option<usize> {
    let larger = budget
        .saturating_mul(4)
        .clamp(MEASURED_STEPS, MAX_STEPS_LIMIT);
    (larger > budget).then_some(larger)
}

/// `needed` is the step count of a measurement that finished, or the budget
/// that a measurement exhausted as well.
pub(crate) fn refusal(
    subject: &str,
    budget: usize,
    needed: Option<Result<usize, usize>>,
) -> String {
    let advice = match needed {
        Some(Ok(steps)) => format!("it needs {steps}, so run it with `--max-steps {steps}`"),
        Some(Err(tried)) if tried < MAX_STEPS_LIMIT => format!(
            "{tried} are not enough either; `--max-steps` accepts at most {MAX_STEPS_LIMIT}"
        ),
        Some(Err(_)) => format!("the largest `--max-steps`, {MAX_STEPS_LIMIT}, is not enough"),
        None => format!("raise it with `--max-steps N`, at most {MAX_STEPS_LIMIT}"),
    };
    format!("{subject} execution exhausted its step budget of {budget}; {advice}")
}
