//! Decide contract clauses from the bodies of functions, for
//! `check --contract-verdict`.
//!
//! The class is small: `i64`, `i32`, `u8`, `usize` and `bool` values, `let`,
//! assignment, `if`, the operators, the checked conversions between the
//! integers and calls of functions of the same kind, with no recursion, loop,
//! early exit or effect. Each named value gets an interval. `requires` narrows the parameters, a branch narrows by
//! its condition, and an operation that could fail for some value of its
//! operands gives every value of its type, never a wrapped one. A clause is
//! proved when it holds for every value in the intervals, so it holds whenever
//! the body returns. A clause is refuted only after its function was run on
//! arguments that meet `requires` and make it false.
//!
//! A call is read through the callee's contract alone. A callee checks its
//! `ensures` when it returns, so a caller may assume it. A clause that needs a
//! callee clause which is not itself proved here is not counted as proved: it
//! is reported as resting on that clause. A callee `requires` is reported as
//! violated only after its caller was run into the violation.
#[path = "body/invariants.rs"]
mod invariants;
#[path = "body/paths.rs"]
mod paths;
#[path = "body/sites.rs"]
mod sites;
pub(super) use sites::certain;

use super::vacuous;
use semaprax::ast::{loop_invariants, BinaryOp as B, UnaryOp};
use semaprax::hir::{
    ResolvedExpr, ResolvedExprKind as E, ResolvedFunction, ResolvedStatement as S,
    ResolvedType as T, ValueId,
};
use semaprax::project::ProjectDecidedClause;
use std::collections::{BTreeMap, BTreeSet};

/// Argument tuples tried to confirm one refutation.
const WITNESSES: usize = 256;
/// Expressions evaluated, and calls nested, in one concrete run.
const STEPS: usize = 10_000;
const CALLS: usize = 64;
/// Expressions that plain `check` and `lint` evaluate over all concrete runs
/// of one program or Project.
const CHECK_STEPS: usize = 2_000_000;
/// Values from one function that a witness is moved to.
const BOUNDARIES: usize = 48;

/// Both ends included; `false` is 0 and `true` is 1.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Range {
    low: i128,
    high: i128,
}

type Env = BTreeMap<ValueId, Range>;

/// A function that a call may name.
struct Callee<'a> {
    path: &'a str,
    function: &'a ResolvedFunction,
    /// The `ensures` clauses that hold whenever the function returns.
    proved: BTreeSet<usize>,
}

type Callees<'a> = BTreeMap<&'a str, Callee<'a>>;

/// What one pass over a body may use of its callees.
struct Summaries<'c, 'a> {
    callees: &'c Callees<'a>,
    /// Whether unproved `ensures` clauses are assumed too.
    assume: bool,
    /// The unproved clauses that narrowed something.
    rests: BTreeSet<String>,
    /// What the intervals show of each arithmetic site, when that is asked.
    sites: Option<sites::Facts>,
}

impl Range {
    fn point(value: i128) -> Self {
        Self {
            low: value,
            high: value,
        }
    }

    /// Every value of the type, `None` for a type outside the class.
    fn of(ty: &T) -> Option<Self> {
        let (low, high) = match ty {
            T::I64 => (i64::MIN.into(), i64::MAX.into()),
            T::I32 => (i32::MIN.into(), i32::MAX.into()),
            T::U8 => (0, u8::MAX.into()),
            T::Usize => (0, u64::MAX.into()),
            T::Bool => (0, 1),
            _ => return None,
        };
        Some(Self { low, high })
    }

    /// An exact interval, or all of `every` when some value does not fit.
    fn fit(low: i128, high: i128, every: Self) -> Self {
        if low < every.low || high > every.high {
            every
        } else {
            Self { low, high }
        }
    }

    fn has(self, value: i128) -> bool {
        self.low <= value && value <= self.high
    }

    fn join(self, other: Self) -> Self {
        Self {
            low: self.low.min(other.low),
            high: self.high.max(other.high),
        }
    }

    fn meet(self, other: Self) -> Option<Self> {
        let low = self.low.max(other.low);
        let high = self.high.min(other.high);
        (low <= high).then_some(Self { low, high })
    }
}

fn corners(values: [i128; 4], every: Range) -> Range {
    let [a, b, c, d] = values;
    Range::fit(a.min(b).min(c).min(d), a.max(b).max(c).max(d), every)
}

