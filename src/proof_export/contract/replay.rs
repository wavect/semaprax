//! The obligations of one function under `linear-paths.v1`, and the check of a
//! combination against one of them. Nothing here searches: paths are walked in
//! source order, and a combination is added up.
//!
//! Arithmetic stops instead of wrapping, so on a path that goes on, `+`, `-`
//! and multiplication by a constant have their mathematical values, and those
//! values lie in the type of the result.
//!
//! A call of a function with scalar arguments by value returns any value of
//! its type that meets the callee's `requires` and `ensures`, which the callee
//! checks before it returns. Each clause used this way is a premise: it is
//! listed and never taken as shown.
//!
//! A loop is read only through the head that the certificate lists for it, see
//! [`loops`].

mod loops;

use std::collections::{BTreeMap, BTreeSet};

pub(super) use loops::{Fact, Head, Heads, Kept, Seen};

use crate::ast::{BinaryOp, UnaryOp};
use crate::hir::{
    LoopLatchKind, OwnershipMode, PatternValue, ResolvedExpr, ResolvedExprKind as E,
    ResolvedFunction, ResolvedMatchArm, ResolvedMatchPattern as P, ResolvedStatement,
    ResolvedType as T, ValueId,
};

/// Past this many paths the function is outside the rule.
const PATHS: usize = 256;

/// `constant + sum of coefficient * variable`; a fact means it is at most 0.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(super) struct Linear {
    pub(super) terms: BTreeMap<u32, i128>,
    pub(super) constant: i128,
}

impl Linear {
    pub(super) fn constant(constant: i128) -> Self {
        let terms = BTreeMap::new();
        Self { terms, constant }
    }

    fn variable(variable: u32) -> Self {
        let terms = BTreeMap::from([(variable, 1)]);
        Self { terms, constant: 0 }
    }

    /// `self + scale * other`, or nothing on overflow.
    pub(super) fn add(&self, other: &Self, scale: i128) -> Option<Self> {
        let mut sum = self.clone();
        sum.constant = sum
            .constant
            .checked_add(other.constant.checked_mul(scale)?)?;
        for (&variable, &coefficient) in &other.terms {
            let entry = sum.terms.entry(variable).or_insert(0);
            *entry = entry.checked_add(coefficient.checked_mul(scale)?)?;
            if *entry == 0 {
                sum.terms.remove(&variable);
            }
        }
        Some(sum)
    }

    fn plus(&self, constant: i128) -> Option<Self> {
        self.add(&Self::constant(constant), 1)
    }
}

/// The functions whose contracts a call may use, by stable id.
pub(super) type Callees<'a> = BTreeMap<&'a str, &'a ResolvedFunction>;

/// One callee clause taken as true: `(function, "requires" or "ensures", clause)`.
pub(super) type Premise = (String, &'static str, usize);

/// Show `goal <= 0` from `facts`; a goal of 1 says no run reaches the path.
#[derive(Clone)]
pub(super) struct Obligation {
    pub(super) facts: Vec<Linear>,
    pub(super) goal: Linear,
}

/// Whether `sum of multiplier * fact - goal_multiplier * goal` is a constant
/// `k` with `k + goal_multiplier >= 1`. Then `goal <= 0` wherever the facts
/// hold: at 0 the facts contradict themselves, and otherwise
/// `goal <= -k / goal_multiplier < 1`.
pub(super) fn holds(obligation: &Obligation, facts: &[(usize, u64)], goal_multiplier: u64) -> bool {
    let check = || {
        let mut sum = Linear::default().add(&obligation.goal, -i128::from(goal_multiplier))?;
        for &(index, multiplier) in facts {
            sum = sum.add(obligation.facts.get(index)?, i128::from(multiplier))?;
        }
        let total = sum.constant.checked_add(i128::from(goal_multiplier))?;
        Some(sum.terms.is_empty() && total >= 1)
    };
    check() == Some(true)
}

#[derive(Clone, Eq, PartialEq)]
enum Value {
    Int(Linear),
    Bool(bool),
}

#[derive(Clone, Default)]
struct Path {
    env: BTreeMap<ValueId, Value>,
    /// The arguments as they were on entry, which `ensures` reads.
    entry: BTreeMap<ValueId, Value>,
    facts: Vec<Linear>,
}

fn range(ty: &T) -> Option<(i128, i128)> {
    Some(match ty {
        T::I64 => (i64::MIN.into(), i64::MAX.into()),
        T::I32 => (i32::MIN.into(), i32::MAX.into()),
        T::U8 => (0, u8::MAX.into()),
        T::Usize => (0, u64::MAX.into()),
        T::Char => (0, 0x10_ffff),
        _ => return None,
    })
}

/// The checked conversions between the integer types; each keeps the value or
/// stops.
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

#[derive(Default)]
struct Walk<'a> {
    callees: Option<&'a Callees<'a>>,
    /// Set while a callee clause is read, whose own calls use no premises.
    premise: bool,
    assumed: BTreeSet<Premise>,
    /// The first construct met that the rule does not read.
    outside: Option<&'static str>,
    variables: u32,
    /// Set while an `ensures` is read: its arithmetic must be shown to stay in
    /// range, where elsewhere a run that leaves the range has stopped.
    checking: bool,
    obligations: Vec<Obligation>,
    heads: Heads,
    /// The types of the assigned variables.
    types: BTreeMap<ValueId, T>,
    seen: BTreeMap<String, Seen>,
    kept: Vec<Kept>,
    /// `(loop, variable)` for each variable that a pass changed unlisted.
    unstable: BTreeSet<(String, String)>,
}

