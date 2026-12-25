//! What the loop invariants of a function prove (#3073).
//!
//! The function is read for every input that meets its `requires`. A loop is
//! read once: its clauses are shown where it is entered, then assumed for any
//! state of the names that the loop assigns, and shown again after one pass,
//! also one that `continue` ended. The state in which the condition is false,
//! and each `break`, goes on behind the loop; a `return` goes to the `ensures`.
//! There every `ensures` is shown.
//!
//! On the way each operation is shown not to stop the run: no result leaves its
//! type, nothing divides by zero and no index is outside its list. A call is
//! read as the body of the callee, with its contract. What is not shown is
//! recorded, by step, and then nothing that needs it is proved. What this
//! reading does not follow leaves everything undecided.
//!
//! That a loop ends is a separate question. Only a `decreases` answers it that
//! is shown to be zero or more when a pass begins and smaller when it is over.
//!
//! For a loop, the bounds that the assigned numbers have on entry are tried as
//! further invariants, and those that a pass does not keep are dropped.
use super::{conversion, literal, Callees, Range, B, E, S, T};
use poly::Poly;
use semaprax::ast::loop_invariants::{self, Step};
use semaprax::ast::{LexicalExitKind, UnaryOp};
use semaprax::hir::{
    ControlTarget, DeclarationId, ExpressionId, LoopLatchKind, OwnershipMode, PlaceProjection,
    ResolvedExpr, ResolvedFunction, ValueId,
};
use std::collections::{BTreeMap, BTreeSet};

#[path = "invariants/poly.rs"]
mod poly;
#[path = "invariants/report.rs"]
mod report;
#[path = "invariants/solve.rs"]
mod solve;
pub(super) use report::decide;

/// States that are told apart at one place.
const STATES: usize = 48;
/// Expressions read for one function, over all states.
const READS: usize = 60_000;
/// Rows that the solver may combine for one function.
const WORK: u64 = 6_000_000;
/// Calls that are read inside each other.
const CALLS: usize = 4;
/// Attempts to find the names that a loop assigns and the bounds it keeps.
const ROUNDS: usize = 24;

const LENGTHS: [&str; 2] = ["core.vec.len", "core.bytes.len"];
const ELEMENTS: [&str; 2] = ["core.vec.get", "core.bytes.get"];

#[derive(Clone, Debug, Eq, PartialEq)]
enum Value {
    /// An integer, or a bool as 0 or 1.
    Number(Poly),
    /// Anything else, by its number: equal numbers are equal values.
    Thing(usize),
}

/// What an unknown stands for. The same operation on the same values gives the
/// same unknown.
#[derive(Eq, PartialEq)]
enum Term {
    Quotient(Poly, Poly),
    Length(usize),
    Element(usize, Poly),
    Field(usize, DeclarationId),
}

#[derive(Clone)]
struct State {
    names: BTreeMap<ValueId, Value>,
    /// Each is zero or more.
    facts: Vec<Poly>,
}

type States = Vec<(State, Value)>;

/// A step of the proof, for the clause that needs it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Shown {
    Operation,
    Entry,
    Pass,
    /// `ensures` by its position.
    Ensures(usize),
}

/// A step that was not shown.
struct Open {
    step: Shown,
    /// The invariant, by the first and last byte of its clause.
    clause: Option<(usize, usize)>,
    text: String,
}

struct Proof<'c, 'a> {
    callees: &'c Callees<'a>,
    /// The function that is read, then the callees being read inside it.
    calls: Vec<&'a str>,
    unknowns: u32,
    things: usize,
    terms: Vec<(Term, Value)>,
    /// The types of the names that were bound.
    types: BTreeMap<ValueId, T>,
    exits: Vec<(ExpressionId, LexicalExitKind, State)>,
    returns: States,
    open: Vec<Open>,
    /// The step that the operations belong to.
    step: Shown,
    clause: Option<(usize, usize)>,
    /// Above zero while nothing has to be shown: a clause that already held,
    /// or a loop that is read to find what it keeps.
    given: usize,
    /// Why a loop is not shown to end, for the first one that is not.
    endless: Option<String>,
    /// The line at which this reading stopped.
    outside: Option<usize>,
    reads: usize,
    work: u64,
}

/// A `while` with its checks taken out.
struct Loop<'e> {
    clauses: Vec<&'e ResolvedExpr>,
    condition: &'e ResolvedExpr,
    /// The condition as resolved, whose identity `break` and `continue` name.
    site: &'e ExpressionId,
    /// The hidden name of the `decreases` and what it holds.
    measure: Option<(&'e ValueId, &'e ResolvedExpr)>,
    body: &'e [S],
    tail: &'e ResolvedExpr,
    line: usize,
}

