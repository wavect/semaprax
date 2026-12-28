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
            "{tried} are not enough either; if the program ends at all, run it with a larger \
             `--max-steps`, up to {MAX_STEPS_LIMIT}, or without a budget: {}",
            without_budget(subject)
        ),
        Some(Err(_)) => format!(
            "the largest `--max-steps`, {MAX_STEPS_LIMIT}, is not enough; {}",
            without_budget(subject)
        ),
        None if budget >= MAX_STEPS_LIMIT => format!(
            "that is the largest `--max-steps`; {}",
            without_budget(subject)
        ),
        None => format!("raise it with `--max-steps N`, at most {MAX_STEPS_LIMIT}"),
    };
    format!("{subject} execution exhausted its step budget of {budget}; {advice}")
}

/// What runs a program that no step budget is enough for.
fn without_budget(subject: &str) -> &'static str {
    if subject == "single-file" {
        "`semaprax run --native` runs a file as a native program, which has no step budget"
    } else {
        "a native build has no step budget"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_largest_budget_is_not_advised_again() {
        for needed in [None, Some(Err(MAX_STEPS_LIMIT))] {
            let file = refusal("single-file", MAX_STEPS_LIMIT, needed);
            assert!(file.contains("`semaprax run --native`"), "{file}");
            assert!(!file.contains("raise it"), "{file}");
            let project = refusal("project", MAX_STEPS_LIMIT, needed);
            assert!(project.ends_with("a native build has no step budget"));
        }
        assert!(refusal("single-file", 30_000_000, None).contains("raise it"));
    }

    #[test]
    fn a_measurement_that_ran_out_leaves_both_ways_open() {
        let text = refusal("single-file", 10_000_000, Some(Err(20_000_000)));
        assert!(text.contains("20000000 are not enough either"), "{text}");
        assert!(text.contains("up to 160000000"), "{text}");
        assert!(text.contains("`semaprax run --native`"), "{text}");
        let text = refusal("single-file", 10, Some(Ok(31)));
        assert!(text.ends_with("it needs 31, so run it with `--max-steps 31`"));
    }
}