type Ends = Option<Vec<(Path, Value)>>;

impl<'a> Walk<'a> {
    fn unread<R>(&mut self, why: &'static str) -> Option<R> {
        self.outside.get_or_insert(why);
        None
    }

    fn opaque(&mut self, path: &mut Path, ty: &T) -> Option<Value> {
        let (low, high) = range(ty)?;
        let value = Linear::variable(self.variables);
        self.variables += 1;
        path.facts.push(Linear::constant(low).add(&value, -1)?);
        path.facts.push(value.plus(-high)?);
        Some(Value::Int(value))
    }

    fn within(&mut self, mut path: Path, ty: &T, value: Linear) -> Ends {
        let (low, high) = range(ty)?;
        for bound in [Linear::constant(low).add(&value, -1)?, value.plus(-high)?] {
            if self.checking {
                self.obligations.push(Obligation {
                    facts: path.facts.clone(),
                    goal: bound.clone(),
                });
            }
            path.facts.push(bound);
        }
        Some(vec![(path, Value::Int(value))])
    }

    /// Evaluate `first`, then `then` on every path it leaves.
    fn bind(
        &mut self,
        path: Path,
        first: &ResolvedExpr,
        mut then: impl FnMut(&mut Self, Path, Value) -> Ends,
    ) -> Ends {
        let mut ends = Vec::new();
        for (path, value) in self.eval(path, first)? {
            ends.extend(then(self, path, value)?);
            if ends.len() > PATHS {
                return self.unread("more than 256 paths");
            }
        }
        Some(ends)
    }

    /// The two cases of a comparison, each under the fact that selects it.
    fn compare(path: Path, op: BinaryOp, left: &Linear, right: &Linear) -> Ends {
        use BinaryOp::{Eq, Ge, Gt, Le, Lt, Ne};
        let under = left.add(right, -1)?; // left - right
        let over = right.add(left, -1)?; // right - left
        let (below, above) = (under.plus(1)?, over.plus(1)?); // strict
        let (holding, failing) = match op {
            Lt => (vec![vec![below]], vec![vec![over]]),
            Le => (vec![vec![under]], vec![vec![above]]),
            Gt => (vec![vec![above]], vec![vec![under]]),
            Ge => (vec![vec![over]], vec![vec![below]]),
            Eq => (vec![vec![under, over]], vec![vec![below], vec![above]]),
            Ne => (vec![vec![below], vec![above]], vec![vec![under, over]]),
            _ => return None,
        };
        let cases = [(holding, true), (failing, false)];
        Some(
            cases
                .into_iter()
                .flat_map(|(cases, truth)| cases.into_iter().map(move |facts| (facts, truth)))
                .map(|(facts, truth)| {
                    let mut path = path.clone();
                    path.facts.extend(facts);
                    (path, Value::Bool(truth))
                })
                .collect(),
        )
    }