/// The step and the clause that a check takes, when `expr` calls one.
fn call_of_check(expr: &ResolvedExpr) -> Option<(Step, &ResolvedExpr)> {
    let E::Call { callee, args, .. } = &expr.kind else {
        return None;
    };
    let check = loop_invariants::check(callee.as_str())?;
    Some((check.step, args.first()?))
}

/// The clause that `statement` checks after a pass.
fn passed(statement: &S) -> Option<&ResolvedExpr> {
    match statement {
        S::Let { value, .. } => {
            call_of_check(value).and_then(|(step, clause)| (step == Step::Pass).then_some(clause))
        }
        _ => None,
    }
}

impl<'e> Loop<'e> {
    fn of(condition: &'e ResolvedExpr, body: &'e ResolvedExpr) -> Option<Self> {
        let E::Block { statements, tail } = &body.kind else {
            return None;
        };
        let mut found = Self {
            clauses: Vec::new(),
            condition,
            site: &condition.id,
            measure: None,
            body: statements,
            tail,
            line: condition.span.line,
        };
        // The clause stands in front of the `{` of the body.
        if let Some(S::Let { binding, value, .. }) = found.body.first() {
            let hidden = binding.name.starts_with("_if") && binding.ty == T::I64;
            let in_front = binding.span.start < body.span.start;
            if hidden && in_front && call_of_check(value).is_none() {
                found.measure = Some((&binding.id, value));
                found.body = &found.body[1..];
            }
        }
        if let E::Block { statements, tail } = &condition.kind {
            let clauses: Vec<_> = statements.iter().map_while(passed).collect();
            if !clauses.is_empty() {
                if clauses.len() != statements.len() {
                    return None;
                }
                found.clauses = clauses;
                found.condition = tail;
                return Some(found);
            }
        }
        found.clauses = found.body.iter().map_while(passed).collect();
        found.body = &found.body[found.clauses.len()..];
        Some(found)
    }
}

/// Whether a loop of `function` has an invariant.
fn states_one(function: &ResolvedFunction) -> bool {
    let mut found = false;
    semaprax::hir::function_value::walk(function, |expr| found |= call_of_check(expr).is_some());
    found
}

fn type_name(ty: &T) -> &'static str {
    match ty {
        T::I32 => "i32",
        T::U8 => "u8",
        T::Usize => "usize",
        _ => "i64",
    }
}

fn know(state: &mut State, fact: Option<Poly>) {
    if let Some(fact) = fact {
        if fact.value().map_or(true, |value| value < 0) && !state.facts.contains(&fact) {
            state.facts.push(fact);
        }
    }
}

/// `low <= value <= high`
fn within(state: &mut State, value: &Poly, range: Range) {
    know(state, value.add(&Poly::constant(-range.low)));
    know(
        state,
        value.scale(-1, 1).and_then(|less| less.plus(range.high)),
    );
}