/// The values of `left op right` over two intervals. `every` holds the values
/// of the type of the result.
fn apply(op: B, left: Range, right: Range, every: Range) -> Range {
    let (a, b, c, d) = (left.low, left.high, right.low, right.high);
    let truth = |always: bool, never: bool| Range {
        low: i128::from(always),
        high: i128::from(!never),
    };
    // Division by zero, and the one signed quotient that does not fit, fail.
    let fails = right.has(0) || (every.low < 0 && left.has(every.low) && right.has(-1));
    match op {
        B::Add => Range::fit(a + c, b + d, every),
        B::Sub => Range::fit(a - d, b - c, every),
        // Two `usize` bounds can multiply past `i128`, which saturation keeps
        // out of every type.
        B::Mul => corners(
            [
                a.saturating_mul(c),
                a.saturating_mul(d),
                b.saturating_mul(c),
                b.saturating_mul(d),
            ],
            every,
        ),
        B::Div | B::Rem if fails => every,
        // The divisor keeps its sign, so the quotient is monotone in both.
        B::Div => corners([a / c, a / d, b / c, b / d], every),
        B::Rem if a == b && c == d => Range::point(a % c),
        B::Rem => {
            // The remainder has the sign of the dividend and is smaller than
            // the divisor.
            let most = c.abs().max(d.abs()) - 1;
            Range {
                low: a.max(-most).min(0),
                high: b.min(most).max(0),
            }
        }
        B::Eq => truth(a == b && c == d && a == c, b < c || d < a),
        B::Ne => truth(b < c || d < a, a == b && c == d && a == c),
        B::Lt => truth(b < c, a >= d),
        B::Le => truth(b <= c, a > d),
        B::Gt => truth(a > d, b <= c),
        B::Ge => truth(a >= d, b < c),
        B::And => Range {
            low: a.min(c),
            high: b.min(d),
        },
        B::Or => Range {
            low: a.max(c),
            high: b.max(d),
        },
    }
}

fn negate(value: Range, every: Range) -> Range {
    Range::fit(-value.high, -value.low, every)
}

/// The checked conversions between the integer types. Each keeps the value or
/// fails.
fn conversion(callee: &str) -> bool {
    matches!(
        callee,
        "core.num.usize_from_i64"
            | "core.num.i64_from_usize"
            | "core.num.i64_from_u8"
            | "core.num.i64_from_i32"
            | "core.num.usize_from_u8"
            | "core.num.u8_from_i64"
    )
}

/// The value of a written integer or truth value.
fn literal(kind: &E) -> Option<i128> {
    Some(match kind {
        E::Int(value) => i128::from(*value),
        E::Int32(value) => i128::from(*value),
        E::Uint8(value) => i128::from(*value),
        E::Usize(value) => i128::from(*value),
        E::Bool(value) => i128::from(*value),
        _ => return None,
    })
}

fn join(mut left: Env, right: &Env) -> Env {
    left.retain(|id, _| right.contains_key(id));
    for (id, range) in &mut left {
        *range = range.join(right[id]);
    }
    left
}

/// The interval of an expression, updating `env` by its assignments. `None`
/// for a construct outside the class.
fn eval(expr: &ResolvedExpr, env: &mut Env, calls: &mut Summaries) -> Option<Range> {
    let every = Range::of(&expr.ty)?;
    Some(match &expr.kind {
        E::Int(_) | E::Int32(_) | E::Uint8(_) | E::Usize(_) | E::Bool(_) => {
            Range::point(literal(&expr.kind)?)
        }
        E::Place(place) if place.projections.is_empty() => *env.get(&place.root)?,
        E::Unary { op, value } => {
            let value = eval(value, env, calls)?;
            if *op == UnaryOp::Neg {
                sites::note_negation(calls, expr, value, every);
            }
            match op {
                UnaryOp::Neg => negate(value, every),
                UnaryOp::Not => Range {
                    low: 1 - value.high,
                    high: 1 - value.low,
                },
            }
        }
        E::Binary {
            op: op @ (B::And | B::Or),
            left,
            right,
        } => {
            // The value of the left operand that decides alone.
            let short = i128::from(*op == B::Or);
            let first = eval(left, env, calls)?;
            if first == Range::point(short) {
                return Some(first);
            }
            let mut after = env.clone();
            if !refine(left, &mut after, short == 0) {
                return Some(Range::point(short));
            }
            let second = eval(right, &mut after, calls)?;
            if first.has(short) {
                *env = join(after, env);
                Range::point(short).join(second)
            } else {
                *env = after;
                second
            }
        }
        E::Binary { op, left, right } => {
            let left = eval(left, env, calls)?;
            let right = eval(right, env, calls)?;
            sites::note(calls, expr, *op, left, right, every);
            apply(*op, left, right, every).meet(every)?
        }
        E::If {
            condition,
            then_branch,
            else_branch,
        } => {
            let test = eval(condition, env, calls)?;
            let mut taken: Option<(Range, Env)> = None;
            for (wanted, branch) in [(true, then_branch), (false, else_branch)] {
                if !test.has(i128::from(wanted)) {
                    continue;
                }
                let mut inner = env.clone();
                if !refine(condition, &mut inner, wanted) {
                    continue;
                }
                let value = eval(branch, &mut inner, calls)?;
                taken = Some(match taken {
                    None => (value, inner),
                    Some((other, rest)) => (value.join(other), join(inner, &rest)),
                });
            }
            let (value, after) = taken?;
            *env = after;
            value
        }
        E::Block { statements, tail } => {
            for statement in statements {
                match statement {
                    S::Let { binding, value, .. }
                    | S::Assign {
                        binding,
                        field: None,
                        value,
                        ..
                    } => {
                        let value = eval(value, env, calls)?;
                        env.insert(binding.id.clone(), value);
                    }
                    S::CopyDiscard { value, .. } => {
                        eval(value, env, calls)?;
                    }
                    _ => return None,
                }
            }
            eval(tail, env, calls)?
        }
        E::Call {
            callee,
            type_arguments,
            instance: None,
            args,
        } if type_arguments.is_empty() => {
            let mut values = Vec::new();
            for arg in args {
                values.push(eval(arg, env, calls)?);
            }
            match values[..] {
                // A conversion that returns kept the value.
                [value] if conversion(callee.as_str()) => value.meet(every).unwrap_or(every),
                _ => returned(callee.as_str(), &values, calls)?,
            }
        }
        _ => return None,
    })
}