    fn binary(
        &mut self,
        path: Path,
        op: BinaryOp,
        left: &ResolvedExpr,
        right: &ResolvedExpr,
        ty: &T,
    ) -> Ends {
        use BinaryOp::{Add, And, Div, Mul, Or, Rem, Sub};
        self.bind(path, left, |walk, path, first| {
            if let (And | Or, Value::Bool(truth)) = (op, &first) {
                // `false &&` and `true ||` do not evaluate the right side.
                if *truth == (op == Or) {
                    return Some(vec![(path, first)]);
                }
                return walk.eval(path, right);
            }
            walk.bind(path, right, |walk, mut path, second| {
                match (&first, &second) {
                    (Value::Int(a), Value::Int(b)) => match op {
                        Add => walk.within(path, ty, a.add(b, 1)?),
                        Sub => walk.within(path, ty, a.add(b, -1)?),
                        Mul if a.terms.is_empty() => {
                            walk.within(path, ty, Linear::default().add(b, a.constant)?)
                        }
                        Mul if b.terms.is_empty() => {
                            walk.within(path, ty, Linear::default().add(a, b.constant)?)
                        }
                        // An unread result; in an `ensures` it could stop.
                        Mul | Div | Rem if !walk.checking => {
                            let value = walk.opaque(&mut path, ty)?;
                            Some(vec![(path, value)])
                        }
                        Mul | Div | Rem => walk.unread("a product or division in a clause"),
                        _ => Self::compare(path, op, a, b),
                    },
                    (Value::Bool(a), Value::Bool(b)) => {
                        let truth = match op {
                            BinaryOp::Eq => a == b,
                            BinaryOp::Ne => a != b,
                            _ => return None,
                        };
                        Some(vec![(path, Value::Bool(truth))])
                    }
                    _ => None,
                }
            })
        })
    }

    /// Evaluate each of `exprs` in order, keeping their values.
    fn all(&mut self, path: Path, exprs: &[ResolvedExpr]) -> Option<Vec<(Path, Vec<Value>)>> {
        let mut open = vec![(path, Vec::new())];
        for expr in exprs {
            let mut next = Vec::new();
            for (path, values) in open {
                for (path, value) in self.eval(path, expr)? {
                    let mut values = values.clone();
                    values.push(value);
                    next.push((path, values));
                }
                if next.len() > PATHS {
                    return self.unread("more than 256 paths");
                }
            }
            open = next;
        }
        Some(open)
    }

    /// Take what the callee's contract says about `args` and each result.
    fn contract(
        &mut self,
        callee: &'a ResolvedFunction,
        args: &[Value],
        returned: Vec<(Path, Value)>,
    ) -> Ends {
        let requires = callee.requires.iter().enumerate();
        let clauses: Vec<_> = requires
            .map(|(index, clause)| ("requires", index, clause))
            .chain(
                callee
                    .ensures
                    .iter()
                    .enumerate()
                    .map(|(index, clause)| ("ensures", index, clause)),
            )
            .collect();
        let mut ends = Vec::new();
        for (mut path, result) in returned {
            let caller = std::mem::take(&mut path.env);
            for (param, value) in callee.params.iter().zip(args) {
                path.env.insert(param.id.clone(), value.clone());
            }
            path.env.insert(callee.result_id.clone(), result.clone());
            let mut paths = vec![path];
            for &(phase, index, clause) in &clauses {
                self.premise = true;
                let assumed = assume(self, paths, clause);
                self.premise = false;
                let (next, read) = assumed?;
                if read {
                    let premise = (callee.id.as_str().to_owned(), phase, index);
                    self.assumed.insert(premise);
                }
                paths = next;
            }
            for mut path in paths {
                path.env = caller.clone();
                ends.push((path, result.clone()));
            }
            if ends.len() > PATHS {
                return self.unread("more than 256 paths");
            }
        }
        Some(ends)
    }

