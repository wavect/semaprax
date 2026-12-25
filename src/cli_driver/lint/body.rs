//! Decide `ensures` comparisons from the body of a function, for
//! `check --contract-verdict`.
//!
//! The class is small: `i64` and `bool` values, `let`, assignment, `if` and
//! the operators, with no call, loop, early exit or effect. Each named value
//! gets an interval. `requires` narrows the parameters, a branch narrows by
//! its condition, and an operation that could fail for some value of its
//! operands gives every value of its type, never a wrapped one. A clause is
//! proved when it holds for every value in the intervals, so it holds whenever
//! the body returns. A clause is refuted only after its function was run on
//! arguments that meet `requires` and make it false.
use semaprax::ast::{BinaryOp as B, UnaryOp};
use semaprax::hir::{
    ResolvedExpr, ResolvedExprKind as E, ResolvedFunction, ResolvedStatement as S,
    ResolvedType as T, ValueId,
};
use semaprax::project::ProjectDecidedClause;
use std::collections::BTreeMap;

const MIN: i128 = i64::MIN as i128;
const MAX: i128 = i64::MAX as i128;
/// Argument tuples tried to confirm one refutation.
const WITNESSES: usize = 256;

/// Both ends included; `false` is 0 and `true` is 1.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Range {
    low: i128,
    high: i128,
}

type Env = BTreeMap<ValueId, Range>;

impl Range {
    fn point(value: i128) -> Self {
        Self {
            low: value,
            high: value,
        }
    }

    /// Every value of the type, `None` for a type outside the class.
    fn of(ty: &T) -> Option<Self> {
        match ty {
            T::I64 => Some(Self {
                low: MIN,
                high: MAX,
            }),
            T::Bool => Some(Self { low: 0, high: 1 }),
            _ => None,
        }
    }

