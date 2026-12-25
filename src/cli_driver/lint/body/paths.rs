//! Path by path: decide an `ensures` clause that the intervals leave open,
//! such as `result == left + right` or the bounds of a `clamp`.
//!
//! Each path through the body carries what its conditions say as differences,
//! `a - b <= c`, between the values it names. A value is a name of the path
//! plus a written offset. A clause is proved when no path that meets `requires`
//! and returns can make it false or fail while evaluating it. Facts enter a
//! path only from its own conditions, from operations that it completed, from
//! the types, and from `ensures` clauses of callees that are proved. A record
//! is a value whose fields are values; nothing here assigns a field, and no
//! callee may take a shared argument. A variant value is its case and its
//! fields; `match` follows the arms. `ops` follows vector and byte lengths,
//! and `loops` finds what holds at the head of a `while` or a range `for`, with
//! `break`, `continue` and `return`.
//! More than
//! `PATHS` paths, or anything outside the class, decides nothing. A function
//! that this leaves open is walked once more: the paths that bind the same
//! values are taken together after each statement, keeping only what all of
//! them say, and a callee that states no `ensures`, such as a predicate or a
//! named constant, or that is a leaf, is walked in place of its call.
use super::{apply, conversion, literal, Callees, Range};
use semaprax::ast::{BinaryOp as B, LexicalExitKind, UnaryOp};
use semaprax::hir::{
    ControlTarget, DeclarationId, ExpressionId, LoopLatchKind, OwnershipMode, PlaceProjection,
    ResolvedExpr, ResolvedExprKind as E, ResolvedFieldInitializer, ResolvedFunction, ResolvedParam,
    ResolvedStatement as S, ResolvedType, ValueId,
};
use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};

#[path = "paths/loops.rs"]
mod loops;
#[path = "paths/matching.rs"]
mod matching;
#[path = "paths/ops.rs"]
mod ops;

const PATHS: usize = 64;
/// Expressions walked for one function, over all paths.
const STEPS: usize = 40_000;
/// Terms compared, facts scanned and path entries carried for one function,
/// and for all functions of one file. Past either, nothing more is decided.
const FUNCTION_WORK: u64 = 40_000_000;
pub(super) const FILE_WORK: u64 = 200_000_000;
/// Wider than every type, so that exact intervals stay exact.
const WIDE: Range = Range {
    low: i128::MIN,
    high: i128::MAX,
};

/// The value of a name plus an offset. Name 0 is the number zero.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct Value {
    name: usize,
    offset: i128,
}

fn constant(value: i128) -> Value {
    Value {
        name: 0,
        offset: value,
    }
}

/// What a name stands for. Equal terms are one name: the functions in the
/// class are deterministic.
#[derive(Clone, Eq, PartialEq)]
enum Term {
    Parameter(usize),
    Binary(u8, Value, Value),
    Negated(Value),
    Call(String, Vec<Value>),
    Record(Vec<(DeclarationId, Value)>),
    Field(Value, DeclarationId),
    Case(DeclarationId, Vec<(DeclarationId, Value)>),
    /// What a vector or byte operation gave for these arguments.
    Made(String, Vec<Value>),
    Length(Value),
    /// Names, each times a number that is not zero, ordered by name and more
    /// than one name once. Sums, differences and products with a constant that
    /// a path completed are exact, so equal sums are one name.
    Sum(Vec<(usize, i128)>),
    /// An assigned name at the head of the loop in this run of it. A callee
    /// read in place of its call may run one loop twice on a path, with other
    /// values, so the run is part of the name.
    Head(usize, ValueId),
}

#[derive(Clone)]
struct Path {
    env: BTreeMap<ValueId, Value>,
    /// `left - right <= most`.
    facts: Vec<(usize, usize, i128)>,
    /// The operations that this path completed, so they cannot fail again in
    /// the same type, named by its least and greatest value.
    completed: BTreeSet<(u8, Value, Value, i128, i128)>,
    /// The variant case that a `match` found a value to be.
    cases: BTreeMap<Value, DeclarationId>,
    /// The variant cases that a `match` found a value not to be.
    ruled_out: BTreeSet<(Value, DeclarationId)>,
}