    fn call(&mut self, path: Path, callee: &str, args: &[ResolvedExpr], ty: &T) -> Ends {
        // Scalars by value: the call changes nothing here.
        for arg in args {
            let scalar = matches!(arg.ty, T::Bool) || range(&arg.ty).is_some();
            if !scalar || arg.ownership != OwnershipMode::Value {
                return self.unread("a call with a vector, byte or other non-scalar argument");
            }
        }
        if !matches!(ty, T::Bool) && range(ty).is_none() {
            return self.unread("a call whose result is not an integer, bool or char");
        }
        let known = self.callees.filter(|_| !self.premise).and_then(|callees| {
            callees.get(callee).copied().filter(|function| {
                function.effects.is_empty()
                    && function.yields.is_none()
                    && function.params.len() == args.len()
            })
        });
        let mut ends = Vec::new();
        for (mut path, values) in self.all(path, args)? {
            let returned = if matches!(ty, T::Bool) {
                vec![
                    (path.clone(), Value::Bool(true)),
                    (path, Value::Bool(false)),
                ]
            } else {
                let value = self.opaque(&mut path, ty)?;
                vec![(path, value)]
            };
            ends.extend(match known {
                Some(function) => self.contract(function, &values, returned)?,
                None => returned,
            });
            if ends.len() > PATHS {
                return self.unread("more than 256 paths");
            }
        }
        Some(ends)
    }

    /// The paths on which `value` has the shape of `pattern`, with its binding,
    /// and those on which it has not.
    fn matched(
        &mut self,
        mut path: Path,
        value: &Value,
        pattern: &P,
    ) -> Option<(Vec<Path>, Vec<Path>)> {
        match pattern {
            P::Wildcard => Some((vec![path], Vec::new())),
            P::Binding(binding) => {
                path.env.insert(binding.id.clone(), value.clone());
                Some((vec![path], Vec::new()))
            }
            P::Literal(literal) => {
                let number: i128 = match *literal {
                    PatternValue::Int(value) => value.into(),
                    PatternValue::Int32(value) => value.into(),
                    PatternValue::Uint8(value) => value.into(),
                    PatternValue::Usize(value) => value.into(),
                    PatternValue::Char(value) => value.into(),
                    PatternValue::Bool(wanted) => {
                        return match value {
                            Value::Bool(truth) if *truth == wanted => {
                                Some((vec![path], Vec::new()))
                            }
                            Value::Bool(_) => Some((Vec::new(), vec![path])),
                            Value::Int(_) => None,
                        };
                    }
                };
                let Value::Int(value) = value else {
                    return None;
                };
                let literal = Linear::constant(number);
                let (mut hit, mut missed) = (Vec::new(), Vec::new());
                for (path, truth) in Self::compare(path, BinaryOp::Eq, value, &literal)? {
                    match truth {
                        Value::Bool(true) => hit.push(path),
                        _ => missed.push(path),
                    }
                }
                Some((hit, missed))
            }
            P::Or(alternatives) => {
                let mut hit = Vec::new();
                let mut open = vec![path];
                for alternative in alternatives {
                    let mut rest = Vec::new();
                    for path in open {
                        let (taken, missed) = self.matched(path, value, alternative)?;
                        hit.extend(taken);
                        rest.extend(missed);
                    }
                    if hit.len() > PATHS || rest.len() > PATHS {
                        return self.unread("more than 256 paths");
                    }
                    open = rest;
                }
                Some((hit, open))
            }
            P::Variant { .. } | P::Record { .. } => self.unread("a match over a variant or record"),
        }
    }

    /// The arms in order, each taking the paths on which its pattern and guard
    /// hold. The checker makes a match exhaustive, so no path is left over.
    fn arms(&mut self, path: Path, scrutinee: &ResolvedExpr, arms: &[ResolvedMatchArm]) -> Ends {
        let mut ends = Vec::new();
        for (path, value) in self.eval(path, scrutinee)? {
            let mut open = vec![path];
            for arm in arms {
                let mut rest = Vec::new();
                for path in open {
                    let (hit, missed) = self.matched(path, &value, &arm.pattern)?;
                    rest.extend(missed);
                    for path in hit {
                        let Some(guard) = &arm.guard else {
                            ends.extend(self.eval(path, &arm.value)?);
                            continue;
                        };
                        for (path, truth) in self.eval(path, guard)? {
                            match truth {
                                Value::Bool(true) => ends.extend(self.eval(path, &arm.value)?),
                                Value::Bool(false) => rest.push(path),
                                Value::Int(_) => return None,
                            }
                        }
                    }
                    if rest.len() > PATHS || ends.len() > PATHS {
                        return self.unread("more than 256 paths");
                    }
                }
                open = rest;
            }
        }
        Some(ends)
    }