/// The result of a call that returns, from the callee's contract. A callee
/// returns only when its `requires` and then its `ensures` hold.
fn returned(callee: &str, args: &[Range], calls: &mut Summaries) -> Option<Range> {
    let callees = calls.callees;
    let Callee {
        function, proved, ..
    } = callees.get(callee)?;
    if !judged(function) || function.params.len() != args.len() {
        return None;
    }
    let full = Range::of(&function.return_type)?;
    let mut env: Env = function
        .params
        .iter()
        .map(|param| param.id.clone())
        .zip(args.iter().copied())
        .collect();
    for clause in &function.requires {
        let mut narrowed = env.clone();
        if refine(clause, &mut narrowed, true) {
            env = narrowed;
        }
    }
    env.insert(function.result_id.clone(), full);
    for (index, clause) in function.ensures.iter().enumerate() {
        let proved = proved.contains(&index);
        if !proved && !calls.assume {
            continue;
        }
        let mut narrowed = env.clone();
        if refine(clause, &mut narrowed, true) && narrowed != env {
            if !proved {
                calls.rests.insert(format!("{callee} ensures[{index}]"));
            }
            env = narrowed;
        }
    }
    env.get(&function.result_id).copied()
}

/// Whether the types and effects of a function are in the class.
fn judged(function: &ResolvedFunction) -> bool {
    function.effects.is_empty()
        && function.yields.is_none()
        && Range::of(&function.return_type).is_some()
        && function
            .params
            .iter()
            .all(|param| Range::of(&param.ty).is_some())
}

/// Nothing inside assigns, so a name has one value throughout.
fn plain(expr: &ResolvedExpr) -> bool {
    match &expr.kind {
        E::Int(_) | E::Int32(_) | E::Uint8(_) | E::Usize(_) | E::Bool(_) | E::Place(_) => true,
        E::Unary { value, .. } => plain(value),
        E::Binary { left, right, .. } => plain(left) && plain(right),
        _ => false,
    }
}

/// A written value or a name, with the name when it is one.
fn operand(expr: &ResolvedExpr, env: &Env) -> Option<(Range, Option<ValueId>)> {
    match &expr.kind {
        E::Unary {
            op: UnaryOp::Neg,
            value,
        } => {
            let value = -literal(&value.kind)?;
            let every = Range::of(&expr.ty)?;
            every.has(value).then(|| (Range::point(value), None))
        }
        E::Place(place) if place.projections.is_empty() => {
            Some((*env.get(&place.root)?, Some(place.root.clone())))
        }
        kind => Some((Range::point(literal(kind)?), None)),
    }
}

/// Comparisons of names and written values, joined by `!`, `&&` and `||`.
/// Evaluating such a clause cannot fail. The names are collected in order.
fn total(expr: &ResolvedExpr, env: &Env, names: &mut Vec<ValueId>) -> bool {
    match &expr.kind {
        E::Unary {
            op: UnaryOp::Not,
            value,
        } => total(value, env, names),
        E::Binary { op, left, right } => {
            !matches!(op, B::Add | B::Sub | B::Mul | B::Div | B::Rem)
                && total(left, env, names)
                && total(right, env, names)
        }
        _ => {
            let Some((_, name)) = operand(expr, env) else {
                return false;
            };
            if let Some(name) = name {
                if !names.contains(&name) {
                    names.push(name);
                }
            }
            true
        }
    }
}

fn narrow(env: &mut Env, name: Option<ValueId>, to: Range) -> bool {
    let Some(range) = name.and_then(|name| env.get_mut(&name)) else {
        return true;
    };
    let Some(met) = range.meet(to) else {
        return false;
    };
    *range = met;
    true
}

/// Narrow `env` to the cases where `condition` has the value `wanted`. `false`
/// when there is none. What cannot be read narrows nothing.
fn refine(condition: &ResolvedExpr, env: &mut Env, wanted: bool) -> bool {
    if !plain(condition) {
        return true;
    }
    match &condition.kind {
        E::Bool(value) => *value == wanted,
        E::Place(place) if place.projections.is_empty() => {
            let value = Range::point(i128::from(wanted));
            narrow(env, Some(place.root.clone()), value)
        }
        E::Unary {
            op: UnaryOp::Not,
            value,
        } => refine(value, env, !wanted),
        E::Binary {
            op: op @ (B::And | B::Or),
            left,
            right,
        } => {
            // `a && b` is true, and `a || b` false, when both sides agree.
            if wanted == (*op == B::And) {
                return refine(left, env, wanted) && refine(right, env, wanted);
            }
            let mut alone = env.clone();
            let first = refine(left, &mut alone, wanted);
            let mut both = env.clone();
            let second = refine(left, &mut both, !wanted) && refine(right, &mut both, wanted);
            match (first, second) {
                (true, true) => *env = join(alone, &both),
                (true, false) => *env = alone,
                (false, true) => *env = both,
                (false, false) => return false,
            }
            true
        }
        E::Binary { op, left, right } => compared(*op, left, right, env, wanted),
        _ => true,
    }
}