impl<'a> Proof<'_, 'a> {
    /// The reading ends here: nothing is decided.
    fn stop<X>(&mut self, expr: &ResolvedExpr) -> Option<X> {
        self.outside.get_or_insert(expr.span.line);
        None
    }

    fn prove(&mut self, state: &State, goal: Option<Poly>) -> bool {
        match goal {
            Some(goal) => match goal.value() {
                Some(value) if value >= 0 => true,
                _ => solve::prove(&state.facts, &goal, &mut self.work),
            },
            None => false,
        }
    }

    /// Record that a step was not shown, once for each place.
    fn missing(&mut self, text: String) {
        let clause = self.clause;
        let step = self.step;
        let known = |open: &Open| open.step == step && open.clause == clause && open.text == text;
        if self.given == 0 && !self.open.iter().any(known) {
            self.open.push(Open { step, clause, text });
        }
    }

    /// Show that `value`, the result at `expr`, is one of its type.
    fn show_range(&mut self, state: &State, expr: &ResolvedExpr, value: &Poly, every: Range) {
        if self.given > 0 {
            return;
        }
        let low = value.add(&Poly::constant(-every.low));
        let high = value.scale(-1, 1).and_then(|less| less.plus(every.high));
        if !(self.prove(state, low) && self.prove(state, high)) {
            self.missing(format!(
                "the result in line {} is not shown to fit `{}`",
                expr.span.line,
                type_name(&expr.ty)
            ));
        }
    }

    /// Any value of the type `ty`.
    fn fresh(&mut self, state: &mut State, ty: &T) -> Value {
        match Range::of(ty) {
            Some(range) => {
                let value = Poly::unknown(self.unknowns);
                self.unknowns += 1;
                within(state, &value, range);
                Value::Number(value)
            }
            None => {
                self.things += 1;
                Value::Thing(self.things)
            }
        }
    }

    /// The value that `term` has, of the type `ty`.
    fn term(&mut self, state: &mut State, term: Term, ty: &T) -> Value {
        if let Some((_, value)) = self.terms.iter().find(|(known, _)| *known == term) {
            let value = value.clone();
            if let (Value::Number(number), Some(range)) = (&value, Range::of(ty)) {
                within(state, number, range);
            }
            return value;
        }
        let value = self.fresh(state, ty);
        self.terms.push((term, value.clone()));
        value
    }

    /// The states in which each of `cases` holds, when it can.
    fn split(&mut self, state: &State, cases: Vec<Vec<Option<Poly>>>) -> Vec<State> {
        let mut found = Vec::new();
        for case in cases {
            let mut next = state.clone();
            for fact in case {
                know(&mut next, fact);
            }
            if !solve::contradict(&next.facts, &mut self.work) {
                found.push(next);
            }
        }
        found
    }

    /// The states in which `left op right` is true, or false.
    fn compared(&mut self, state: &State, op: B, a: &Poly, b: &Poly, truth: bool) -> Vec<State> {
        let up = b.sub(a);
        let down = a.sub(b);
        let less = |poly: &Option<Poly>| poly.as_ref().and_then(|poly| poly.plus(-1));
        let cases = match (op, truth) {
            (B::Eq, true) | (B::Ne, false) => vec![vec![up, down]],
            (B::Eq, false) | (B::Ne, true) => vec![vec![less(&up)], vec![less(&down)]],
            (B::Lt, true) | (B::Ge, false) => vec![vec![less(&up)]],
            (B::Le, true) | (B::Gt, false) => vec![vec![up]],
            (B::Gt, true) | (B::Le, false) => vec![vec![less(&down)]],
            _ => vec![vec![down]],
        };
        self.split(state, cases)
    }

    /// Each state with the constant that a bool has in it.
    fn settled(&mut self, state: State, value: Value) -> States {
        let Value::Number(number) = &value else {
            return vec![(state, value)];
        };
        if number.value().is_some() {
            return vec![(state, value)];
        }
        let mut found = Vec::new();
        for truth in [0, 1] {
            let constant = Poly::constant(truth);
            for next in self.compared(&state, B::Eq, number, &constant, true) {
                found.push((next, Value::Number(constant.clone())));
            }
        }
        found
    }

    /// One checked operation of two integers.
    fn operate(
        &mut self,
        state: &mut State,
        expr: &ResolvedExpr,
        op: B,
        (a, b): (&Poly, &Poly),
    ) -> Option<Poly> {
        let every = Range::of(&expr.ty)?;
        let result = match op {
            B::Add => a.add(b),
            B::Sub => a.sub(b),
            B::Mul => a.mul(b),
            _ => return self.divide(state, expr, op, (a, b), every),
        };
        // Too large to write down: any value of the type.
        let Some(result) = result else {
            self.missing(format!("line {} is too large to follow", expr.span.line));
            let Value::Number(any) = self.fresh(state, &expr.ty) else {
                return None;
            };
            return Some(any);
        };
        self.show_range(state, expr, &result, every);
        Some(result)
    }

    fn divide(
        &mut self,
        state: &mut State,
        expr: &ResolvedExpr,
        op: B,
        (a, b): (&Poly, &Poly),
        every: Range,
    ) -> Option<Poly> {
        let above = self.prove(state, b.plus(-1));
        let below = !above && self.prove(state, b.scale(-1, 1).and_then(|b| b.plus(-1)));
        if !above && !below {
            self.missing(format!(
                "the divisor in line {} is not shown to be other than zero",
                expr.span.line
            ));
        }
        // The least value divided by -1 does not fit.
        if every.low < 0 && !above && !self.prove(state, a.plus(-every.low - 1)) {
            self.missing(format!(
                "the result in line {} is not shown to fit `{}`",
                expr.span.line,
                type_name(&expr.ty)
            ));
        }
        let quotient = match (a.value(), b.value()) {
            (_, Some(0)) => None,
            (Some(a), Some(b)) => a.checked_div(b).map(Poly::constant),
            (None, Some(number)) => match a.exactly_divided(number) {
                Some(exact) => Some(exact),
                None => {
                    // Division rounds toward zero, so the sign goes outside.
                    let size = Poly::constant(number.checked_abs()?);
                    let quotient = self.quotient(state, &expr.ty, a, &size)?;
                    quotient.scale(number.signum(), 1)
                }
            },
            (_, None) => self.quotient(state, &expr.ty, a, b),
        };
        let result = match (op, quotient) {
            (B::Div, Some(quotient)) => Some(quotient),
            (_, Some(quotient)) => quotient.mul(b).and_then(|product| a.sub(&product)),
            _ => None,
        };
        let result = match result {
            Some(result) => result,
            None => match self.fresh(state, &expr.ty) {
                Value::Number(any) => any,
                Value::Thing(_) => return None,
            },
        };
        within(state, &result, every);
        Some(result)
    }

    /// `a / b` as an unknown, with what is known of it.
    fn quotient(&mut self, state: &mut State, ty: &T, a: &Poly, b: &Poly) -> Option<Poly> {
        let positive = self.prove(state, b.plus(-1));
        let natural = self.prove(state, Some(a.clone()));
        let negative = !natural && self.prove(state, a.scale(-1, 1));
        let term = Term::Quotient(a.clone(), b.clone());
        let Value::Number(quotient) = self.term(state, term, ty) else {
            return None;
        };
        if !positive {
            return Some(quotient);
        }
        // `rest = a - quotient * b` has the sign of `a` and is smaller than `b`.
        let rest = quotient.mul(b).and_then(|product| a.sub(&product));
        let Some(rest) = rest else {
            return Some(quotient);
        };
        let below = b.sub(&rest).and_then(|left| left.plus(-1));
        let above = b.add(&rest).and_then(|left| left.plus(-1));
        if natural {
            know(state, Some(rest));
            know(state, below);
            know(state, a.sub(&quotient));
            know(state, Some(quotient.clone()));
        } else if negative {
            know(state, rest.scale(-1, 1));
            know(state, above);
            know(state, quotient.sub(a));
            know(state, quotient.scale(-1, 1));
        } else {
            know(state, below);
            know(state, above);
        }
        Some(quotient)
    }

    /// The states behind `clause` in which it is true. `text` says what is not
    /// shown where it can be false.
    fn demand(
        &mut self,
        state: State,
        clause: &ResolvedExpr,
        step: Shown,
        text: &str,
    ) -> Option<Vec<State>> {
        let outer = std::mem::replace(&mut self.step, step);
        let ends = self.read(clause, state);
        let mut found = Vec::new();
        for (state, truth) in ends.iter().flatten() {
            if *truth == Value::Number(Poly::constant(1)) {
                found.push(state.clone());
            } else {
                self.missing(format!("{text} (line {})", clause.span.line));
            }
        }
        self.step = outer;
        ends.map(|_| found)
    }

    /// The states behind each of `clauses`, the invariants of a loop.
    fn invariants(
        &mut self,
        clauses: &[&ResolvedExpr],
        state: State,
        step: Shown,
        text: &str,
    ) -> Option<Vec<State>> {
        let outer = self.clause;
        let mut open = vec![state];
        for clause in clauses {
            // A clause of a callee is not one of the function that is read.
            if self.calls.len() == 1 {
                self.clause = Some((clause.span.start, clause.span.end));
            }
            let mut next = Vec::new();
            for state in open {
                next.extend(self.demand(state, clause, step, text)?);
            }
            open = next;
        }
        self.clause = outer;
        Some(open)
    }

    /// The states behind `clause` when it held.
    fn hold(&mut self, state: State, clause: &ResolvedExpr) -> Option<Vec<State>> {
        self.given += 1;
        let found = self.demand(state, clause, Shown::Operation, "");
        self.given -= 1;
        found
    }

    /// The states that reach the end of `expr`, each with its value.
    fn read(&mut self, expr: &ResolvedExpr, mut state: State) -> Option<States> {
        self.reads = self.reads.saturating_sub(1);
        if self.reads == 0 || self.work == 0 {
            return self.stop(expr);
        }
        let number = |value: i128| Value::Number(Poly::constant(value));
        let found = match &expr.kind {
            E::Int(_) | E::Int32(_) | E::Uint8(_) | E::Usize(_) | E::Bool(_) => {
                vec![(state, number(literal(&expr.kind)?))]
            }
            E::Char(_) | E::Float32(_) | E::Float64(_) | E::String(_) => {
                let value = self.fresh(&mut state, &expr.ty);
                vec![(state, value)]
            }
            E::Place(place) | E::BorrowPlace { place, .. } => {
                let Some(mut value) = state.names.get(&place.root).cloned() else {
                    return self.stop(expr);
                };
                // The type of a record in between is that of no number.
                let between = T::String;
                for (at, projection) in place.projections.iter().enumerate() {
                    let (PlaceProjection::Field(field), Value::Thing(of)) = (projection, &value)
                    else {
                        return self.stop(expr);
                    };
                    let term = Term::Field(*of, field.clone());
                    let last = at + 1 == place.projections.len();
                    let ty = if last { &expr.ty } else { &between };
                    value = self.term(&mut state, term, ty);
                }
                vec![(state, value)]
            }
            E::Unary { op, value } => {
                let mut found = Vec::new();
                for (state, value) in self.read(value, state)? {
                    let Value::Number(value) = value else {
                        return self.stop(expr);
                    };
                    let result = match op {
                        UnaryOp::Not => value.scale(-1, 1)?.plus(1)?,
                        UnaryOp::Neg => {
                            let result = value.scale(-1, 1)?;
                            let Some(every) = Range::of(&expr.ty) else {
                                return self.stop(expr);
                            };
                            self.show_range(&state, expr, &result, every);
                            result
                        }
                    };
                    found.push((state, Value::Number(result)));
                }
                found
            }
            E::Binary { op, left, right } => {
                let mut found = Vec::new();
                for (state, a) in self.read(left, state)? {
                    if let B::And | B::Or = op {
                        if a == number(i128::from(*op == B::Or)) {
                            found.push((state, a));
                        } else {
                            found.extend(self.read(right, state)?);
                        }
                        continue;
                    }
                    for (mut state, b) in self.read(right, state)? {
                        let arithmetic = matches!(op, B::Add | B::Sub | B::Mul | B::Div | B::Rem);
                        match (&a, &b) {
                            (Value::Number(a), Value::Number(b)) if arithmetic => {
                                let Some(result) = self.operate(&mut state, expr, *op, (a, b))
                                else {
                                    return self.stop(expr);
                                };
                                found.push((state, Value::Number(result)));
                            }
                            (Value::Number(a), Value::Number(b)) => {
                                for truth in [true, false] {
                                    for next in self.compared(&state, *op, a, b, truth) {
                                        found.push((next, number(i128::from(truth))));
                                    }
                                }
                            }
                            // Floats never stop a run. Joining texts can.
                            _ if arithmetic => {
                                if !matches!(expr.ty, T::F32 | T::F64) {
                                    return self.stop(expr);
                                }
                                let value = self.fresh(&mut state, &expr.ty);
                                found.push((state, value));
                            }
                            // Two texts, floats or characters: either way.
                            _ => {
                                found.push((state.clone(), number(1)));
                                found.push((state, number(0)));
                            }
                        }
                    }
                }
                found
            }
            E::If {
                condition,
                then_branch,
                else_branch,
            } => {
                let mut found = Vec::new();
                for (state, test) in self.read(condition, state)? {
                    let branch = if test == number(1) {
                        then_branch
                    } else {
                        else_branch
                    };
                    found.extend(self.read(branch, state)?);
                }
                found
            }
            E::Block { statements, tail } => self.block(statements, tail, state)?,
            // The path does not go on; the loop takes it up.
            E::LexicalExit {
                kind: kind @ (LexicalExitKind::Break | LexicalExitKind::Continue),
                target: ControlTarget::Loop { site, .. },
                value: None,
            } => {
                self.exits.push((site.clone(), *kind, state));
                Vec::new()
            }
            E::LexicalExit {
                kind: LexicalExitKind::Return,
                value: Some(value),
                ..
            } => {
                let returned = self.read(value, state)?;
                self.returns.extend(returned);
                Vec::new()
            }
            E::Call { .. } => self.call(expr, state)?,
            _ => return self.stop(expr),
        };
        let found = if expr.ty == T::Bool {
            let mut settled = Vec::new();
            for (state, value) in found {
                settled.extend(self.settled(state, value));
            }
            settled
        } else {
            found
        };
        if found.len() > STATES || self.exits.len() > STATES || self.returns.len() > STATES {
            return self.stop(expr);
        }
        Some(found)
    }

    fn block(&mut self, statements: &[S], tail: &ResolvedExpr, state: State) -> Option<States> {
        let mut open = vec![state];
        for statement in statements {
            let mut next = Vec::new();
            for state in open {
                match statement {
                    S::Let { binding, value, .. }
                    | S::Assign {
                        binding,
                        field: None,
                        value,
                        ..
                    } => {
                        self.types.insert(binding.id.clone(), binding.ty.clone());
                        for (mut state, value) in self.read(value, state)? {
                            state.names.insert(binding.id.clone(), value);
                            next.push(state);
                        }
                    }
                    S::CopyDiscard { value, .. } => {
                        next.extend(self.read(value, state)?.into_iter().map(|(state, _)| state));
                    }
                    S::While {
                        condition, body, ..
                    }
                    | S::LexicalWhile {
                        condition,
                        body,
                        latch: LoopLatchKind::Condition,
                        ..
                    } => {
                        let Some(found) = Loop::of(condition, body) else {
                            return self.stop(condition);
                        };
                        next.extend(self.repeat(&found, state)?);
                    }
                    S::LexicalWhile { condition, .. } => return self.stop(condition),
                    S::Assign { value, .. } => return self.stop(value),
                    S::Unsafe { body, .. } => return self.stop(body),
                }
            }
            if next.len() > STATES {
                return self.stop(tail);
            }
            open = next;
        }
        let mut found = Vec::new();
        for state in open {
            found.extend(self.read(tail, state)?);
        }
        Some(found)
    }

    /// The states behind the loop.
    fn repeat(&mut self, at: &Loop, state: State) -> Option<Vec<State>> {
        let text = "the loop invariant is not shown to hold at entry";
        let entered = self.invariants(&at.clauses, state, Shown::Entry, text)?;
        if at.measure.is_none() && self.given == 0 {
            self.endless.get_or_insert(format!(
                "the loop in line {} has no `decreases`, so this does not say that it ends",
                at.line
            ));
        }
        let mut ends = Vec::new();
        for state in entered {
            ends.extend(self.passes(at, state)?);
        }
        Some(ends)
    }

    /// The states behind a loop that `entry` entered with its clauses true.
    fn passes(&mut self, at: &Loop, entry: State) -> Option<Vec<State>> {
        // First find the names that a pass assigns and the bounds it keeps.
        let mut assigned = BTreeSet::new();
        let mut bounds = Vec::new();
        let mut kept = false;
        self.given += 1;
        for _ in 0..ROUNDS {
            let (exits, returns) = (self.exits.len(), self.returns.len());
            let head = self.head(at, &entry, &assigned, &bounds)?;
            let (_, back) = self.pass(at, head)?;
            self.exits.truncate(exits);
            self.returns.truncate(returns);
            let changed = |state: &State| {
                let names = entry.names.iter();
                names
                    .filter(|(id, value)| state.names.get(*id) != Some(*value))
                    .map(|(id, _)| id.clone())
                    .collect::<Vec<_>>()
            };
            let more: BTreeSet<ValueId> =
                back.iter().flat_map(|(state, _)| changed(state)).collect();
            if !more.is_subset(&assigned) {
                assigned.extend(more);
                bounds.clear();
                for id in &assigned {
                    if let Some(Value::Number(first)) = entry.names.get(id) {
                        bounds.push((id.clone(), first.clone(), true));
                        bounds.push((id.clone(), first.clone(), false));
                    }
                }
                continue;
            }
            let before = bounds.len();
            let mut left = Vec::new();
            for bound in bounds {
                let mut holds = true;
                for (state, _) in &back {
                    holds = holds && self.prove(state, on_side(state, &bound));
                }
                if holds {
                    left.push(bound);
                }
            }
            bounds = left;
            if bounds.len() == before {
                kept = true;
                break;
            }
        }
        self.given -= 1;
        if !kept {
            return self.stop(at.condition);
        }
        // Then read one pass from any state in which all of that holds.
        let head = self.head(at, &entry, &assigned, &bounds)?;
        let (ends, back) = self.pass(at, head)?;
        for (state, before) in back {
            let text = "one pass is not shown to keep the loop invariant";
            let open = self.invariants(&at.clauses, state, Shown::Pass, text)?;
            if let (Some((_, measure)), Some(before)) = (at.measure, before) {
                for state in open {
                    self.given += 1;
                    let after = self.read(measure, state);
                    self.given -= 1;
                    for (state, after) in after? {
                        let Value::Number(after) = after else {
                            return self.stop(measure);
                        };
                        let less = before.sub(&after).and_then(|left| left.plus(-1));
                        if !self.prove(&state, less) {
                            self.unmeasured(measure, "get smaller in one pass");
                        }
                    }
                }
            }
        }
        Some(ends)
    }

    fn unmeasured(&mut self, measure: &ResolvedExpr, what: &str) {
        if self.given == 0 {
            let line = measure.span.line;
            self.endless.get_or_insert(format!(
                "the `decreases` in line {line} is not shown to {what}, \
                 so this does not say that the loop ends"
            ));
        }
    }

    /// Any state in which a pass begins: the names in `assigned` have any value
    /// within `bounds` for which the clauses are true.
    fn head(
        &mut self,
        at: &Loop,
        entry: &State,
        assigned: &BTreeSet<ValueId>,
        bounds: &[(ValueId, Poly, bool)],
    ) -> Option<Vec<State>> {
        let mut state = entry.clone();
        for id in assigned {
            let Some(ty) = self.types.get(id).cloned() else {
                return self.stop(at.condition);
            };
            let value = self.fresh(&mut state, &ty);
            state.names.insert(id.clone(), value);
        }
        for bound in bounds {
            let fact = on_side(&state, bound);
            know(&mut state, fact);
        }
        let mut open = vec![state];
        for clause in &at.clauses {
            let mut next = Vec::new();
            for state in open {
                next.extend(self.hold(state, clause)?);
            }
            open = next;
        }
        Some(open)
    }

    /// The states that leave the loop, and those that come back to its head
    /// with the measure that they began with.
    #[allow(clippy::type_complexity)]
    fn pass(
        &mut self,
        at: &Loop,
        head: Vec<State>,
    ) -> Option<(Vec<State>, Vec<(State, Option<Poly>)>)> {
        let (mut ends, mut back) = (Vec::new(), Vec::new());
        for state in head {
            let names = state.names.clone();
            for (state, test) in self.read(at.condition, state)? {
                if test == Value::Number(Poly::constant(0)) {
                    ends.push(state);
                    continue;
                }
                let begun = match at.measure {
                    None => vec![(state, None)],
                    Some((hidden, measure)) => {
                        // The measure is compared in front of the condition.
                        if names.iter().any(|(id, at)| state.names.get(id) != Some(at)) {
                            self.unmeasured(measure, "be the same behind the condition");
                        }
                        let mut begun = Vec::new();
                        for (mut state, value) in self.read(measure, state)? {
                            state.names.insert(hidden.clone(), value.clone());
                            let Value::Number(value) = value else {
                                return self.stop(measure);
                            };
                            if self.given == 0 && !self.prove(&state, Some(value.clone())) {
                                self.unmeasured(measure, "be zero or more");
                            }
                            begun.push((state, Some(value)));
                        }
                        begun
                    }
                };
                for (state, measure) in begun {
                    let mark = self.exits.len();
                    for (state, _) in self.block(at.body, at.tail, state)? {
                        back.push((state, measure.clone()));
                    }
                    for (site, kind, state) in self.exits.split_off(mark) {
                        if site != *at.site {
                            self.exits.push((site, kind, state));
                        } else if kind == LexicalExitKind::Continue {
                            back.push((state, measure.clone()));
                        } else {
                            ends.push(state);
                        }
                    }
                }
            }
        }
        if ends.len() > STATES || back.len() > STATES {
            return self.stop(at.condition);
        }
        Some((ends, back))
    }

    fn call(&mut self, expr: &ResolvedExpr, state: State) -> Option<States> {
        if let Some((step, clause)) = call_of_check(expr) {
            // The loop itself shows its clauses at entry and after a pass.
            return match step {
                Step::Entry => Some(vec![(state, Value::Number(Poly::constant(0)))]),
                Step::Pass => self.stop(clause),
            };
        }
        let E::Call {
            callee,
            type_arguments,
            instance,
            args,
        } = &expr.kind
        else {
            return self.stop(expr);
        };
        let mut open = vec![(state, Vec::new())];
        for arg in args {
            let mut next = Vec::new();
            for (state, values) in open {
                for (state, value) in self.read(arg, state)? {
                    let mut values: Vec<Value> = values.clone();
                    values.push(value);
                    next.push((state, values));
                }
            }
            if next.len() > STATES {
                return self.stop(expr);
            }
            open = next;
        }
        let name = callee.as_str();
        let mut found = Vec::new();
        for (mut state, values) in open {
            match &values[..] {
                [Value::Number(value)] if conversion(name) => {
                    let Some(every) = Range::of(&expr.ty) else {
                        return self.stop(expr);
                    };
                    self.show_range(&state, expr, value, every);
                    found.push((state, Value::Number(value.clone())));
                }
                [Value::Thing(of)] if LENGTHS.contains(&name) => {
                    let length = self.length(&mut state, *of);
                    found.push((state, length));
                }
                [Value::Thing(of), Value::Number(index)] if ELEMENTS.contains(&name) => {
                    let Value::Number(length) = self.length(&mut state, *of) else {
                        return self.stop(expr);
                    };
                    let inside = length.sub(index).and_then(|left| left.plus(-1));
                    if self.given == 0
                        && !(self.prove(&state, Some(index.clone())) && self.prove(&state, inside))
                    {
                        self.missing(format!(
                            "the index in line {} is not shown to be inside the list",
                            expr.span.line
                        ));
                    }
                    let term = Term::Element(*of, index.clone());
                    let value = self.term(&mut state, term, &expr.ty);
                    found.push((state, value));
                }
                _ if type_arguments.is_empty() && instance.is_none() => {
                    found.extend(self.enter(expr, name, values, state)?);
                }
                _ => return self.stop(expr),
            }
        }
        Some(found)
    }

    /// No list has more elements than an `i64` counts.
    fn length(&mut self, state: &mut State, of: usize) -> Value {
        let length = self.term(state, Term::Length(of), &T::Usize);
        if let Value::Number(length) = &length {
            let most = Range {
                low: 0,
                high: i64::MAX.into(),
            };
            within(state, length, most);
        }
        length
    }

    /// Read a callee in place of its call, with its contract.
    fn enter(
        &mut self,
        expr: &ResolvedExpr,
        name: &str,
        args: Vec<Value>,
        mut state: State,
    ) -> Option<States> {
        let callees = self.callees;
        let Some((id, callee)) = callees.get_key_value(name) else {
            return self.stop(expr);
        };
        let function = callee.function;
        if self.calls.contains(id)
            || self.calls.len() > CALLS
            || !admitted(function)
            || function.params.len() != args.len()
        {
            return self.stop(expr);
        }
        let caller = state.names.clone();
        for (param, value) in function.params.iter().zip(args) {
            self.types.insert(param.id.clone(), param.ty.clone());
            state.names.insert(param.id.clone(), value);
        }
        self.calls.push(*id);
        let returns = std::mem::take(&mut self.returns);
        let ended = self.enter_body(function, &callee.proved, state);
        self.returns = returns;
        self.calls.pop();
        let mut found = ended?;
        for (state, _) in &mut found {
            state.names = caller.clone();
        }
        Some(found)
    }

    fn enter_body(
        &mut self,
        function: &'a ResolvedFunction,
        proved: &BTreeSet<usize>,
        state: State,
    ) -> Option<States> {
        let mut open = vec![state];
        for clause in &function.requires {
            let mut next = Vec::new();
            for state in open {
                let text = format!("the `requires` of `{}` is not shown to hold", function.name);
                next.extend(self.demand(state, clause, self.step, &text)?);
            }
            open = next;
        }
        let mut ended = Vec::new();
        for state in open {
            let entry: Vec<_> = function
                .params
                .iter()
                .filter_map(|param| Some((param.id.clone(), state.names.get(&param.id)?.clone())))
                .collect();
            let mark = self.returns.len();
            let mut found = self.read(&function.body, state)?;
            found.extend(self.returns.split_off(mark));
            for (mut state, result) in found {
                state.names.extend(entry.iter().cloned());
                state
                    .names
                    .insert(function.result_id.clone(), result.clone());
                ended.push((state, result));
            }
        }
        for (index, clause) in function.ensures.iter().enumerate() {
            let known = proved.contains(&index);
            let mut next = Vec::new();
            for (state, result) in ended {
                let states = if known {
                    self.hold(state, clause)?
                } else {
                    let text = format!("the `ensures` of `{}` is not shown to hold", function.name);
                    self.demand(state, clause, self.step, &text)?
                };
                next.extend(states.into_iter().map(|state| (state, result.clone())));
            }
            ended = next;
        }
        Some(ended)
    }
}

/// `value of the name >= first`, or `<=`.
fn on_side(state: &State, (id, first, above): &(ValueId, Poly, bool)) -> Option<Poly> {
    let Some(Value::Number(now)) = state.names.get(id) else {
        return None;
    };
    if *above {
        now.sub(first)
    } else {
        first.sub(now)
    }
}

/// Whether a reading of the body says all that a call does.
fn admitted(function: &ResolvedFunction) -> bool {
    function.effects.is_empty()
        && function.yields.is_none()
        && function
            .params
            .iter()
            .all(|param| param.ownership != OwnershipMode::Shared)
}