    /// Every way `expr` can return, or nothing when it is outside the rule.
    fn eval(&mut self, path: Path, expr: &ResolvedExpr) -> Ends {
        let literal =
            |path: Path, value: i128| Some(vec![(path, Value::Int(Linear::constant(value)))]);
        match &expr.kind {
            E::Int(value) => literal(path, (*value).into()),
            E::Int32(value) => literal(path, (*value).into()),
            E::Uint8(value) => literal(path, (*value).into()),
            E::Usize(value) => literal(path, (*value).into()),
            E::Char(value) => literal(path, (*value).into()),
            E::Bool(value) => Some(vec![(path, Value::Bool(*value))]),
            E::Place(place) if place.projections.is_empty() => {
                match path.env.get(&place.root).cloned() {
                    Some(value) => Some(vec![(path, value)]),
                    None => self.unread("a value that is not an integer, bool or char"),
                }
            }
            E::Place(_) => self.unread("a field"),
            E::Unary { op, value } => {
                self.bind(path, value, |walk, path, value| match (op, value) {
                    (UnaryOp::Not, Value::Bool(truth)) => Some(vec![(path, Value::Bool(!truth))]),
                    (UnaryOp::Neg, Value::Int(value)) => {
                        walk.within(path, &expr.ty, Linear::default().add(&value, -1)?)
                    }
                    _ => None,
                })
            }
            E::Binary { op, left, right } => self.binary(path, *op, left, right, &expr.ty),
            E::If {
                condition,
                then_branch,
                else_branch,
            } => self.bind(path, condition, |walk, path, value| match value {
                Value::Bool(true) => walk.eval(path, then_branch),
                Value::Bool(false) => walk.eval(path, else_branch),
                Value::Int(_) => None,
            }),
            E::Match {
                scrutinee, arms, ..
            } => self.arms(path, scrutinee, arms),
            E::Block { statements, tail } => {
                let mut open = vec![path];
                for statement in statements {
                    let (binding, value) = match statement {
                        ResolvedStatement::While {
                            condition, body, ..
                        }
                        | ResolvedStatement::LexicalWhile {
                            condition,
                            body,
                            latch: LoopLatchKind::Condition,
                            ..
                        } => {
                            open = self.turn(open, condition, body)?;
                            continue;
                        }
                        ResolvedStatement::Let { binding, value, .. }
                        | ResolvedStatement::Assign {
                            binding,
                            field: None,
                            value,
                            ..
                        } => (Some(binding), value),
                        ResolvedStatement::CopyDiscard { value, .. } => (None, value),
                        ResolvedStatement::LexicalWhile { .. } => {
                            return self.unread("a loop over a collection")
                        }
                        _ => return self.unread("a field assignment or unsafe block"),
                    };
                    if let Some(binding) = binding {
                        self.types.insert(binding.id.clone(), binding.ty.clone());
                    }
                    let mut next = Vec::new();
                    for path in open {
                        for (mut path, value) in self.eval(path, value)? {
                            if let Some(binding) = binding {
                                path.env.insert(binding.id.clone(), value);
                            }
                            next.push(path);
                        }
                        if next.len() > PATHS {
                            return self.unread("more than 256 paths");
                        }
                    }
                    open = next;
                }
                let mut ends = Vec::new();
                for path in open {
                    ends.extend(self.eval(path, tail)?);
                    if ends.len() > PATHS {
                        return self.unread("more than 256 paths");
                    }
                }
                Some(ends)
            }
            E::Call {
                callee,
                type_arguments,
                instance: None,
                args,
            } if type_arguments.is_empty() => match &args[..] {
                [value] if conversion(callee.as_str()) => {
                    self.bind(path, value, |walk, path, value| match value {
                        Value::Int(value) => walk.within(path, &expr.ty, value),
                        Value::Bool(_) => None,
                    })
                }
                _ if self.checking => self.unread("a call in a clause"),
                _ => self.call(path, callee.as_str(), args, &expr.ty),
            },
            E::LexicalExit { .. } => self.unread("break, continue or return"),
            E::ConstructRecord { .. } | E::ConstructVariant { .. } => {
                self.unread("a record or variant value")
            }
            _ => self.unread("a construct that the rule does not read"),
        }
    }
}

