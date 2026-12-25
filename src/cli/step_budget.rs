//! Human text for a `run` that exhausted the interpreter's step budget.
//!
//! A run without effects, and one whose output waits for its end, can be run
//! once more with a larger budget: that measures what it needs. JSON output
//! keeps its pinned envelope.

use semaprax::interpreter::MAX_STEPS_LIMIT;

/// Steps one measurement may spend for a small budget; a few seconds of work.
const MEASURED_STEPS: usize = 20_000_000;

/// The larger budget worth trying after `budget` steps were not enough.
pub(crate) fn measurement(budget: usize) -> Option<usize> {
    let larger = if budget < MEASURED_STEPS {
        MEASURED_STEPS
    } else {
        budget.saturating_mul(4).min(MAX_STEPS_LIMIT)
    };
    (larger > budget).then_some(larger)
}

/// Steps that `run` spends when it is given `steps`, `None` when they are not
/// enough: what a program that publishes only at its end needs. A budget that
/// grew with its input is not measured, since that would take many seconds.
pub(crate) fn command_needs(
    budget: usize,
    run: impl FnOnce(usize) -> Option<Option<usize>>,
) -> Option<Result<usize, usize>> {
    let steps = measurement(budget).filter(|steps| *steps <= MEASURED_STEPS)?;
    let used = semaprax::interpreter::observation::unobserved(|| run(steps))?;
    Some(used.ok_or(steps))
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
