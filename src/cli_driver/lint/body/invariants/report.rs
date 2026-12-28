//! The decisions that the reading of a function with loop invariants gives.
use super::super::Callees;
use super::{admitted, call_of_check, states_one, Open, Proof, Shown, State, READS, WORK};
use semaprax::hir::ResolvedFunction;
use semaprax::project::ProjectDecidedClause;
use std::collections::{BTreeMap, BTreeSet};

/// By the first and last byte of a clause.
type Row = ((usize, usize), ProjectDecidedClause);

pub(in super::super) struct Reading {
    pub(in super::super) rows: Vec<Row>,
    /// No operation of the body stops a run.
    pub(in super::super) body: bool,
    /// Nor one of the `ensures`.
    pub(in super::super) ensures: bool,
}

fn row(reasoning: &'static str, open: Option<String>) -> ProjectDecidedClause {
    ProjectDecidedClause {
        reasoning,
        derivation: Vec::new(),
        witness: None,
        rests_on: open.into_iter().collect(),
    }
}

/// The places of the invariants of `function`.
fn clauses(function: &ResolvedFunction) -> BTreeSet<(usize, usize)> {
    let mut found = BTreeSet::new();
    semaprax::hir::function_value::walk(function, |expr| {
        if let Some((_, clause)) = call_of_check(expr) {
            found.insert((clause.span.start, clause.span.end));
        }
    });
    found
}

/// What the invariants of `function` prove, or the step that is not shown.
/// `None` for a function without an invariant.
pub(in super::super) fn decide(function: &ResolvedFunction, callees: &Callees) -> Option<Reading> {
    if !states_one(function) {
        return None;
    }
    let invariants = clauses(function);
    let undecided = |text: String| {
        let rows = invariants
            .iter()
            .copied()
            .chain(function.ensures.iter().map(|c| (c.span.start, c.span.end)));
        Reading {
            rows: rows
                .map(|at| (at, row("body_invariants_open", Some(text.clone()))))
                .collect(),
            body: false,
            ensures: false,
        }
    };
    if !admitted(function) {
        let text = "the proof does not follow a function with an effect or a `shared` parameter";
        return Some(undecided(text.to_owned()));
    }
    let mut proof = Proof {
        callees,
        calls: vec![function.id.as_str()],
        unknowns: 0,
        things: 0,
        terms: Vec::new(),
        types: BTreeMap::new(),
        exits: Vec::new(),
        returns: Vec::new(),
        open: Vec::new(),
        step: Shown::Operation,
        clause: None,
        given: 0,
        endless: None,
        outside: None,
        reads: READS,
        work: WORK,
    };
    let Some(returned) = proof.function(function) else {
        let line = proof.outside.unwrap_or(function.span.line);
        let text = if proof.reads == 0 || proof.work == 0 {
            format!("the proof has too many steps (line {line})")
        } else {
            format!("the proof does not follow line {line}")
        };
        return Some(undecided(text));
    };
    let first = |wanted: &dyn Fn(&Open) -> bool| {
        let found = proof.open.iter().find(|open| wanted(*open));
        found.map(|open| open.text.clone())
    };
    let ensures = |open: &Open| matches!(open.step, Shown::Ensures(_));
    let body = first(&|open| !ensures(open));
    let shown = if proof.endless.is_none() {
        "body_invariants_total"
    } else {
        "body_invariants"
    };
    let decided = |open: Option<String>| match open {
        None => row(shown, None),
        open => row("body_invariants_open", open),
    };
    let mut rows = Vec::new();
    for at in invariants {
        // The clause's own step says more than one of another clause.
        let own = body
            .is_some()
            .then(|| first(&|open| open.clause == Some(at) && !ensures(open)));
        rows.push((at, decided(own.flatten().or_else(|| body.clone()))));
    }
    for (index, clause) in function.ensures.iter().enumerate() {
        let open = body
            .clone()
            .or_else(|| first(&|open| open.step == Shown::Ensures(index)))
            .or_else(|| (!returned).then(|| "no call is shown to return".to_owned()));
        rows.push(((clause.span.start, clause.span.end), decided(open)));
    }
    Some(Reading {
        rows,
        ensures: body.is_none() && proof.open.is_empty(),
        body: body.is_none(),
    })
}

impl<'a> Proof<'_, 'a> {
    /// Read `function` for every call that meets its `requires`; whether one
    /// can return.
    fn function(&mut self, function: &'a ResolvedFunction) -> Option<bool> {
        let mut state = State {
            names: BTreeMap::new(),
            facts: Vec::new(),
        };
        for param in &function.params {
            let value = self.fresh(&mut state, &param.ty);
            self.types.insert(param.id.clone(), param.ty.clone());
            state.names.insert(param.id.clone(), value);
        }
        let params = state.names.clone();
        let mut open = vec![state];
        for clause in &function.requires {
            let mut next = Vec::new();
            for state in open {
                next.extend(self.hold(state, clause)?);
            }
            open = next;
        }
        let mut returned = Vec::new();
        for state in open {
            returned.extend(self.read(&function.body, state)?);
        }
        returned.append(&mut self.returns);
        for (index, clause) in function.ensures.iter().enumerate() {
            for (state, result) in &returned {
                // `ensures` reads the arguments as they were on entry.
                let mut state = state.clone();
                state.names.extend(params.clone());
                state
                    .names
                    .insert(function.result_id.clone(), result.clone());
                let text = "this is not shown where the function returns";
                self.demand(state, clause, Shown::Ensures(index), text)?;
            }
        }
        Some(!returned.is_empty())
    }
}