    /// An exact interval, or every `i64` when some value does not fit.
    fn fit(low: i128, high: i128) -> Self {
        if low < MIN || high > MAX {
            Self {
                low: MIN,
                high: MAX,
            }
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

fn corners(values: [i128; 4]) -> Range {
    let [a, b, c, d] = values;
    Range::fit(a.min(b).min(c).min(d), a.max(b).max(c).max(d))
}

/// The values of `left op right` over two intervals.
fn apply(op: B, left: Range, right: Range) -> Range {
    let (a, b, c, d) = (left.low, left.high, right.low, right.high);
    let truth = |always: bool, never: bool| Range {
        low: i128::from(always),
        high: i128::from(!never),
    };
    let every = Range {
        low: MIN,
        high: MAX,
    };
    // Division by zero, and the one quotient that does not fit, fail.
    let fails = right.has(0) || (left.has(MIN) && right.has(-1));
    match op {
        B::Add => Range::fit(a + c, b + d),
        B::Sub => Range::fit(a - d, b - c),
        B::Mul => corners([a * c, a * d, b * c, b * d]),
        B::Div | B::Rem if fails => every,
        // The divisor keeps its sign, so the quotient is monotone in both.
        B::Div => corners([a / c, a / d, b / c, b / d]),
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

fn negate(value: Range) -> Range {
    Range::fit(-value.high, -value.low)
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
fn eval(expr: &ResolvedExpr, env: &mut Env) -> Option<Range> {
    let every = Range::of(&expr.ty)?;
    Some(match &expr.kind {
        E::Int(value) => Range::point(i128::from(*value)),
        E::Bool(value) => Range::point(i128::from(*value)),
        E::Place(place) if place.projections.is_empty() => *env.get(&place.root)?,
        E::Unary { op, value } => {
            let value = eval(value, env)?;
            match op {
                UnaryOp::Neg => negate(value),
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
            let first = eval(left, env)?;
            if first == Range::point(short) {
                return Some(first);
            }
            let mut after = env.clone();
            if !refine(left, &mut after, short == 0) {
                return Some(Range::point(short));
            }
            let second = eval(right, &mut after)?;
            if first.has(short) {
                *env = join(after, env);
                Range::point(short).join(second)
            } else {
                *env = after;
                second
            }
        }
        E::Binary { op, left, right } => {
            let left = eval(left, env)?;
            let right = eval(right, env)?;
            apply(*op, left, right).meet(every)?
        }
        E::If {
            condition,
            then_branch,
            else_branch,
        } => {
            let test = eval(condition, env)?;
            let mut taken: Option<(Range, Env)> = None;
            for (wanted, branch) in [(true, then_branch), (false, else_branch)] {
                if !test.has(i128::from(wanted)) {
                    continue;
                }
                let mut inner = env.clone();
                if !refine(condition, &mut inner, wanted) {
                    continue;
                }
                let value = eval(branch, &mut inner)?;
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
                        let value = eval(value, env)?;
                        env.insert(binding.id.clone(), value);
                    }
                    S::CopyDiscard { value, .. } => {
                        eval(value, env)?;
                    }
                    _ => return None,
                }
            }
            eval(tail, env)?
        }
        _ => return None,
    })
}

/// Nothing inside assigns, so a name has one value throughout.
fn plain(expr: &ResolvedExpr) -> bool {
    match &expr.kind {
        E::Int(_) | E::Bool(_) | E::Place(_) => true,
        E::Unary { value, .. } => plain(value),
        E::Binary { left, right, .. } => plain(left) && plain(right),
        _ => false,
    }
}

/// A written value or a name, with the name when it is one.
fn operand(expr: &ResolvedExpr, env: &Env) -> Option<(Range, Option<ValueId>)> {
    match &expr.kind {
        E::Int(value) => Some((Range::point(i128::from(*value)), None)),
        E::Bool(value) => Some((Range::point(i128::from(*value)), None)),
        E::Unary {
            op: UnaryOp::Neg,
            value,
        } => match value.kind {
            E::Int(value) if value != i64::MIN => Some((Range::point(-i128::from(value)), None)),
            _ => None,
        },
        E::Place(place) if place.projections.is_empty() => {
            Some((*env.get(&place.root)?, Some(place.root.clone())))
        }
        _ => None,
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
    if apply(op, a, b) == Range::point(0) {
        return false;
    }
    let below = |limit: i128| Range {
        low: MIN,
        high: limit,
    };
    let above = |limit: i128| Range {
        low: limit,
        high: MAX,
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

/// The value of one run, `None` where it fails or leaves the class.
fn run(expr: &ResolvedExpr, env: &mut BTreeMap<ValueId, i128>) -> Option<i128> {
    Range::of(&expr.ty)?;
    Some(match &expr.kind {
        E::Int(value) => i128::from(*value),
        E::Bool(value) => i128::from(*value),
        E::Place(place) if place.projections.is_empty() => *env.get(&place.root)?,
        E::Unary { op, value } => {
            let value = run(value, env)?;
            match op {
                UnaryOp::Neg => i128::from(i64::try_from(value).ok()?.checked_neg()?),
                UnaryOp::Not => 1 - value,
            }
        }
        E::Binary { op, left, right } => {
            let a = run(left, env)?;
            match op {
                B::And if a == 0 => return Some(0),
                B::Or if a == 1 => return Some(1),
                B::And | B::Or => return run(right, env),
                _ => {}
            }
            let b = run(right, env)?;
            let pair = || Some((i64::try_from(a).ok()?, i64::try_from(b).ok()?));
            match op {
                B::Add => i128::from(pair().and_then(|(a, b)| a.checked_add(b))?),
                B::Sub => i128::from(pair().and_then(|(a, b)| a.checked_sub(b))?),
                B::Mul => i128::from(pair().and_then(|(a, b)| a.checked_mul(b))?),
                B::Div => i128::from(pair().and_then(|(a, b)| a.checked_div(b))?),
                B::Rem => i128::from(pair().and_then(|(a, b)| a.checked_rem(b))?),
                B::Eq => i128::from(a == b),
                B::Ne => i128::from(a != b),
                B::Lt => i128::from(a < b),
                B::Le => i128::from(a <= b),
                B::Gt => i128::from(a > b),
                B::Ge => i128::from(a >= b),
                B::And | B::Or => return None,
            }
        }
        E::If {
            condition,
            then_branch,
            else_branch,
        } => {
            let branch = if run(condition, env)? == 1 {
                then_branch
            } else {
                else_branch
            };
            run(branch, env)?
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
                        let value = run(value, env)?;
                        env.insert(binding.id.clone(), value);
                    }
                    S::CopyDiscard { value, .. } => {
                        run(value, env)?;
                    }
                    _ => return None,
                }
            }
            run(tail, env)?
        }
        _ => return None,
    })
}

/// Arguments that meet `requires` and make `clause` false, found by running
/// the function on the ends of the parameter intervals and on -1, 0 and 1.
fn witness(function: &ResolvedFunction, entry: &Env, clause: &ResolvedExpr) -> Option<String> {
    let choices: Vec<Vec<i128>> = function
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
            values
        })
        .collect();
    let tuples = choices
        .iter()
        .fold(1usize, |count, values| count.saturating_mul(values.len()));
    for mut at in 0..tuples.min(WITNESSES) {
        let mut env = BTreeMap::new();
        let mut shown = Vec::new();
        for (param, values) in function.params.iter().zip(&choices) {
            let value = values[at % values.len()];
            at /= values.len();
            env.insert(param.id.clone(), value);
            shown.push(format!("{} = {}", param.name, written(&param.ty, value)));
        }
        let admitted = function
            .requires
            .iter()
            .all(|clause| run(clause, &mut env.clone()) == Some(1));
        if !admitted {
            continue;
        }
        // `ensures` reads the arguments as they were on entry.
        let Some(result) = run(&function.body, &mut env.clone()) else {
            continue;
        };
        env.insert(function.result_id.clone(), result);
        if run(clause, &mut env) == Some(0) {
            let result = written(&function.return_type, result);
            return Some(format!("{} gives result = {result}", shown.join(", ")));
        }
    }
    None
}

fn written(ty: &T, value: i128) -> String {
    match ty {
        T::Bool => (value == 1).to_string(),
        _ => value.to_string(),
    }
}

/// The `ensures` clauses of `function` that its body decides, by the place of
/// the clause.
pub(super) fn decide(function: &ResolvedFunction) -> Vec<((usize, usize), ProjectDecidedClause)> {
    decided(function).unwrap_or_default()
}

fn decided(function: &ResolvedFunction) -> Option<Vec<((usize, usize), ProjectDecidedClause)>> {
    if !function.effects.is_empty() || function.yields.is_some() || function.ensures.is_empty() {
        return None;
    }
    Range::of(&function.return_type)?;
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
    let result = eval(&function.body, &mut entry.clone())?;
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
        let E::Binary { op, left, right } = &clause.kind else {
            continue;
        };
        if matches!(op, B::And | B::Or) {
            continue;
        }
        let (Some((a, first)), Some((b, second))) =
            (operand(left, &at_end), operand(right, &at_end))
        else {
            continue;
        };
        let value = apply(*op, a, b);
        let witness = if value == Range::point(0) {
            witness(function, &entry, clause)
        } else {
            None
        };
        if value != Range::point(1) && witness.is_none() {
            continue;
        }
        let mut derivation = Vec::new();
        for (name, range) in [(first, a), (second, b)] {
            let Some((name, _)) = name.and_then(|name| names.get(&name)) else {
                continue;
            };
            let low = i64::try_from(range.low).ok()?;
            let high = i64::try_from(range.high).ok()?;
            derivation.push(((*name).to_owned(), low, high));
        }
        let decision = ProjectDecidedClause {
            reasoning: "body_interval",
            derivation,
            witness,
        };
        found.push(((clause.span.start, clause.span.end), decision));
    }
    Some(found)
}