fn compared(op: B, left: &ResolvedExpr, right: &ResolvedExpr, env: &mut Env, wanted: bool) -> bool {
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
    let read = |side: &ResolvedExpr, env: &Env| {
        operand(side, env).or_else(|| Some((Range::of(&side.ty)?, None)))
    };
    let (Some((a, first)), Some((b, second))) = (read(left, env), read(right, env)) else {
        return true;
    };
    let truth = Range { low: 0, high: 1 };
    if apply(op, a, b, truth) == Range::point(0) {
        return false;
    }
    let below = |limit: i128| Range {
        low: i128::MIN,
        high: limit,
    };
    let above = |limit: i128| Range {
        low: limit,
        high: i128::MAX,
    };
    // A bound equal to the only excluded value moves inward by one.
    let without = |range: Range, other: Range| {
        let single = other.low == other.high;
        Range {
            low: range.low + i128::from(single && range.low == other.low),
            high: range.high - i128::from(single && range.high == other.low),
        }
    };
    let (to_first, to_second) = match op {
        B::Lt => (below(b.high - 1), above(a.low + 1)),
        B::Le => (below(b.high), above(a.low)),
        B::Gt => (above(b.low + 1), below(a.high - 1)),
        B::Ge => (above(b.low), below(a.high)),
        B::Eq => (b, a),
        B::Ne => (without(a, b), without(b, a)),
        _ => return true,
    };
    narrow(env, first, to_first) && narrow(env, second, to_second)
}

/// Why a concrete run gave no value.
enum Stop {
    /// It failed, ran too long or left the class.
    Fails,
    /// It called `callee` with arguments that its `requires[clause]` refuses.
    Refused {
        callee: String,
        clause: usize,
        arguments: String,
    },
}

struct Machine<'c, 'a> {
    callees: &'c Callees<'a>,
    steps: usize,
    depth: usize,
    /// The operation at which the run failed, when one did.
    fault: Option<sites::Fault>,
    /// A statement that prints is stepped over after its operands (`sites`).
    prints: bool,
}

/// The value of one run of an expression.
fn run(
    expr: &ResolvedExpr,
    env: &mut BTreeMap<ValueId, i128>,
    machine: &mut Machine,
) -> Result<i128, Stop> {
    let every = Range::of(&expr.ty).ok_or(Stop::Fails)?;
    let fitting = |value: Option<i128>| value.filter(|v| every.has(*v)).ok_or(Stop::Fails);
    machine.steps = machine.steps.checked_sub(1).ok_or(Stop::Fails)?;
    Ok(match &expr.kind {
        E::Int(_) | E::Int32(_) | E::Uint8(_) | E::Usize(_) | E::Bool(_) => {
            literal(&expr.kind).ok_or(Stop::Fails)?
        }
        E::Place(place) if place.projections.is_empty() => {
            *env.get(&place.root).ok_or(Stop::Fails)?
        }
        E::Unary { op, value } => {
            let value = run(value, env, machine)?;
            match op {
                UnaryOp::Neg => fitting(value.checked_neg())?,
                UnaryOp::Not => 1 - value,
            }
        }
        E::Binary { op, left, right } => {
            let a = run(left, env, machine)?;
            match op {
                B::And if a == 0 => return Ok(0),
                B::Or if a == 1 => return Ok(1),
                B::And | B::Or => return run(right, env, machine),
                _ => {}
            }
            let b = run(right, env, machine)?;
            // The remainder of the least signed value by -1 fails too.
            let overflows = every.low < 0 && a == every.low && b == -1;
            let value = match op {
                B::Add => a.checked_add(b),
                B::Sub => a.checked_sub(b),
                B::Mul => a.checked_mul(b),
                B::Div => a.checked_div(b),
                B::Rem => a.checked_rem(b).filter(|_| !overflows),
                B::Eq => Some(i128::from(a == b)),
                B::Ne => Some(i128::from(a != b)),
                B::Lt => Some(i128::from(a < b)),
                B::Le => Some(i128::from(a <= b)),
                B::Gt => Some(i128::from(a > b)),
                B::Ge => Some(i128::from(a >= b)),
                B::And | B::Or => return Err(Stop::Fails),
            };
            match fitting(value) {
                Ok(value) => value,
                Err(stop) => return Err(machine.failed(expr, *op, a, b, stop)),
            }
        }
        E::If {
            condition,
            then_branch,
            else_branch,
        } => {
            let branch = if run(condition, env, machine)? == 1 {
                then_branch
            } else {
                else_branch
            };
            run(branch, env, machine)?
        }
        E::Block { statements, tail } => {
            for statement in statements {
                if machine.prints && sites::printed(statement, env, machine)? {
                    continue;
                }
                match statement {
                    S::Let { binding, value, .. }
                    | S::Assign {
                        binding,
                        field: None,
                        value,
                        ..
                    } => {
                        let value = run(value, env, machine)?;
                        env.insert(binding.id.clone(), value);
                    }
                    S::CopyDiscard { value, .. } => {
                        run(value, env, machine)?;
                    }
                    _ => return Err(Stop::Fails),
                }
            }
            run(tail, env, machine)?
        }
        E::Call {
            callee,
            type_arguments,
            instance: None,
            args,
        } if type_arguments.is_empty() => {
            let mut values = Vec::new();
            for arg in args {
                values.push(run(arg, env, machine)?);
            }
            match values[..] {
                [value] if conversion(callee.as_str()) => fitting(Some(value))?,
                _ => call(callee.as_str(), &values, machine)?,
            }
        }
        _ => return Err(Stop::Fails),
    })
}

