//! The operations of a body that can stop a run (#3071): a division, a
//! remainder, an index and an integer `+`, `-`, `*` or negation.
//!
//! Each is one of three things. It is **proved** when the intervals of
//! [`super::eval`] show that no value of its operands fails, for every call
//! that meets `requires`. It is **refuted** when a run of [`super::run`] on
//! arguments that meet `requires` stopped at it. Otherwise it is **guarded**:
//! the check at run time stands, and nothing more is known. An index is
//! always guarded, because lists are outside the class of this reading, and
//! so is every site of a function outside it, of a recursive one and of a
//! contract clause. A refutation of a function without parameters is
//! **certain**: every run of that function stops there.
//!
//! The rows travel with the decided clauses, by the place of the operation,
//! under a `reasoning` that starts with `site_`; `rests_on` holds the kind.

use super::{
    call_of, entry, eval, named, run, table, tuples, written, Callees, Machine, Place, Range, Stop,
    Summaries, B, CHECK_STEPS, E, S, STEPS,
};
use semaprax::ast::{Span, UnaryOp};
use semaprax::hir::{ResolvedExpr, ResolvedFunction, ResolvedHostCommandOperation as H, ValueId};
use semaprax::project::ProjectDecidedClause;
use std::collections::{BTreeMap, BTreeSet};

/// Whether each site that the intervals reached cannot fail, by its place in
/// the source of its function. A site that is read twice must be safe twice.
pub(super) type Facts = BTreeMap<(usize, usize), bool>;

/// The effects of a `main` that only prints, and the calls that write.
const PRINTS: [&str; 2] = ["process.stdout.write", "process.stderr.write"];
const WRITES: [&str; 2] = ["core.host.stdout-write", "core.host.stderr-write"];
const APPENDS: [H; 3] = [H::StderrWrite, H::StdoutAppend, H::StderrAppend];
const CONCAT: &str = "core.string.concat";

/// Whether `value` is a write to a stream, also at the end of a block.
fn writes(value: &ResolvedExpr) -> bool {
    match &value.kind {
        E::Call { callee, .. } => WRITES.contains(&callee.as_str()),
        E::HostCommandCall(call) => APPENDS.contains(&call.operation),
        E::Block { tail, .. } => writes(tail),
        _ => false,
    }
}

/// A statement that only prints: the numbers that it formats are evaluated,
/// in order, so a stop among them is found, and nothing is written. The count
/// that a write gives is bound to no name, so a run that reads it leaves the
/// class. Anything but a literal, a name, a format of numbers and a
/// concatenation of those leaves the class as well.
pub(super) fn printed(
    statement: &S,
    env: &mut BTreeMap<ValueId, i128>,
    machine: &mut Machine,
) -> Result<bool, Stop> {
    let (S::Let { value, .. } | S::CopyDiscard { value, .. }) = statement else {
        return Ok(false);
    };
    if !writes(value) {
        return Ok(false);
    }
    text(value, env, machine)?;
    Ok(true)
}

/// One operand of a text: a number is evaluated, a text is read for its own.
fn part(
    expr: &ResolvedExpr,
    env: &mut BTreeMap<ValueId, i128>,
    machine: &mut Machine,
) -> Result<(), Stop> {
    if Range::of(&expr.ty).is_some() && !writes(expr) {
        return run(expr, env, machine).map(|_| ());
    }
    text(expr, env, machine)
}

fn text(
    expr: &ResolvedExpr,
    env: &mut BTreeMap<ValueId, i128>,
    machine: &mut Machine,
) -> Result<(), Stop> {
    machine.steps = machine.steps.checked_sub(1).ok_or(Stop::Fails)?;
    match &expr.kind {
        E::String(_) | E::BorrowedUtf8Literal(_) | E::Place(_) | E::BorrowPlace { .. } => Ok(()),
        E::LiteralFormat { args, .. } => args.iter().try_for_each(|arg| part(arg, env, machine)),
        E::Call {
            callee,
            type_arguments,
            instance: None,
            args,
        } if type_arguments.is_empty()
            && (callee.as_str() == CONCAT || WRITES.contains(&callee.as_str())) =>
        {
            args.iter().try_for_each(|arg| part(arg, env, machine))
        }
        E::HostCommandCall(call) if APPENDS.contains(&call.operation) => {
            call.args.iter().try_for_each(|arg| part(arg, env, machine))
        }
        E::Block { statements, tail } => {
            for statement in statements {
                let S::Let { binding, value, .. } = statement else {
                    return Err(Stop::Fails);
                };
                if Range::of(&value.ty).is_some() && !writes(value) {
                    let value = run(value, env, machine)?;
                    env.insert(binding.id.clone(), value);
                } else {
                    text(value, env, machine)?;
                }
            }
            part(tail, env, machine)
        }
        _ => Err(Stop::Fails),
    }
}

