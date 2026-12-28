//! The loop invariants of a verdict (#3073).
//!
//! An invariant is a clause of the function that has the loop. The checks that
//! the parser adds for it are not listed; a check that failed says at which
//! step its clause was false. The caller that decides clauses reads the loop
//! once at entry, over one pass and behind it, under a `reasoning` that starts
//! with `body_invariants`; for the step that is not shown, `rests_on` holds the
//! reason.

use super::Clause;
use crate::ast::loop_invariants::{check, clauses, Step};
use crate::ast::{Expr, Program};
use serde_json::Value;

pub(super) const PHASE: &str = "loop_invariant";
/// Every step is shown and each loop ends, by its `decreases`.
const TOTAL: &str = "body_invariants_total";
/// Every step is shown; whether the loops end is open.
const PARTIAL: &str = "body_invariants";
/// A step is not shown.
const OPEN: &str = "body_invariants_open";

/// The invariants of `program`, each with the function that has its loop.
pub(super) fn of(program: &Program) -> Vec<(String, Expr)> {
    let found = clauses(program)
        .into_iter()
        .filter_map(|(function, clause)| {
            let check = check(&function.stable_id)?;
            (check.step == Step::Entry).then(|| (check.function.to_owned(), clause.clone()))
        });
    found.collect()
}

/// What a decision of the loop proof says of a clause of `phase`, when the runs
/// say `ran`. `None` for any other decision.
pub(super) fn evidence(
    reasoning: &str,
    phase: &str,
    reasons: &[String],
    ran: &str,
) -> Option<String> {
    let holds = if phase == PHASE {
        "holds at entry and after every pass"
    } else {
        "holds whenever the function returns"
    };
    Some(match reasoning {
        TOTAL => format!(
            "{holds} ({reasoning}), by the loop invariants; no operation stops the run and every \
             loop ends, by its `decreases`"
        ),
        PARTIAL => format!(
            "{holds} ({reasoning}), by the loop invariants; no operation stops the run; it is not \
             shown that every loop ends"
        ),
        OPEN => format!("{ran}; no proof: {}", reasons.join(", ")),
        _ => return None,
    })
}

/// Record the failure of the check `function` on the clause it takes. `false`
/// when `function` is no check.
pub(super) fn violated(
    clauses: &mut [Clause],
    function: &str,
    when: &str,
    is_clause: impl Fn(&Clause) -> bool,
) -> bool {
    let Some(check) = check(function) else {
        return false;
    };
    for clause in clauses {
        if clause.phase == PHASE && clause.owner == check.function && is_clause(clause) {
            clause.violated = Some(format!("false {} {when}", check.step.text()));
        }
    }
    true
}

/// What the property report `row` of the function says of its invariant.
pub(super) fn sampled(clause: &mut Clause, row: &Value, held: Option<String>) {
    let reasons = row["runtime_reasons"].as_array().into_iter().flatten();
    if reasons
        .into_iter()
        .any(|reason| reason == "loop_invariant_violated")
    {
        clause.evaluated.clear();
        clause.unran = Some("a sampled input makes an invariant of this function false".to_owned());
    } else if row["counterexample"].is_null() {
        clause.evaluated.extend(held);
    }
}