struct Walk<'c, 'a> {
    callees: &'c Callees<'a>,
    terms: Vec<Term>,
    steps: usize,
    work: &'c Cell<u64>,
    /// The types of the assigned names.
    types: BTreeMap<ValueId, ResolvedType>,
    /// The paths that reached `break` or `continue`, waiting for their loop.
    exits: Vec<(ExpressionId, LexicalExitKind, Path)>,
    /// The paths that reached `return`, with what they return.
    returns: Paths,
    /// The second walk: join alike paths and walk callees without `ensures`.
    again: bool,
    /// The callees that are being walked in place of a call.
    depth: usize,
    /// The runs of loops so far.
    loops: usize,
}

type Paths = Vec<(Path, Value)>;

impl Walk<'_, '_> {
    /// Spend `units` of work; `None` when there is none left.
    fn charge(&self, units: usize) -> Option<()> {
        let left = self.work.get().saturating_sub(units as u64);
        self.work.set(left);
        (left > 0).then_some(())
    }

    fn name(&mut self, term: Term) -> Value {
        // `eval` stops when this finds nothing left.
        let _ = self.charge(self.terms.len());
        let at = match self.terms.iter().position(|known| *known == term) {
            Some(at) => at,
            None => {
                self.terms.push(term);
                self.terms.len() - 1
            }
        };
        Value {
            name: at + 1,
            offset: 0,
        }
    }

    /// The least distances from `from` to every name, `None` when the facts
    /// contradict each other. With no work left nothing is known, which is
    /// not a contradiction.
    fn distances(&self, path: &Path, from: Option<usize>) -> Option<Vec<Option<i128>>> {
        let names = self.terms.len() + 1;
        let start = if from.is_some() { None } else { Some(0i128) };
        let mut distance: Vec<Option<i128>> = vec![start; names];
        if let Some(from) = from {
            distance[from] = Some(0);
        }
        for _ in 0..=names {
            if self.charge(names + path.facts.len()).is_none() {
                return Some(vec![None; names]);
            }
            let mut changed = false;
            for &(left, right, most) in &path.facts {
                if let Some(at) = distance[right] {
                    let through = at.saturating_add(most);
                    if distance[left].map_or(true, |known| through < known) {
                        distance[left] = Some(through);
                        changed = true;
                    }
                }
            }
            if !changed {
                return Some(distance);
            }
        }
        None
    }

    /// One field of a record or variant value.
    fn field(&mut self, of: Value, field: &DeclarationId) -> Value {
        if let Some(Term::Record(fields) | Term::Case(_, fields)) =
            of.name.checked_sub(1).map(|at| &self.terms[at])
        {
            if let Some((_, value)) = fields.iter().find(|(known, _)| known == field) {
                return *value;
            }
        }
        self.name(Term::Field(of, field.clone()))
    }

    fn feasible(&self, path: &Path) -> bool {
        self.distances(path, None).is_some()
    }

    /// The most that `a - b` can be on this path, where the facts say.
    fn at_most(&self, path: &Path, a: Value, b: Value) -> Option<i128> {
        let between = self.distances(path, Some(b.name))?[a.name]?;
        Some(between.saturating_add(a.offset).saturating_sub(b.offset))
    }

    /// The term that `value` names, without an offset.
    fn term(&self, value: Value) -> Option<&Term> {
        let at = value.name.checked_sub(1).filter(|_| value.offset == 0)?;
        self.terms.get(at)
    }

    /// Whether `value` is the remainder of a division by `divisor`, which is
    /// therefore smaller than `divisor` in magnitude.
    fn remainder_by(&self, value: Value, divisor: Value) -> bool {
        matches!(self.term(value), Some(Term::Binary(op, _, by))
            if *op == B::Rem as u8 && *by == divisor)
    }

    /// Whether `of` divides every term of the sum that `value` names.
    fn multiple(&self, value: Value, of: i128) -> bool {
        let divided = |number: i128| number.checked_rem(of) == Some(0);
        let at = value.name.checked_sub(1);
        matches!(at.and_then(|at| self.terms.get(at)), Some(Term::Sum(parts))
            if divided(value.offset) && parts.iter().all(|&(_, times)| divided(times)))
    }

