//! The obligations of one function under `linear-paths.v1`, and the check of a
//! combination against one of them. Nothing here searches: paths are walked in
//! source order, and a combination is added up.
//!
//! Arithmetic stops instead of wrapping, so on a path that goes on, `+`, `-`
//! and multiplication by a constant have their mathematical values, and those
//! values lie in the type of the result.

use std::collections::BTreeMap;

use crate::ast::{BinaryOp, UnaryOp};
use crate::hir::{
    OwnershipMode, ResolvedExpr, ResolvedExprKind as E, ResolvedFunction, ResolvedStatement,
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

/// Show `goal <= 0` from `facts`; a goal of 1 says no run reaches the path.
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

#[derive(Clone)]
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
        _ => return None,
    })
}

#[derive(Default)]
struct Walk {
    variables: u32,
    /// Set while an `ensures` is read: its arithmetic must be shown to stay in
    /// range, where elsewhere a run that leaves the range has stopped.
    checking: bool,
    obligations: Vec<Obligation>,
}

type Ends = Option<Vec<(Path, Value)>>;

impl Walk {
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
                return None;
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
                        Mul | Div | Rem => None,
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

    /// Every way `expr` can return, or nothing when it is outside the rule.
    fn eval(&mut self, path: Path, expr: &ResolvedExpr) -> Ends {
        let literal =
            |path: Path, value: i128| Some(vec![(path, Value::Int(Linear::constant(value)))]);
        match &expr.kind {
            E::Int(value) => literal(path, (*value).into()),
            E::Int32(value) => literal(path, (*value).into()),
            E::Uint8(value) => literal(path, (*value).into()),
            E::Usize(value) => literal(path, (*value).into()),
            E::Bool(value) => Some(vec![(path, Value::Bool(*value))]),
            E::Place(place) if place.projections.is_empty() => {
                let value = path.env.get(&place.root)?.clone();
                Some(vec![(path, value)])
            }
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
            E::Block { statements, tail } => {
                let mut open = vec![path];
                for statement in statements {
                    let (binding, value) = match statement {
                        ResolvedStatement::Let { binding, value, .. } => (Some(binding), value),
                        ResolvedStatement::CopyDiscard { value, .. } => (None, value),
                        _ => return None,
                    };
                    let mut next = Vec::new();
                    for path in open {
                        for (mut path, value) in self.eval(path, value)? {
                            if let Some(binding) = binding {
                                path.env.insert(binding.id.clone(), value);
                            }
                            next.push(path);
                        }
                        if next.len() > PATHS {
                            return None;
                        }
                    }
                    open = next;
                }
                let mut ends = Vec::new();
                for path in open {
                    ends.extend(self.eval(path, tail)?);
                    if ends.len() > PATHS {
                        return None;
                    }
                }
                Some(ends)
            }
            // The callee is not read: any value of its type. Arguments are
            // scalars passed by value, so it changes nothing here.
            E::Call { args, .. } if !self.checking => {
                for arg in args {
                    let scalar = matches!(arg.ty, T::Bool) || range(&arg.ty).is_some();
                    if !scalar || arg.ownership != OwnershipMode::Value {
                        return None;
                    }
                }
                let mut open = vec![path.clone()];
                for arg in args {
                    let mut next = Vec::new();
                    for path in open {
                        next.extend(self.eval(path, arg)?.into_iter().map(|(path, _)| path));
                        if next.len() > PATHS {
                            return None;
                        }
                    }
                    open = next;
                }
                let mut ends = Vec::new();
                for mut path in open {
                    let value = match expr.ty {
                        T::Bool => None,
                        _ => Some(self.opaque(&mut path, &expr.ty)?),
                    };
                    match value {
                        Some(value) => ends.push((path, value)),
                        None => {
                            ends.push((path.clone(), Value::Bool(true)));
                            ends.push((path, Value::Bool(false)));
                        }
                    }
                }
                Some(ends)
            }
            _ => None,
        }
    }
}