/// The paths on which `clause` is true, and whether the rule read it. A clause
/// that it does not read says nothing, which leaves the paths as they are.
fn assume(
    walk: &mut Walk<'_>,
    paths: Vec<Path>,
    clause: &ResolvedExpr,
) -> Option<(Vec<Path>, bool)> {
    let checking = std::mem::replace(&mut walk.checking, false);
    let outside = walk.outside;
    let mut next = Vec::new();
    let mut read = true;
    for path in &paths {
        let Some(ends) = walk.eval(path.clone(), clause) else {
            read = false;
            break;
        };
        next.extend(
            ends.into_iter()
                .filter_map(|(path, truth)| matches!(truth, Value::Bool(true)).then_some(path)),
        );
        if next.len() > PATHS {
            return walk.unread("more than 256 paths");
        }
    }
    walk.checking = checking;
    // An unread assumption only forgets, so it is no reason to give.
    walk.outside = outside;
    Some((if read { next } else { paths }, read))
}

/// What must be shown for `clause` to be true on every one of `paths`.
fn show(walk: &mut Walk<'_>, paths: Vec<Path>, clause: &ResolvedExpr) -> Option<Vec<Obligation>> {
    walk.checking = true;
    walk.obligations.clear();
    for path in paths {
        for (path, truth) in walk.eval(path, clause)? {
            match truth {
                Value::Bool(true) => {}
                Value::Bool(false) => walk.obligations.push(Obligation {
                    facts: path.facts,
                    goal: Linear::constant(1),
                }),
                Value::Int(_) => return None,
            }
        }
    }
    Some(std::mem::take(&mut walk.obligations))
}

/// What one function's `ensures` need: the facts of its loop heads, per clause
/// its own obligations or why the rule has none, and the callee clauses that the
/// walk took as true.
pub(super) struct Function {
    pub(super) kept: Vec<Kept>,
    pub(super) clauses: Vec<Result<Vec<Obligation>, &'static str>>,
    pub(super) assumed: Vec<Premise>,
    pub(super) seen: BTreeMap<String, Seen>,
    pub(super) unstable: BTreeSet<(String, String)>,
    /// The heads given could not be used, so a certificate listing them fails.
    pub(super) refused: bool,
}

/// The obligations of each `ensures` of `function`, in order, with the loop
/// heads `heads`. A body that the rule does not read is left out altogether:
/// the clause must then hold for every result.
pub(super) fn obligations<'a>(
    function: &'a ResolvedFunction,
    callees: &'a Callees<'a>,
    heads: &Heads,
) -> Function {
    let mut walk = Walk {
        callees: Some(callees),
        heads: heads.clone(),
        ..Walk::default()
    };
    let mut returned = returns(&mut walk, function);
    let unused = heads.keys().any(|site| !walk.seen.contains_key(site));
    if returned.is_some() && !walk.unstable.is_empty() {
        returned = walk.unread("a loop head that one pass does not keep");
    }
    let refused = !heads.is_empty() && (returned.is_none() || unused);
    let (paths, body) = match returned {
        Some(returns) => {
            let paths = returns
                .into_iter()
                .map(|(mut path, result)| {
                    // `ensures` reads the arguments as they were on entry.
                    path.env = path.entry.clone();
                    path.env.insert(function.result_id.clone(), result);
                    path
                })
                .collect();
            (Some(paths), None)
        }
        None => {
            let body = walk
                .outside
                .take()
                .unwrap_or("effects or a suspending body");
            walk.assumed.clear();
            walk.kept.clear();
            (any_result(&mut walk, function), Some(body))
        }
    };
    let clauses = function
        .ensures
        .iter()
        .map(|clause| {
            walk.outside = None;
            let shown = paths
                .clone()
                .and_then(|paths: Vec<Path>| show(&mut walk, paths, clause));
            shown.ok_or_else(|| {
                body.or(walk.outside)
                    .unwrap_or("a construct that the rule does not read")
            })
        })
        .collect();
    Function {
        kept: walk.kept,
        clauses,
        assumed: walk.assumed.into_iter().collect(),
        seen: walk.seen,
        unstable: walk.unstable,
        refused,
    }
}

/// Every argument that meets `requires`, with any result.
fn any_result(walk: &mut Walk<'_>, function: &ResolvedFunction) -> Option<Vec<Path>> {
    let mut paths = entries(walk, &[function])?;
    for clause in &function.requires {
        paths = assume(walk, paths, clause)?.0;
    }
    results(walk, paths, &[function])
}