/// One call with its contract checks, in the order a run makes them.
fn call(callee: &str, args: &[i128], machine: &mut Machine) -> Result<i128, Stop> {
    let result = checked_call(callee, args, machine);
    if result.is_err() {
        machine.left(callee, args);
    }
    result
}

fn checked_call(callee: &str, args: &[i128], machine: &mut Machine) -> Result<i128, Stop> {
    let callees = machine.callees;
    let function = callees.get(callee).ok_or(Stop::Fails)?.function;
    if !judged(function) || function.params.len() != args.len() || machine.depth == CALLS {
        return Err(Stop::Fails);
    }
    let mut entry = BTreeMap::new();
    for (param, value) in function.params.iter().zip(args) {
        entry.insert(param.id.clone(), *value);
    }
    for (index, clause) in function.requires.iter().enumerate() {
        if run(clause, &mut entry.clone(), machine)? != 1 {
            let arguments: Vec<_> = function
                .params
                .iter()
                .zip(args)
                .map(|(param, value)| format!("{} = {}", param.name, written(&param.ty, *value)))
                .collect();
            return Err(Stop::Refused {
                callee: callee.to_owned(),
                clause: index,
                arguments: arguments.join(", "),
            });
        }
    }
    machine.depth += 1;
    let result = run(&function.body, &mut entry.clone(), machine);
    machine.depth -= 1;
    let result = result?;
    entry.insert(function.result_id.clone(), result);
    for clause in &function.ensures {
        if run(clause, &mut entry.clone(), machine)? != 1 {
            return Err(Stop::Fails);
        }
    }
    Ok(result)
}

/// Argument tuples of `function` from the ends of its parameter intervals and
/// -1, 0 and 1, each with its text.
fn tuples(
    function: &ResolvedFunction,
    entry: &Env,
) -> impl Iterator<Item = (BTreeMap<ValueId, i128>, String)> {
    let params: Vec<_> = function
        .params
        .iter()
        .map(|param| {
            let range = entry[&param.id];
            let mut values = vec![
                range.low,
                range.high,
                range.low + 1,
                range.high - 1,
                0,
                1,
                -1,
            ];
            values.retain(|value| range.has(*value));
            values.sort_unstable();
            values.dedup();
            (
                param.id.clone(),
                param.name.clone(),
                param.ty.clone(),
                values,
            )
        })
        .collect();
    let count = params
        .iter()
        .fold(1usize, |count, param| count.saturating_mul(param.3.len()));
    (0..count.min(WITNESSES)).map(move |mut at| {
        let mut env = BTreeMap::new();
        let mut shown = Vec::new();
        for (id, name, ty, values) in &params {
            let value = values[at % values.len()];
            at /= values.len();
            env.insert(id.clone(), value);
            shown.push(format!("{name} = {}", written(ty, value)));
        }
        (env, shown.join(", "))
    })
}

/// One run of `function` on arguments that meet its `requires`, or `None`
/// when they do not.
fn attempt(
    function: &ResolvedFunction,
    env: &BTreeMap<ValueId, i128>,
    callees: &Callees,
    left: &mut usize,
) -> Option<Result<i128, Stop>> {
    if *left == 0 {
        return None;
    }
    let mut machine = Machine {
        callees,
        steps: STEPS,
        depth: 0,
        fault: None,
        prints: false,
    };
    let admitted = function
        .requires
        .iter()
        .all(|clause| matches!(run(clause, &mut env.clone(), &mut machine), Ok(1)));
    // `ensures` reads the arguments as they were on entry, so the body gets a
    // copy.
    let result = admitted.then(|| run(&function.body, &mut env.clone(), &mut machine));
    *left = left.saturating_sub(STEPS - machine.steps);
    result
}