/// The provided calls that read one element and stop outside the list.
/// A resolved call has the identity of the operation, not its name.
const INDEX: [&str; 11] = [
    "core.vec.get",
    "core.vec.set",
    "core.vec.str-at",
    "core.vec.str-at-bytes",
    "core.vec.clone-at",
    "core.vec.replace",
    "core.bytes.get",
    "core.bytes.set",
    "core.str.byte-at",
    "core.str.char-at",
    "core.string.byte_at",
];

/// Where a run stopped.
pub(super) struct Fault {
    span: Span,
    /// `10 / 0`.
    operation: String,
    why: &'static str,
    /// The function that holds the operation, unless it is the one that ran.
    owner: Option<String>,
    /// The call that the function that ran made on the way.
    call: Option<String>,
}

fn sign(op: B) -> Option<&'static str> {
    Some(match op {
        B::Add => "+",
        B::Sub => "-",
        B::Mul => "*",
        B::Div => "/",
        B::Rem => "%",
        _ => return None,
    })
}

/// Record that `left op right` at `expr` can or cannot fail.
pub(super) fn note(
    calls: &mut Summaries,
    expr: &ResolvedExpr,
    op: B,
    left: Range,
    right: Range,
    every: Range,
) {
    let Some(facts) = &mut calls.sites else {
        return;
    };
    let (a, b, c, d) = (left.low, left.high, right.low, right.high);
    let fits = |low: i128, high: i128| every.low <= low && high <= every.high;
    let safe = match op {
        B::Add => fits(a + c, b + d),
        B::Sub => fits(a - d, b - c),
        // A product past `i128` saturates to a value outside every type.
        B::Mul => [(a, c), (a, d), (b, c), (b, d)]
            .iter()
            .all(|(x, y)| every.has(x.saturating_mul(*y))),
        // Zero, and the one signed quotient that does not fit.
        B::Div | B::Rem => {
            !(right.has(0) || (every.low < 0 && left.has(every.low) && right.has(-1)))
        }
        _ => return,
    };
    *facts
        .entry((expr.span.start, expr.span.end))
        .or_insert(true) &= safe;
}

/// Record that `-value` at `expr` can or cannot fail.
pub(super) fn note_negation(
    calls: &mut Summaries,
    expr: &ResolvedExpr,
    value: Range,
    every: Range,
) {
    if let Some(facts) = &mut calls.sites {
        let safe = every.low <= -value.high && -value.low <= every.high;
        *facts
            .entry((expr.span.start, expr.span.end))
            .or_insert(true) &= safe;
    }
}

impl Machine<'_, '_> {
    /// Keep the operation that stopped the run. `stop` goes on to the caller.
    pub(super) fn failed(
        &mut self,
        expr: &ResolvedExpr,
        op: B,
        a: i128,
        b: i128,
        stop: Stop,
    ) -> Stop {
        if let (None, Some(sign)) = (&self.fault, sign(op)) {
            let zero = matches!(op, B::Div | B::Rem) && b == 0;
            self.fault = Some(Fault {
                span: expr.span,
                operation: format!("{} {sign} {}", written(&expr.ty, a), written(&expr.ty, b)),
                why: if zero {
                    "divides by zero"
                } else {
                    "does not fit its type"
                },
                owner: None,
                call: None,
            });
        }
        stop
    }