/// Bind one value of the result type as the result of every one of `functions`.
fn results(
    walk: &mut Walk<'_>,
    paths: Vec<Path>,
    functions: &[&ResolvedFunction],
) -> Option<Vec<Path>> {
    let ty = &functions[0].return_type;
    let mut returned = Vec::new();
    for mut path in paths {
        let values = if matches!(ty, T::Bool) {
            [true, false]
                .map(|truth| (path.clone(), Value::Bool(truth)))
                .to_vec()
        } else if range(ty).is_some() {
            let value = walk.opaque(&mut path, ty)?;
            vec![(path, value)]
        } else {
            returned.push(path);
            continue;
        };
        for (mut path, value) in values {
            for function in functions {
                path.env.insert(function.result_id.clone(), value.clone());
            }
            returned.push(path);
        }
    }
    (returned.len() <= PATHS).then_some(returned)
}

/// One value of each parameter's type, bound to the parameters of every one of
/// `functions`, which have the same parameter types.
fn entries(walk: &mut Walk<'_>, functions: &[&ResolvedFunction]) -> Option<Vec<Path>> {
    let mut open = vec![Path::default()];
    for (index, param) in functions[0].params.iter().enumerate() {
        let mut next = Vec::new();
        for mut path in open {
            let values = if matches!(param.ty, T::Bool) {
                [true, false]
                    .map(|truth| (path.clone(), Value::Bool(truth)))
                    .to_vec()
            } else if range(&param.ty).is_some() {
                let value = walk.opaque(&mut path, &param.ty)?;
                vec![(path, value)]
            } else {
                // Unread, so any use of it leaves the rule.
                next.push(path);
                continue;
            };
            for (mut path, value) in values {
                for function in functions {
                    let id = function.params[index].id.clone();
                    path.env.insert(id, value.clone());
                }
                next.push(path);
            }
        }
        if next.len() > PATHS {
            return walk.unread("more than 256 paths");
        }
        open = next;
    }
    for path in &mut open {
        path.entry = path.env.clone();
    }
    Some(open)
}

/// Obligations under which `implementation` accepts every call that
/// `interface` does: one row for each of its `requires`.
pub(super) fn preconditions(
    interface: &ResolvedFunction,
    implementation: &ResolvedFunction,
) -> Vec<Option<Vec<Obligation>>> {
    let mut walk = Walk::default();
    let paths = entries(&mut walk, &[interface, implementation]).and_then(|mut paths| {
        for clause in &interface.requires {
            paths = assume(&mut walk, paths, clause)?.0;
        }
        Some(paths)
    });
    let clauses = implementation.requires.iter();
    clauses
        .map(|clause| show(&mut walk, paths.clone()?, clause))
        .collect()
}

/// Obligations under which what `implementation` ensures gives what
/// `interface` ensures: one row for each clause of the latter.
pub(super) fn postconditions(
    interface: &ResolvedFunction,
    implementation: &ResolvedFunction,
) -> Vec<Option<Vec<Obligation>>> {
    let mut walk = Walk::default();
    let both = [interface, implementation];
    let paths = entries(&mut walk, &both).and_then(|mut paths| {
        for clause in &interface.requires {
            paths = assume(&mut walk, paths, clause)?.0;
        }
        let mut returned = results(&mut walk, paths, &both)?;
        for clause in &implementation.ensures {
            returned = assume(&mut walk, returned, clause)?.0;
        }
        Some(returned)
    });
    let clauses = interface.ensures.iter();
    clauses
        .map(|clause| show(&mut walk, paths.clone()?, clause))
        .collect()
}

/// Each way the body returns under `requires`.
fn returns(walk: &mut Walk<'_>, function: &ResolvedFunction) -> Ends {
    if !function.effects.is_empty() || function.yields.is_some() || function.ensures.is_empty() {
        return None;
    }
    let mut open = entries(walk, &[function])?;
    for clause in &function.requires {
        // An unread `requires` only admits more arguments.
        open = assume(walk, open, clause)?.0;
    }
    let mut returns = Vec::new();
    for path in open {
        returns.extend(walk.eval(path, &function.body)?);
        if returns.len() > PATHS {
            return walk.unread("more than 256 paths");
        }
    }
    Some(returns)
}