/// The result of a run on `env` that meets `requires` and makes `clause`
/// false.
fn violates(
    function: &ResolvedFunction,
    env: &BTreeMap<ValueId, i128>,
    clause: &ResolvedExpr,
    callees: &Callees,
    left: &mut usize,
) -> Option<i128> {
    let Some(Ok(result)) = attempt(function, env, callees, left) else {
        return None;
    };
    let mut env = env.clone();
    env.insert(function.result_id.clone(), result);
    let mut machine = Machine {
        callees,
        steps: STEPS,
        depth: 0,
        fault: None,
        prints: false,
    };
    matches!(run(clause, &mut env, &mut machine), Ok(0)).then_some(result)
}

/// The integer literals of `function` with their neighbours, where a
/// comparison with them changes, and -1, 0 and 1.
fn boundaries(function: &ResolvedFunction) -> BTreeSet<i128> {
    let mut found = BTreeSet::from([-1, 0, 1]);
    semaprax::hir::function_value::walk(function, |expr| {
        if let Some(value) = literal(&expr.kind) {
            if found.len() < BOUNDARIES {
                found.extend([value - 1, value, value + 1]);
            }
        }
    });
    found
}

/// Move each argument toward zero, to a value of `near`, while `still` holds.
fn shrink(
    function: &ResolvedFunction,
    entry: &Env,
    env: &mut BTreeMap<ValueId, i128>,
    near: &BTreeSet<i128>,
    mut still: impl FnMut(&BTreeMap<ValueId, i128>) -> bool,
) {
    // The positive one of two values of one magnitude comes first.
    let size = |value: i128| (value.unsigned_abs(), value < 0);
    let mut near: Vec<_> = near.iter().copied().collect();
    near.sort_unstable_by_key(|value| size(*value));
    // A second pass takes what a later argument made possible.
    for _ in 0..2 {
        for param in &function.params {
            let current = env[&param.id];
            let smaller = near
                .iter()
                .take_while(|value| size(**value) < size(current));
            for &value in smaller.filter(|value| entry[&param.id].has(**value)) {
                let mut next = env.clone();
                next.insert(param.id.clone(), value);
                if still(&next) {
                    *env = next;
                    break;
                }
            }
        }
    }
}

/// `name = value` for every parameter.
fn named(function: &ResolvedFunction, env: &BTreeMap<ValueId, i128>) -> String {
    let named: Vec<_> = function
        .params
        .iter()
        .filter_map(|param| {
            let value = env.get(&param.id)?;
            Some(format!("{} = {}", param.name, written(&param.ty, *value)))
        })
        .collect();
    named.join(", ")
}

/// Arguments that meet `requires` and make `clause` false, found by running
/// the function, then moved toward zero.
fn witness(
    function: &ResolvedFunction,
    entry: &Env,
    clause: &ResolvedExpr,
    callees: &Callees,
    left: &mut usize,
) -> Option<String> {
    for (mut env, _) in tuples(function, entry) {
        let Some(mut result) = violates(function, &env, clause, callees, left) else {
            continue;
        };
        shrink(function, entry, &mut env, &boundaries(function), |env| {
            let found = violates(function, env, clause, callees, left);
            result = found.unwrap_or(result);
            found.is_some()
        });
        let shown = named(function, &env);
        let result = written(&function.return_type, result);
        let call = call_of(function, &env);
        return Some(format!("{shown} gives result = {result}{call}"));
    }
    None
}

/// The value as a literal of its type.
fn written(ty: &T, value: i128) -> String {
    match ty {
        T::Bool => (value == 1).to_string(),
        T::I32 => format!("{value}i32"),
        T::U8 => format!("{value}u8"),
        T::Usize => format!("{value}usize"),
        _ => value.to_string(),
    }
}

/// The call with these arguments, to paste into a test.
fn call_of(function: &ResolvedFunction, env: &BTreeMap<ValueId, i128>) -> String {
    let arguments: Option<Vec<_>> = function
        .params
        .iter()
        .map(|param| env.get(&param.id).map(|value| written(&param.ty, *value)))
        .collect();
    arguments.map_or_else(String::new, |arguments| {
        let arguments = arguments.join(", ");
        format!("; to reproduce, call `{}({arguments})`", function.name)
    })
}

/// The parameter intervals that `requires` leaves, `None` for a function
/// outside the class or when no value meets them.
fn entry(function: &ResolvedFunction) -> Option<Env> {
    if !judged(function) {
        return None;
    }
    let mut entry = Env::new();
    for param in &function.params {
        entry.insert(param.id.clone(), Range::of(&param.ty)?);
    }
    for clause in &function.requires {
        // A `requires` that no value meets proves nothing here.
        if !refine(clause, &mut entry, true) {
            return None;
        }
    }
    Some(entry)
}

type Place = (String, usize, usize);

fn place(path: &str, clause: &ResolvedExpr) -> Place {
    (path.to_owned(), clause.span.start, clause.span.end)
}

/// The names of the functions that `function` calls and that are known.
fn calls_of<'a>(function: &'a ResolvedFunction, callees: &Callees) -> BTreeSet<&'a str> {
    let mut found = BTreeSet::new();
    semaprax::hir::function_value::walk(function, |expr| {
        if let E::Call { callee, .. } = &expr.kind {
            if callees.contains_key(callee.as_str()) {
                found.insert(callee.as_str());
            }
        }
    });
    found
}