    /// `value` as names times numbers, and a number.
    fn parts(&self, value: Value) -> (Vec<(usize, i128)>, i128) {
        let parts = match value.name.checked_sub(1).map(|at| &self.terms[at]) {
            None => Vec::new(),
            Some(Term::Sum(parts)) => parts.clone(),
            Some(_) => vec![(value.name, 1)],
        };
        (parts, value.offset)
    }

    /// The value of `a op b` as a sum, `None` for a product of two names and
    /// for numbers past `i128`.
    fn linear(&mut self, op: B, a: Value, b: Value) -> Option<Value> {
        let (of_a, of_b) = (self.parts(a), self.parts(b));
        let ((mut parts, offset), (more, added), times) = match op {
            B::Add => (of_a, of_b, 1),
            B::Sub => (of_a, of_b, -1),
            B::Mul if of_b.0.is_empty() => ((Vec::new(), 0), of_a, of_b.1),
            B::Mul if of_a.0.is_empty() => ((Vec::new(), 0), of_b, of_a.1),
            _ => return None,
        };
        let offset = offset.checked_add(added.checked_mul(times)?)?;
        for (name, number) in more {
            let number = number.checked_mul(times)?;
            match parts.binary_search_by_key(&name, |part| part.0) {
                Ok(at) => parts[at].1 = parts[at].1.checked_add(number)?,
                Err(at) => parts.insert(at, (name, number)),
            }
        }
        parts.retain(|&(_, number)| number != 0);
        let name = match parts[..] {
            [] => 0,
            [(name, 1)] => name,
            _ => self.name(Term::Sum(parts)).name,
        };
        Some(Value { name, offset })
    }

    /// The interval of `value` on this path, `None` on a contradiction.
    fn bounds(&self, path: &Path, value: Value) -> Option<Range> {
        if value.name == 0 {
            return Some(Range::point(value.offset));
        }
        let above = self.distances(path, Some(0))?[value.name];
        let below = self.distances(path, Some(value.name))?[0];
        Some(Range {
            low: below.map_or(i128::MIN, |d| value.offset.saturating_sub(d)),
            high: above.map_or(i128::MAX, |d| value.offset.saturating_add(d)),
        })
    }
}

/// Record `left - right <= most`.
fn fact(path: &mut Path, left: Value, right: Value, most: i128) {
    let most = most
        .saturating_sub(left.offset)
        .saturating_add(right.offset);
    path.facts.push((left.name, right.name, most));
}

fn within(path: &mut Path, value: Value, range: Range) {
    fact(path, value, constant(0), range.high);
    fact(path, constant(0), value, range.low.saturating_neg());
}

/// The paths on which `left op right` is `wanted`.
fn assume(walk: &Walk, path: &Path, op: B, left: Value, right: Value, wanted: bool) -> Vec<Path> {
    let op = match (op, wanted) {
        (op, true) => op,
        (B::Eq, _) => B::Ne,
        (B::Ne, _) => B::Eq,
        (B::Lt, _) => B::Ge,
        (B::Ge, _) => B::Lt,
        (B::Le, _) => B::Gt,
        (B::Gt, _) => B::Le,
        (op, _) => op,
    };
    let cases: &[&[(bool, i128)]] = match op {
        // `false` is `left - right`, `true` is `right - left`.
        B::Lt => &[&[(false, -1)]],
        B::Le => &[&[(false, 0)]],
        B::Gt => &[&[(true, -1)]],
        B::Ge => &[&[(true, 0)]],
        B::Eq => &[&[(false, 0), (true, 0)]],
        B::Ne => &[&[(false, -1)], &[(true, -1)]],
        _ => return Vec::new(),
    };
    let mut found = Vec::new();
    for case in cases {
        let mut next = path.clone();
        for &(reversed, most) in *case {
            if reversed {
                fact(&mut next, right, left, most);
            } else {
                fact(&mut next, left, right, most);
            }
        }
        if walk.feasible(&next) {
            found.push(next);
        }
    }
    found
}

/// The paths of one bool value, each with the constant it has there.
fn settled(walk: &Walk, path: Path, value: Value) -> Paths {
    if value.name == 0 {
        return vec![(path, value)];
    }
    let mut found = Vec::new();
    for truth in [0, 1] {
        for next in assume(walk, &path, B::Eq, value, constant(truth), true) {
            found.push((next, constant(truth)));
        }
    }
    found
}