/// The paths on which `clause` is true. A clause that the rule does not read
/// says nothing, which leaves the paths as they are.
fn assume(walk: &mut Walk, paths: Vec<Path>, clause: &ResolvedExpr) -> Option<Vec<Path>> {
    walk.checking = false;
    let mut next = Vec::new();
    let mut unread = false;
    for path in &paths {
        let Some(ends) = walk.eval(path.clone(), clause) else {
            unread = true;
            break;
        };
        next.extend(
            ends.into_iter()
                .filter_map(|(path, truth)| matches!(truth, Value::Bool(true)).then_some(path)),
        );
        if next.len() > PATHS {
            return None;
        }
    }
    Some(if unread { paths } else { next })
}

/// What must be shown for `clause` to be true on every one of `paths`.
fn show(walk: &mut Walk, paths: Vec<Path>, clause: &ResolvedExpr) -> Option<Vec<Obligation>> {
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

/// What must be shown for each `ensures` of `function`, in order; nothing for
/// a clause, or a whole function, that the rule does not read.
pub(super) fn obligations(function: &ResolvedFunction) -> Vec<Option<Vec<Obligation>>> {
    let unread = || function.ensures.iter().map(|_| None).collect();
    let mut walk = Walk::default();
    let Some(returns) = returns(&mut walk, function) else {
        return unread();
    };
    let paths: Vec<Path> = returns
        .into_iter()
        .map(|(mut path, result)| {
            // `ensures` reads the arguments as they were on entry.
            path.env = path.entry.clone();
            path.env.insert(function.result_id.clone(), result);
            path
        })
        .collect();
    let clauses = function.ensures.iter();
    clauses
        .map(|clause| show(&mut walk, paths.clone(), clause))
        .collect()
}

/// One value of each parameter's type, bound to the parameters of every one of
/// `functions`, which have the same parameter types.
fn entries(walk: &mut Walk, functions: &[&ResolvedFunction]) -> Option<Vec<Path>> {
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
            return None;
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
            paths = assume(&mut walk, paths, clause)?;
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
    let paths = entries(&mut walk, &[interface, implementation]).and_then(|mut paths| {
        for clause in &interface.requires {
            paths = assume(&mut walk, paths, clause)?;
        }
        let mut returned = Vec::new();
        for mut path in paths {
            let mut results = Vec::new();
            if matches!(interface.return_type, T::Bool) {
                results.push((path.clone(), Value::Bool(true)));
                results.push((path, Value::Bool(false)));
            } else if range(&interface.return_type).is_some() {
                let value = walk.opaque(&mut path, &interface.return_type)?;
                results.push((path, value));
            } else {
                returned.push(path);
                continue;
            }
            for (mut path, value) in results {
                for function in [interface, implementation] {
                    path.env.insert(function.result_id.clone(), value.clone());
                }
                returned.push(path);
            }
        }
        for clause in &implementation.ensures {
            returned = assume(&mut walk, returned, clause)?;
        }
        Some(returned)
    });
    let clauses = interface.ensures.iter();
    clauses
        .map(|clause| show(&mut walk, paths.clone()?, clause))
        .collect()
}

/// Each way the body returns under `requires`.
fn returns(walk: &mut Walk, function: &ResolvedFunction) -> Ends {
    if !function.effects.is_empty() || function.yields.is_some() || function.ensures.is_empty() {
        return None;
    }
    let mut open = entries(walk, &[function])?;
    for clause in &function.requires {
        walk.checking = false;
        let mut next = Vec::new();
        for path in open {
            let ends = walk.eval(path, clause)?;
            next.extend(
                ends.into_iter()
                    .filter_map(|(path, truth)| matches!(truth, Value::Bool(true)).then_some(path)),
            );
            if next.len() > PATHS {
                return None;
            }
        }
        open = next;
    }
    let mut returns = Vec::new();
    for path in open {
        returns.extend(walk.eval(path, &function.body)?);
        if returns.len() > PATHS {
            return None;
        }
    }
    Some(returns)
}