fn table<'a>(functions: &[(&'a str, &'a ResolvedFunction)]) -> Callees<'a> {
    functions
        .iter()
        .map(|&(path, function)| {
            let callee = Callee {
                path,
                function,
                proved: BTreeSet::new(),
            };
            (function.id.as_str(), callee)
        })
        .collect()
}

/// Callees before callers, each with whether it calls. A function that is
/// recursive, or calls one that is, never gets a turn.
fn callees_first<'a>(callees: &Callees<'a>) -> Vec<(&'a str, bool)> {
    let mut waiting: Vec<_> = callees
        .iter()
        .map(|(id, callee)| (*id, calls_of(callee.function, callees)))
        .collect();
    let mut order = Vec::new();
    let mut done = BTreeSet::new();
    loop {
        let before = order.len();
        waiting.retain(|(id, calls)| {
            let ready = calls.iter().all(|call| done.contains(call));
            if ready {
                order.push((*id, !calls.is_empty()));
                done.insert(*id);
            }
            !ready
        });
        if order.len() == before {
            return order;
        }
    }
}

/// The refutations of [`decide`] alone, for plain `check` and `lint`: each was
/// run, nothing is sampled and no path is walked. By clause place, with what
/// the run showed. Work is bounded by [`CHECK_STEPS`].
pub(super) fn refutations<'a>(
    functions: &[(&'a str, &'a ResolvedFunction)],
    listed: impl Fn(&str) -> bool,
) -> BTreeMap<(String, usize, usize), String> {
    let callees = table(functions);
    let mut left = CHECK_STEPS;
    let mut found = BTreeMap::new();
    for (id, calls) in callees_first(&callees) {
        let (path, function) = (callees[id].path, callees[id].function);
        if !listed(path) {
            continue;
        }
        for ((start, end), decision) in judge(function, &callees, &mut left) {
            if let Some(witness) = decision.witness {
                found.insert((path.to_owned(), start, end), witness);
            }
        }
        if !calls {
            continue;
        }
        for (place, decision) in refused(function, &callees, &mut left) {
            if let Some(witness) = decision.witness {
                found.entry(place).or_insert(witness);
            }
        }
    }
    found
}

/// The clauses that the bodies decide, of the functions for which `listed`
/// holds, and the callee `requires` that one of them violates. `functions` are
/// all functions of the Project with their source paths.
pub(super) fn decide<'a>(
    functions: &[(&'a str, &'a ResolvedFunction)],
    listed: impl Fn(&str) -> bool,
) -> Vec<(Place, ProjectDecidedClause)> {
    let mut callees = table(functions);
    let order = callees_first(&callees);
    let mut found = Vec::new();
    let mut left = usize::MAX;
    let mut work: BTreeMap<&str, u64> = BTreeMap::new();
    // Every site is guarded until a turn below says more (#3071).
    for callee in callees.values().filter(|callee| listed(callee.path)) {
        found.extend(sites::guarded(callee.path, callee.function));
    }
    let mut settled = BTreeSet::new();
    for (id, calls) in order {
        let (path, function) = (callees[id].path, callees[id].function);
        let mut decisions = judge(function, &callees, &mut left);
        // What the intervals leave open, or only conditionally, path by path.
        let file = work.entry(path).or_insert(paths::FILE_WORK);
        for at in paths::prove(function, &callees, file) {
            let decision = ProjectDecidedClause {
                reasoning: "body_paths",
                derivation: Vec::new(),
                witness: None,
                rests_on: Vec::new(),
            };
            match decisions.iter_mut().find(|(known, _)| *known == at) {
                Some((_, known)) if !known.rests_on.is_empty() => *known = decision,
                Some(_) => {}
                None => decisions.push((at, decision)),
            }
        }
        // What the loop invariants show says also that no operation stops.
        let reading = invariants::decide(function, &callees);
        for (at, decision) in reading.iter().flat_map(|reading| &reading.rows) {
            match decisions.iter_mut().find(|(known, _)| known == at) {
                Some((_, known)) if known.witness.is_none() && decision.rests_on.is_empty() => {
                    *known = decision.clone();
                }
                Some(_) => {}
                None => decisions.push((*at, decision.clone())),
            }
        }
        let proved = function.ensures.iter().enumerate().filter(|(_, clause)| {
            vacuous::proof(clause).is_some()
                || decisions.iter().any(|(at, decision)| {
                    *at == (clause.span.start, clause.span.end)
                        && decision.rests_on.is_empty()
                        && decision.witness.is_none()
                })
        });
        let proved: BTreeSet<usize> = proved.map(|(index, _)| index).collect();
        if let Some(callee) = callees.get_mut(id) {
            callee.proved = proved;
        }
        if !listed(path) {
            continue;
        }
        for ((start, end), decision) in decisions {
            found.push(((path.to_owned(), start, end), decision));
        }
        if calls {
            found.extend(refused(function, &callees, &mut left));
        }
        found.extend(sites::judge(
            path,
            function,
            &callees,
            &mut left,
            &mut settled,
        ));
        if let Some(reading) = reading.filter(|reading| reading.body) {
            found.extend(sites::shown(path, function, reading.ensures, &settled));
        }
    }
    found
}