/// The paths through `expr` that give a value. With `clause`, an operation
/// that may fail ends the walk instead of ending a path.
fn eval(walk: &mut Walk, expr: &ResolvedExpr, path: Path, clause: bool) -> Option<Paths> {
    walk.steps = walk.steps.checked_sub(1)?;
    walk.charge(1 + path.env.len() + path.facts.len())?;
    // `None` for a type that no operation here reads as a number.
    let every = Range::of(&expr.ty);
    let found: Paths = match &expr.kind {
        E::Int(_) | E::Int32(_) | E::Uint8(_) | E::Usize(_) | E::Bool(_) => {
            vec![(path, constant(literal(&expr.kind)?))]
        }
        E::Place(place) => {
            let mut path = path;
            let mut value = *path.env.get(&place.root)?;
            for projection in &place.projections {
                let PlaceProjection::Field(field) = projection else {
                    return None;
                };
                value = walk.field(value, field);
            }
            // The type bounds a field as it bounds any value.
            if let Some(every) = every.filter(|_| !place.projections.is_empty()) {
                within(&mut path, value, every);
            }
            if walk.feasible(&path) {
                vec![(path, value)]
            } else {
                Vec::new()
            }
        }
        // A record may fail its invariant, so no clause may construct one.
        E::ConstructRecord { fields, .. } if !clause => parts(walk, fields, path, clause)?
            .into_iter()
            .map(|(path, values)| (path, walk.name(Term::Record(values))))
            .collect(),
        E::ConstructVariant { case, fields, .. } => parts(walk, fields, path, clause)?
            .into_iter()
            .map(|(path, values)| (path, walk.name(Term::Case(case.clone(), values))))
            .collect(),
        E::Match {
            scrutinee, arms, ..
        } => matching::arms(walk, scrutinee, arms, path, clause)?,
        E::Unary { op, value } => {
            let mut found = Vec::new();
            for (mut path, value) in eval(walk, value, path, clause)? {
                match op {
                    UnaryOp::Not => found.push((path, constant(1 - value.offset))),
                    UnaryOp::Neg => {
                        let every = every?;
                        let range = walk.bounds(&path, value)?;
                        let exact = Range {
                            low: range.high.saturating_neg(),
                            high: range.low.saturating_neg(),
                        };
                        if clause && (exact.low < every.low || exact.high > every.high) {
                            return None;
                        }
                        let Some(range) = exact.meet(every) else {
                            continue;
                        };
                        let result = if value.name == 0 {
                            constant(-value.offset)
                        } else {
                            walk.name(Term::Negated(value))
                        };
                        within(&mut path, result, range);
                        if walk.feasible(&path) {
                            found.push((path, result));
                        }
                    }
                }
            }
            found
        }
        E::Binary { op, left, right } => {
            let mut found = Vec::new();
            for (path, a) in eval(walk, left, path, clause)? {
                match op {
                    B::And | B::Or => {
                        if a.offset == i128::from(*op == B::Or) {
                            found.push((path, a));
                        } else {
                            found.extend(eval(walk, right, path, clause)?);
                        }
                        continue;
                    }
                    _ => {}
                }
                // Only numbers and bools compare by the value of a name.
                Range::of(&left.ty)?;
                for (path, b) in eval(walk, right, path, clause)? {
                    match op {
                        B::Add | B::Sub | B::Mul | B::Div | B::Rem => {
                            found.extend(operate(walk, path, *op, (a, b), every?, clause)?);
                        }
                        _ => {
                            for truth in [true, false] {
                                for next in assume(walk, &path, *op, a, b, truth) {
                                    found.push((next, constant(i128::from(truth))));
                                }
                            }
                        }
                    }
                    if found.len() > PATHS {
                        return None;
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
            for (path, test) in eval(walk, condition, path, clause)? {
                let branch = if test.offset == 1 {
                    then_branch
                } else {
                    else_branch
                };
                found.extend(eval(walk, branch, path, clause)?);
                if found.len() > PATHS {
                    return None;
                }
            }
            found
        }
        // The path does not go on; `loops` takes it up.
        E::LexicalExit {
            kind: kind @ (LexicalExitKind::Break | LexicalExitKind::Continue),
            target: ControlTarget::Loop { site, .. },
            value: None,
        } => {
            walk.exits.push((site.clone(), *kind, path));
            if walk.exits.len() > PATHS {
                return None;
            }
            Vec::new()
        }
        // `prove` takes it up with the paths that reach the end.
        E::LexicalExit {
            kind: LexicalExitKind::Return,
            value: Some(value),
            ..
        } => {
            let returned = eval(walk, value, path, clause)?;
            walk.returns.extend(returned);
            if walk.returns.len() > PATHS {
                return None;
            }
            Vec::new()
        }
        E::Block { statements, tail } => {
            let mut open = vec![path];
            for statement in statements {
                // A latch that runs a step of its own is not followed.
                if let S::While {
                    condition, body, ..
                }
                | S::LexicalWhile {
                    condition,
                    body,
                    latch: LoopLatchKind::Condition,
                    ..
                } = statement
                {
                    if clause {
                        return None;
                    }
                    let mut next = Vec::new();
                    for path in open {
                        next.extend(loops::run(walk, condition, body, path)?);
                        if next.len() > PATHS {
                            return None;
                        }
                    }
                    open = next;
                    continue;
                }
                if let S::Assign {
                    binding,
                    field: None,
                    ..
                } = statement
                {
                    walk.types.insert(binding.id.clone(), binding.ty.clone());
                }
                let (name, value) = match statement {
                    S::Let { binding, value, .. }
                    | S::Assign {
                        binding,
                        field: None,
                        value,
                        ..
                    } => (Some(&binding.id), value),
                    S::CopyDiscard { value, .. } => (None, value),
                    _ => return None,
                };
                let mut next = Vec::new();
                for path in open {
                    for (mut path, value) in eval(walk, value, path, clause)? {
                        if let Some(name) = name {
                            path.env.insert(name.clone(), value);
                        }
                        next.push(path);
                    }
                    if next.len() > PATHS {
                        return None;
                    }
                }
                open = if walk.again {
                    joined(walk, next)?
                } else {
                    next
                };
            }
            let mut found = Vec::new();
            for path in open {
                found.extend(eval(walk, tail, path, clause)?);
                if found.len() > PATHS {
                    return None;
                }
            }
            found
        }
        // A view has the elements of what it views.
        E::BorrowPlace { place, .. } => {
            let mut value = *path.env.get(&place.root)?;
            for projection in &place.projections {
                let PlaceProjection::Field(field) = projection else {
                    return None;
                };
                value = walk.field(value, field);
            }
            vec![(path, value)]
        }
        E::Call { callee, args, .. } if ops::known(callee.as_str()) => {
            ops::call(walk, callee.as_str(), args, every, path, clause)?
        }
        E::Call {
            callee,
            type_arguments,
            instance: None,
            args,
        } if type_arguments.is_empty() => {
            let mut open: Vec<(Path, Vec<Value>)> = vec![(path, Vec::new())];
            for arg in args {
                let mut next = Vec::new();
                for (path, values) in open {
                    for (path, value) in eval(walk, arg, path, clause)? {
                        let mut values = values.clone();
                        values.push(value);
                        next.push((path, values));
                    }
                    if next.len() > PATHS {
                        return None;
                    }
                }
                open = next;
            }
            let mut found = Vec::new();
            for (mut path, values) in open {
                if conversion(callee.as_str()) {
                    // A conversion that returns kept the value.
                    let every = every?;
                    let [value] = values[..] else {
                        return None;
                    };
                    let range = walk.bounds(&path, value)?;
                    if clause && (range.low < every.low || range.high > every.high) {
                        return None;
                    }
                    within(&mut path, value, every);
                    if walk.feasible(&path) {
                        found.push((path, value));
                    }
                } else {
                    let walked = walk
                        .again
                        .then(|| inlined(walk, path.clone(), callee.as_str(), &values, clause))
                        .flatten();
                    match walked {
                        Some(paths) => found.extend(paths),
                        None if clause => return None,
                        None => {
                            found.extend(returned(walk, path, callee.as_str(), values, every)?);
                        }
                    }
                    if found.len() > PATHS {
                        return None;
                    }
                }
            }
            found
        }
        _ => return None,
    };
    // A bool is a constant on each path, which splits where it is not known.
    let found = if expr.ty == ResolvedType::Bool {
        found
            .into_iter()
            .flat_map(|(path, value)| settled(walk, path, value))
            .collect()
    } else {
        found
    };
    (found.len() <= PATHS).then_some(found)
}

/// One path for those that bind the same values. It says only what every one
/// of them says, so it covers each of them.
fn joined(walk: &Walk, paths: Vec<Path>) -> Option<Vec<Path>> {
    let mut found: Vec<Path> = Vec::new();
    for path in paths {
        walk.charge(1 + found.len() * path.env.len() + path.facts.len())?;
        let Some(kept) = found.iter_mut().find(|kept| kept.env == path.env) else {
            found.push(path);
            continue;
        };
        walk.charge(kept.facts.len() * path.facts.len())?;
        kept.facts.retain(|fact| path.facts.contains(fact));
        kept.completed.retain(|ran| path.completed.contains(ran));
        kept.cases
            .retain(|value, case| path.cases.get(value) == Some(&*case));
        kept.ruled_out
            .retain(|ruled| path.ruled_out.contains(ruled));
    }
    Some(found)
}

/// Whether `body` is one conversion, which says more than bounds on it can.
fn only_converts(body: &ResolvedExpr) -> bool {
    match &body.kind {
        E::Block { statements, tail } => statements.is_empty() && only_converts(tail),
        E::Call { callee, .. } => conversion(callee.as_str()),
        _ => false,
    }
}

/// Whether the body of `function` has no loop and calls only operations that
/// a path follows and conversions, so that walking it says at least as much as
/// its `ensures` does.
fn leaf(callees: &Callees, function: &ResolvedFunction) -> bool {
    let mut leaf = true;
    semaprax::hir::function_value::walk(function, |expr| match &expr.kind {
        E::Call { callee, .. } => {
            let callee = callee.as_str();
            leaf &= conversion(callee)
                || ops::known(callee)
                || callees
                    .get(callee)
                    .is_some_and(|called| only_converts(&called.function.body));
        }
        E::Block { statements, .. } => {
            leaf &= statements.iter().all(|s| matches!(s, S::Let { .. }));
        }
        _ => {}
    });
    leaf
}

/// The paths through the body of a callee that states no `ensures`, or is a
/// [`leaf`], in place of its call. A clause may call only one without `requires` too, so that no
/// contract can fail inside it.
fn inlined(
    walk: &mut Walk,
    mut path: Path,
    callee: &str,
    args: &[Value],
    clause: bool,
) -> Option<Paths> {
    let callees = walk.callees;
    let function = callees.get(callee)?.function;
    let shared = |param: &ResolvedParam| param.ownership == OwnershipMode::Shared;
    if walk.depth >= 2
        || (!function.ensures.is_empty() && (clause || !leaf(callees, function)))
        || (clause && !function.requires.is_empty())
        || !function.effects.is_empty()
        || function.yields.is_some()
        || function.params.iter().any(shared)
        || function.params.len() != args.len()
    {
        return None;
    }
    let caller = path.env.clone();
    for (param, value) in function.params.iter().zip(args) {
        path.env.insert(param.id.clone(), *value);
    }
    let returns = std::mem::take(&mut walk.returns);
    let exits = walk.exits.len();
    walk.depth += 1;
    let ended = eval(walk, &function.body, path, clause);
    walk.depth -= 1;
    walk.exits.truncate(exits);
    let returned = std::mem::replace(&mut walk.returns, returns);
    let mut found = ended?;
    found.extend(returned);
    for (path, _) in &mut found {
        path.env = caller.clone();
    }
    (found.len() <= PATHS).then_some(found)
}

type Parts = Vec<(Path, Vec<(DeclarationId, Value)>)>;

/// The paths through the fields of a constructor, in authored order.
fn parts(
    walk: &mut Walk,
    fields: &[ResolvedFieldInitializer],
    path: Path,
    clause: bool,
) -> Option<Parts> {
    let mut open: Parts = vec![(path, Vec::new())];
    for field in fields {
        let mut next = Vec::new();
        for (path, values) in open {
            for (path, value) in eval(walk, &field.value, path, clause)? {
                let mut values = values.clone();
                values.push((field.field.clone(), value));
                next.push((path, values));
            }
            if next.len() > PATHS {
                return None;
            }
        }
        open = next;
    }
    Some(open)
}

/// One checked operation.
fn operate(
    walk: &mut Walk,
    mut path: Path,
    op: B,
    (a, b): (Value, Value),
    every: Range,
    clause: bool,
) -> Option<Paths> {
    let (left, right) = (walk.bounds(&path, a)?, walk.bounds(&path, b)?);
    let commutes = matches!(op, B::Add | B::Mul) && b < a;
    let key = if commutes {
        (op as u8, b, a)
    } else {
        (op as u8, a, b)
    };
    let ran = (key.0, key.1, key.2, every.low, every.high);
    let divides = matches!(op, B::Div | B::Rem);
    let may_fail =
        divides && (right.has(0) || (every.low < 0 && left.has(every.low) && right.has(-1)));
    let mut exact = apply(op, left, right, WIDE);
    // What is known of the order of two names bounds their difference.
    if op == B::Sub && a.name != 0 && b.name != 0 {
        let order = Range {
            low: walk
                .at_most(&path, b, a)
                .map_or(i128::MIN, i128::saturating_neg),
            high: walk.at_most(&path, a, b).unwrap_or(i128::MAX),
        };
        exact = exact.meet(order).unwrap_or(exact);
    }
    // A remainder plus a positive divisor, or less a negative one, is positive.
    let lifted = match op {
        B::Add => right.low > 0,
        B::Sub => right.high < 0,
        _ => false,
    };
    if lifted && walk.remainder_by(a, b) {
        let positive = Range {
            low: 1,
            high: i128::MAX,
        };
        exact = exact.meet(positive).unwrap_or(exact);
    }
    if clause
        && !path.completed.contains(&ran)
        && (may_fail || exact.low < every.low || exact.high > every.high)
    {
        return None;
    }
    // A path on which the operation must fail returns nothing.
    let Some(range) = exact.meet(every) else {
        return Some(Vec::new());
    };
    if divides && right == Range::point(0) {
        return Some(Vec::new());
    }
    let summed = walk.linear(op, a, b);
    let result = match op {
        B::Rem if b.name == 0 && walk.multiple(a, b.offset) => constant(0),
        _ => {
            let result = match summed {
                Some(sum) => sum,
                None => walk.name(Term::Binary(key.0, key.1, key.2)),
            };
            match op {
                // Below a positive divisor, and no more than a dividend that
                // is not negative.
                B::Rem if right.low > 0 => {
                    fact(&mut path, result, b, -1);
                    if left.low >= 0 {
                        fact(&mut path, result, a, 0);
                    }
                }
                // The offset says it all.
                B::Add if a.name == 0 || b.name == 0 => {}
                B::Sub if b.name == 0 => {}
                // `result - a` is `b`, and `result - b` is `a`.
                B::Add => {
                    fact(&mut path, result, a, right.high);
                    fact(&mut path, a, result, right.low.saturating_neg());
                    fact(&mut path, result, b, left.high);
                    fact(&mut path, b, result, left.low.saturating_neg());
                }
                // `a - result` is `b`.
                B::Sub => {
                    fact(&mut path, a, result, right.high);
                    fact(&mut path, result, a, right.low.saturating_neg());
                }
                _ => {}
            }
            result
        }
    };
    within(&mut path, result, range);
    path.completed.insert(ran);
    Some(if walk.feasible(&path) {
        vec![(path, result)]
    } else {
        Vec::new()
    })
}

/// The paths after a call that returns, with what the proved `ensures` of the
/// callee say about its result.
fn returned(
    walk: &mut Walk,
    mut path: Path,
    callee: &str,
    args: Vec<Value>,
    every: Option<Range>,
) -> Option<Paths> {
    let callees = walk.callees;
    let row = callees.get(callee)?;
    let function = row.function;
    // An argument that the callee may only read or own is the same value after
    // the call; a shared one may not be.
    let shared = |param: &ResolvedParam| param.ownership == OwnershipMode::Shared;
    if !function.effects.is_empty()
        || function.yields.is_some()
        || function.params.iter().any(shared)
        || function.params.len() != args.len()
    {
        return None;
    }
    let result = walk.name(Term::Call(callee.to_owned(), args.clone()));
    if let Some(every) = every {
        within(&mut path, result, every);
    }
    let caller = path.env.clone();
    for (param, value) in function.params.iter().zip(&args) {
        path.env.insert(param.id.clone(), *value);
    }
    path.env.insert(function.result_id.clone(), result);
    let mut open = vec![path];
    for (index, clause) in function.ensures.iter().enumerate() {
        if !row.proved.contains(&index) {
            continue;
        }
        let mut next = Vec::new();
        for path in open {
            for (path, truth) in eval(walk, clause, path, false)? {
                if truth.offset == 1 {
                    next.push(path);
                }
            }
            if next.len() > PATHS {
                return None;
            }
        }
        open = next;
    }
    Some(
        open.into_iter()
            .map(|mut path| {
                path.env = caller.clone();
                (path, result)
            })
            .collect(),
    )
}

/// The places of the `ensures` clauses of `function` that hold on every path.
/// `file` is the work left for the file of `function`.
pub(super) fn prove(
    function: &ResolvedFunction,
    callees: &Callees,
    file: &mut u64,
) -> Vec<(usize, usize)> {
    let allowed = (*file).min(FUNCTION_WORK);
    let work = Cell::new(allowed);
    let found = proved(function, callees, &work, false);
    *file -= allowed - work.get();
    let settled = found
        .as_ref()
        .is_some_and(|found| found.len() == function.ensures.len());
    let mut found = found.unwrap_or_default();
    // The second walk only adds. Its work is bounded for each function and
    // not taken from the file, so it takes nothing from a later first walk.
    if !settled {
        let more = Cell::new((*file).min(FUNCTION_WORK / 8));
        for at in proved(function, callees, &more, true).unwrap_or_default() {
            if !found.contains(&at) {
                found.push(at);
            }
        }
    }
    found
}

fn proved(
    function: &ResolvedFunction,
    callees: &Callees,
    work: &Cell<u64>,
    again: bool,
) -> Option<Vec<(usize, usize)>> {
    // Parameters and results of any type: a value is read only by its fields.
    if !function.effects.is_empty() || function.yields.is_some() || function.ensures.is_empty() {
        return None;
    }
    let walk = &mut Walk {
        callees,
        terms: Vec::new(),
        steps: STEPS,
        work,
        types: BTreeMap::new(),
        exits: Vec::new(),
        returns: Vec::new(),
        again,
        depth: 0,
        loops: 0,
    };
    let mut entry = Path {
        env: BTreeMap::new(),
        facts: Vec::new(),
        completed: BTreeSet::new(),
        cases: BTreeMap::new(),
        ruled_out: BTreeSet::new(),
    };
    for (index, param) in function.params.iter().enumerate() {
        let value = walk.name(Term::Parameter(index));
        if let Some(every) = Range::of(&param.ty) {
            within(&mut entry, value, every);
        }
        entry.env.insert(param.id.clone(), value);
    }
    let params = entry.env.clone();
    let mut open = vec![entry];
    for clause in &function.requires {
        let mut next = Vec::new();
        for path in open {
            for (path, truth) in eval(walk, clause, path, false)? {
                if truth.offset == 1 {
                    next.push(path);
                }
            }
            if next.len() > PATHS {
                return None;
            }
        }
        open = next;
    }
    let mut returns = Vec::new();
    for path in open {
        returns.extend(eval(walk, &function.body, path, false)?);
        if returns.len() > PATHS {
            return None;
        }
    }
    returns.append(&mut walk.returns);
    if returns.len() > PATHS {
        return None;
    }
    // When nothing meets `requires` and returns, nothing is claimed.
    if returns.is_empty() {
        return None;
    }
    let mut found = Vec::new();
    for clause in &function.ensures {
        let holds = returns.iter().all(|(path, result)| {
            let mut path = path.clone();
            // `ensures` reads the arguments as they were on entry.
            path.env = params.clone();
            path.env.insert(function.result_id.clone(), *result);
            walk.steps = STEPS;
            eval(walk, clause, path, true)
                .is_some_and(|ends| ends.iter().all(|(_, truth)| truth.offset == 1))
        });
        if holds {
            found.push((clause.span.start, clause.span.end));
        }
    }
    Some(found)
}