    /// A call of `callee` gave no value: say whose operation stopped the run
    /// and, back in the function that ran, which of its calls led there.
    pub(super) fn left(&mut self, callee: &str, args: &[i128]) {
        let callees = self.callees;
        let Some(function) = callees.get(callee).map(|callee| callee.function) else {
            return;
        };
        let depth = self.depth;
        let Some(fault) = &mut self.fault else {
            return;
        };
        if fault.owner.is_none() {
            fault.owner = Some(callee.to_owned());
        }
        if depth == 0 && function.params.len() == args.len() {
            let arguments: Vec<_> = function
                .params
                .iter()
                .zip(args)
                .map(|(param, value)| written(&param.ty, *value))
                .collect();
            fault.call = Some(format!("{}({})", function.name, arguments.join(", ")));
        }
    }
}

/// The operation at which a run of `function` on `env` stopped, when `env`
/// meets `requires` and the run stopped at one.
fn fault(
    function: &ResolvedFunction,
    env: &BTreeMap<ValueId, i128>,
    callees: &Callees,
    left: &mut usize,
    prints: bool,
) -> Option<Fault> {
    if *left == 0 {
        return None;
    }
    let mut machine = Machine {
        callees,
        steps: STEPS,
        depth: 0,
        fault: None,
        prints,
    };
    let admitted = function
        .requires
        .iter()
        .all(|clause| matches!(run(clause, &mut env.clone(), &mut machine), Ok(1)));
    // What stopped a `requires` clause is not a stop of the body.
    machine.fault = None;
    let result = admitted.then(|| run(&function.body, &mut env.clone(), &mut machine));
    *left = left.saturating_sub(STEPS - machine.steps);
    match result {
        Some(Err(Stop::Fails)) => machine.fault,
        _ => None,
    }
}

fn row(reasoning: &'static str, kind: &str, witness: Option<String>) -> ProjectDecidedClause {
    ProjectDecidedClause {
        reasoning,
        derivation: Vec::new(),
        witness,
        rests_on: vec![kind.to_owned()],
    }
}

/// The kind of the site that `expr` is, when it is one.
fn kind(expr: &ResolvedExpr) -> Option<&'static str> {
    let integer = Range::of(&expr.ty).is_some_and(|range| range.high > 1);
    match &expr.kind {
        E::Binary {
            op: B::Div | B::Rem,
            ..
        } if integer => Some("division"),
        E::Binary {
            op: B::Add | B::Sub | B::Mul,
            ..
        } if integer => Some("arithmetic"),
        E::Unary {
            op: UnaryOp::Neg, ..
        } if integer => Some("arithmetic"),
        E::Call { callee, .. } if INDEX.contains(&callee.as_str()) => Some("index"),
        E::VecFieldRead { .. } => Some("index"),
        _ => None,
    }
}

/// Every site of `function`, guarded.
pub(super) fn guarded(
    path: &str,
    function: &ResolvedFunction,
) -> Vec<(Place, ProjectDecidedClause)> {
    let mut found = Vec::new();
    semaprax::hir::function_value::walk(function, |expr| {
        if let Some(kind) = kind(expr) {
            let place = (path.to_owned(), expr.span.start, expr.span.end);
            found.push((place, row("site_guarded", kind, None)));
        }
    });
    found
}

/// The sites of a body, and of its `ensures` when those are shown too, that
/// the loop invariants show never to stop a run.
pub(super) fn shown(
    path: &str,
    function: &ResolvedFunction,
    ensures: bool,
    settled: &BTreeSet<Place>,
) -> Vec<(Place, ProjectDecidedClause)> {
    let mut left_out: Vec<Span> = function.requires.iter().map(|clause| clause.span).collect();
    if !ensures {
        left_out.extend(function.ensures.iter().map(|clause| clause.span));
    }
    let mut found = Vec::new();
    semaprax::hir::function_value::walk(function, |expr| {
        let (start, end) = (expr.span.start, expr.span.end);
        let inside = |span: &Span| span.start <= start && end <= span.end;
        let place = (path.to_owned(), start, end);
        if let Some(kind) = kind(expr) {
            if !left_out.iter().any(inside) && !settled.contains(&place) {
                found.push((place, row("site_proved", kind, None)));
            }
        }
    });
    found
}

/// The kind of the site at `span` in `function`.
fn kind_at(function: &ResolvedFunction, span: Span) -> Option<&'static str> {
    let mut found = None;
    semaprax::hir::function_value::walk(function, |expr| {
        if expr.span.start == span.start && expr.span.end == span.end {
            found = found.or(kind(expr));
        }
    });
    found
}