/// The callee `requires` clauses that a run of `function` violates.
fn refused(
    function: &ResolvedFunction,
    callees: &Callees,
    left: &mut usize,
) -> Vec<(Place, ProjectDecidedClause)> {
    let mut found: BTreeMap<Place, ProjectDecidedClause> = BTreeMap::new();
    let Some(entry) = entry(function) else {
        return Vec::new();
    };
    for (mut env, _) in tuples(function, &entry) {
        let Some(Err(Stop::Refused {
            callee,
            clause,
            mut arguments,
        })) = attempt(function, &env, callees, left)
        else {
            continue;
        };
        let Some(callee_row) = callees.get(callee.as_str()) else {
            continue;
        };
        let Some(refused) = callee_row.function.requires.get(clause) else {
            continue;
        };
        let at = place(callee_row.path, refused);
        if found.contains_key(&at) {
            continue;
        }
        let mut near = boundaries(function);
        near.extend(boundaries(callee_row.function));
        shrink(function, &entry, &mut env, &near, |env| {
            match attempt(function, env, callees, left) {
                Some(Err(Stop::Refused {
                    callee: again,
                    clause: same,
                    arguments: given,
                })) if again == callee && same == clause => {
                    arguments = given;
                    true
                }
                _ => false,
            }
        });
        let shown = named(function, &env);
        let given = if shown.is_empty() {
            String::new()
        } else {
            format!(" with {shown}")
        };
        let call = call_of(function, &env);
        let caller = function.id.as_str();
        // A run stops before it goes into a loop.
        let witness = match loop_invariants::check(&callee) {
            Some(_) => format!("`{caller}`{given} makes this loop invariant false at entry{call}"),
            None => format!("`{caller}`{given} calls `{callee}` with {arguments}{call}"),
        };
        found.insert(
            at,
            ProjectDecidedClause {
                reasoning: "body_interval",
                derivation: Vec::new(),
                witness: Some(witness),
                rests_on: Vec::new(),
            },
        );
    }
    found.into_iter().collect()
}

/// The `ensures` clauses of `function` that its body decides, by the place of
/// the clause.
fn judge(
    function: &ResolvedFunction,
    callees: &Callees,
    left: &mut usize,
) -> Vec<((usize, usize), ProjectDecidedClause)> {
    // First with what is proved about the callees, then with all they promise.
    let mut found: Vec<((usize, usize), ProjectDecidedClause)> = Vec::new();
    for assume in [false, true] {
        for (at, decision) in pass(function, callees, assume, left).unwrap_or_default() {
            if found.iter().all(|(earlier, _)| *earlier != at) {
                found.push((at, decision));
            }
        }
    }
    found
}

fn pass(
    function: &ResolvedFunction,
    callees: &Callees,
    assume: bool,
    left: &mut usize,
) -> Option<Vec<((usize, usize), ProjectDecidedClause)>> {
    if function.ensures.is_empty() {
        return None;
    }
    let entry = entry(function)?;
    let mut summaries = Summaries {
        callees,
        assume,
        rests: BTreeSet::new(),
        sites: None,
    };
    let result = eval(&function.body, &mut entry.clone(), &mut summaries)?;
    let rests: Vec<String> = summaries.rests.iter().cloned().collect();
    // With no unproved clause, the first pass has said everything.
    if assume && rests.is_empty() {
        return None;
    }
    let mut at_end = entry.clone();
    at_end.insert(function.result_id.clone(), result);
    let mut names: BTreeMap<_, _> = function
        .params
        .iter()
        .map(|param| (param.id.clone(), (param.name.as_str(), &param.ty)))
        .collect();
    names.insert(
        function.result_id.clone(),
        ("result", &function.return_type),
    );

    let mut found = Vec::new();
    for clause in &function.ensures {
        let mut named = Vec::new();
        if !matches!(clause.kind, E::Binary { .. }) || !total(clause, &at_end, &mut named) {
            continue;
        }
        let value = eval(clause, &mut at_end.clone(), &mut summaries)?;
        let witness = if value == Range::point(0) {
            witness(function, &entry, clause, callees, left)
        } else {
            None
        };
        if value != Range::point(1) && witness.is_none() {
            continue;
        }
        let derivation = named
            .iter()
            .filter_map(|id| {
                let (name, _) = names.get(id)?;
                let range = at_end.get(id)?;
                Some(((*name).to_owned(), range.low, range.high))
            })
            .collect();
        // A refutation was run, so it rests on nothing.
        let rests_on = match witness {
            Some(_) => Vec::new(),
            None => rests.clone(),
        };
        let decision = ProjectDecidedClause {
            reasoning: if rests_on.is_empty() {
                "body_interval"
            } else {
                "body_interval_assuming_callees"
            },
            derivation,
            witness,
            rests_on,
        };
        found.push(((clause.span.start, clause.span.end), decision));
    }
    Some(found)
}