/// Where `fault` of a run of `function` lies, its kind and what to say of it.
fn located(
    path: &str,
    function: &ResolvedFunction,
    env: &BTreeMap<ValueId, i128>,
    fault: &Fault,
    callees: &Callees,
) -> Option<(Place, &'static str, String)> {
    let (owner_path, owner) = match &fault.owner {
        Some(id) => {
            let callee = callees.get(id.as_str())?;
            (callee.path, callee.function)
        }
        None => (path, function),
    };
    let kind = kind_at(owner, fault.span)?;
    let place = (owner_path.to_owned(), fault.span.start, fault.span.end);
    let via = match &fault.call {
        Some(call) => format!(" in the call `{call}`"),
        None => String::new(),
    };
    let Fault { operation, why, .. } = fault;
    let text = if function.params.is_empty() {
        format!(
            "every run of `{}` stops here{via}: `{operation}` {why}",
            function.name
        )
    } else {
        format!(
            "`{}` with {} stops here{via}: `{operation}` {why}{}",
            function.name,
            named(function, env),
            call_of(function, env)
        )
    };
    Some((place, kind, text))
}

/// What the body of `function` shows of its sites and of those it reaches:
/// the proved ones, then the refuted ones. `settled` holds the places that
/// are refuted already, so the first run that stops at a site names it.
pub(super) fn judge(
    path: &str,
    function: &ResolvedFunction,
    callees: &Callees,
    left: &mut usize,
    settled: &mut BTreeSet<Place>,
) -> Vec<(Place, ProjectDecidedClause)> {
    let mut found = Vec::new();
    let Some(entry) = entry(function) else {
        return found;
    };
    // Only what is proved of the callees narrows a value here.
    let mut summaries = Summaries {
        callees,
        assume: false,
        rests: BTreeSet::new(),
        sites: Some(Facts::new()),
    };
    // A body that leaves the class keeps what was read before it did.
    let _ = eval(&function.body, &mut entry.clone(), &mut summaries);
    let facts = summaries.sites.unwrap_or_default();
    for ((start, end), _) in facts.iter().filter(|(_, safe)| **safe) {
        let place = (path.to_owned(), *start, *end);
        if settled.contains(&place) {
            continue;
        }
        let span = Span {
            start: *start,
            end: *end,
            line: 0,
            column: 0,
        };
        if let Some(kind) = kind_at(function, span) {
            found.push((place, row("site_proved", kind, None)));
        }
    }
    let certain = function.params.is_empty();
    for (env, _) in tuples(function, &entry) {
        let Some(fault) = fault(function, &env, callees, left, false) else {
            continue;
        };
        let Some((place, kind, text)) = located(path, function, &env, &fault, callees) else {
            continue;
        };
        // A stop that is certain says more than the run that found the site.
        if settled.insert(place.clone()) || certain {
            let reasoning = if certain {
                "site_certain"
            } else {
                "site_refuted"
            };
            found.push((place, row(reasoning, kind, Some(text))));
        }
    }
    found
}

/// The stops that are certain when `main` runs, for plain `check` and `lint`:
/// the place of the operation in its source and what the run showed. One run
/// of each `main` without parameters, within [`CHECK_STEPS`] in all.
pub(in super::super) fn certain<'a>(
    functions: &[(&'a str, &'a ResolvedFunction)],
    listed: impl Fn(&str) -> bool,
) -> Vec<(String, Span, String)> {
    let callees = table(functions);
    let mut left = CHECK_STEPS;
    let mut found = Vec::new();
    for &(path, function) in functions {
        let entered = function.name == "main" && function.params.is_empty() && listed(path);
        // Printing changes no value and skips no stop, so a `main` whose only
        // effects are writes to the two streams is run with them stepped over.
        let prints = function.yields.is_none()
            && Range::of(&function.return_type).is_some()
            && !function.effects.is_empty()
            && function
                .effects
                .iter()
                .all(|effect| PRINTS.contains(&effect.as_str()));
        if !entered || !(prints || entry(function).is_some()) {
            continue;
        }
        let env = BTreeMap::new();
        let Some(fault) = fault(function, &env, &callees, &mut left, prints) else {
            continue;
        };
        if let Some((place, _, text)) = located(path, function, &env, &fault, &callees) {
            found.push((place.0, fault.span, text));
        }
    }
    found
}
