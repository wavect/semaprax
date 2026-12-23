//! SPX-LINT018 where the author declared a `decreases` measure: it decides
//! instead of the argument text and the names of the condition.
use super::unread::{copied, Functions};
use super::{location, Advice, Location, Rule};
use semaprax::ast::{measure, BinaryOp, Expr, ExprKind, Function, Span, Statement, UnaryOp};
use semaprax::format;
use semaprax::hir::{
    self, ResolvedExpr, ResolvedExprKind as E, ResolvedFunction, ResolvedStatement as S,
    ResolvedType, ValueId,
};
use std::collections::{BTreeMap, BTreeSet};

/// A sum of multiples of names and a constant.
#[derive(Clone, Default)]
struct Linear {
    terms: BTreeMap<ValueId, i128>,
    constant: i128,
}

/// What a name holds, `None` when that is not a [`Linear`]. A name without an
/// entry stands for itself.
type Names = BTreeMap<ValueId, Option<Linear>>;

impl Linear {
    fn constant(constant: impl Into<i128>) -> Self {
        Self {
            constant: constant.into(),
            ..Self::default()
        }
    }

    fn plus(mut self, other: &Self, factor: i128) -> Option<Self> {
        for (name, count) in &other.terms {
            let sum = self.terms.entry(name.clone()).or_insert(0);
            *sum = sum.checked_add(count.checked_mul(factor)?)?;
        }
        self.terms.retain(|_, count| *count != 0);
        let added = other.constant.checked_mul(factor)?;
        self.constant = self.constant.checked_add(added)?;
        Some(self)
    }
}

/// An overflow stops the program, so exact arithmetic describes every value
/// that the expression has.
fn linear(expr: &ResolvedExpr, names: &Names) -> Option<Linear> {
    if !matches!(
        expr.ty,
        ResolvedType::I64 | ResolvedType::I32 | ResolvedType::U8 | ResolvedType::Usize
    ) {
        return None;
    }
    match &expr.kind {
        E::Int(value) => Some(Linear::constant(*value)),
        E::Int32(value) => Some(Linear::constant(*value)),
        E::Uint8(value) => Some(Linear::constant(*value)),
        E::Usize(value) => Some(Linear::constant(*value)),
        E::Place(place) if place.projections.is_empty() => match names.get(&place.root) {
            Some(held) => held.clone(),
            None => Some(Linear {
                terms: BTreeMap::from([(place.root.clone(), 1)]),
                constant: 0,
            }),
        },
        E::Unary {
            op: UnaryOp::Neg,
            value,
        } => Linear::default().plus(&linear(value, names)?, -1),
        E::Binary { op, left, right } => {
            let (left, right) = (linear(left, names)?, linear(right, names)?);
            match op {
                BinaryOp::Add => left.plus(&right, 1),
                BinaryOp::Sub => left.plus(&right, -1),
                BinaryOp::Mul if left.terms.is_empty() => {
                    Linear::default().plus(&right, left.constant)
                }
                BinaryOp::Mul if right.terms.is_empty() => {
                    Linear::default().plus(&left, right.constant)
                }
                _ => None,
            }
        }
        // Integer conversions keep the number or fail.
        E::Call { callee, args, .. } => match (callee.as_str(), args.as_slice()) {
            (
                "core.num.i64_from_usize"
                | "core.num.i64_from_u8"
                | "core.num.i64_from_i32"
                | "core.num.usize_from_i64"
                | "core.num.usize_from_u8",
                [value],
            ) => linear(value, names),
            _ => None,
        },
        _ => None,
    }
}

/// How much the measure grows, when that is the same number every time.
fn growth(measure: &ResolvedExpr, after: &Names) -> Option<i128> {
    let before = linear(measure, &Names::new())?;
    let grown = linear(measure, after)?.plus(&before, -1)?;
    grown.terms.is_empty().then_some(grown.constant)
}

fn advice(span: Span, subject: &str, message: String) -> Advice {
    Advice {
        rule: Rule::Endless,
        span,
        subject: subject.into(),
        message,
        help: "make the measure smaller each time, or declare another one after `decreases`".into(),
    }
}

fn change(growth: i128) -> String {
    match growth {
        0 => "stays the same".to_owned(),
        growth => format!("grows by {growth}"),
    }
}

fn inside(inner: Span, outer: Span) -> bool {
    outer.start <= inner.start && inner.end <= outer.end
}

/// What the loops of one function read, call and assign, by place.
#[derive(Default)]
struct Seen<'a> {
    /// A name that copies its value, or `None` for another place.
    reads: Vec<(Span, Option<&'a ValueId>)>,
    assigned: Vec<(Span, &'a ValueId)>,
    /// Calls that may do more than give a value, and closures.
    acts: Vec<Span>,
    closures: Vec<Span>,
    loops: Vec<&'a ResolvedExpr>,
}

impl<'a> Seen<'a> {
    fn in_function(function: &'a ResolvedFunction, functions: &Functions<'_>) -> Self {
        let mut seen = Self::default();
        hir::function_value::walk(function, |expr| match &expr.kind {
            E::Place(place) => {
                let copies = place.projections.is_empty() && copied(&expr.ty);
                seen.reads.push((expr.span, copies.then_some(&place.root)));
            }
            E::Call { .. } if functions.effectless(expr) => {}
            E::Call { .. } => seen.acts.push(expr.span),
            E::Closure { .. } | E::Invoke { .. } => seen.closures.push(expr.span),
            E::Block { statements, .. } => {
                for statement in statements {
                    match statement {
                        S::Assign { binding, span, .. } => {
                            seen.assigned.push((*span, &binding.id));
                        }
                        S::While { body, .. } | S::LexicalWhile { body, .. } => {
                            seen.loops.push(body);
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        });
        seen
    }

    fn assigned_in(&self, outer: Span) -> impl Iterator<Item = &'a ValueId> + '_ {
        let assigned = self.assigned.iter();
        assigned
            .filter(move |entry| inside(entry.0, outer))
            .map(|entry| entry.1)
    }

    /// Whether the measure reads only names that nothing in the body assigns.
    fn keeps(&self, measure: Span, body: Span) -> bool {
        let assigned: BTreeSet<_> = self.assigned_in(body).collect();
        let acts = self.acts.iter().any(|span| inside(*span, measure));
        let mut reads = self.reads.iter().filter(|(span, _)| inside(*span, measure));
        !acts && reads.all(|(_, name)| name.is_some_and(|name| !assigned.contains(name)))
    }

    /// The names after one iteration that runs to its end.
    fn after(&self, statements: &[S]) -> Names {
        let mut names = Names::new();
        for statement in statements {
            let (span, stored) = match statement {
                S::Let { binding, value, .. } => (value.span, Some((binding, value))),
                S::Assign {
                    binding,
                    field: None,
                    value,
                    ..
                } => (value.span, Some((binding, value))),
                S::Assign { span, .. }
                | S::CopyDiscard { span, .. }
                | S::Unsafe { span, .. }
                | S::While { span, .. }
                | S::LexicalWhile { span, .. } => (*span, None),
            };
            for name in self.assigned_in(span) {
                names.insert(name.clone(), None);
            }
            if let Some((binding, value)) = stored {
                let held = linear(value, &names);
                names.insert(binding.id.clone(), held);
            }
        }
        names
    }
}

pub(super) fn collect(
    function: &Function,
    checked: &ResolvedFunction,
    functions: &Functions<'_>,
    found: &mut Vec<Advice>,
) {
    let mut measures: BTreeMap<Location, String> = BTreeMap::new();
    function.body.visit_all_nodes(&mut |expr| {
        let ExprKind::Block { statements, .. } = &expr.kind else {
            return;
        };
        for statement in statements {
            if let Statement::While { body, .. } = statement {
                if let Some(measure) = measure::of(body) {
                    measures.insert(location(measure.span), format::expr(measure, 0));
                }
            }
        }
    });
    if let Some(written) = measure::of(&function.body) {
        recursion(written, checked, found);
    }
    if measures.is_empty() {
        return;
    }
    let seen = Seen::in_function(checked, functions);
    for body in &seen.loops {
        let E::Block { statements, tail } = &body.kind else {
            continue;
        };
        let [S::Let { value: measure, .. }, statements @ ..] = statements.as_slice() else {
            continue;
        };
        let Some(written) = measures.get(&location(measure.span)) else {
            continue;
        };
        // Such a body never reaches the measure again, or changes names here.
        if matches!(tail.kind, E::LexicalExit { .. })
            || seen.closures.iter().any(|span| inside(*span, body.span))
        {
            continue;
        }
        let growth = if seen.keeps(measure.span, body.span) {
            Some(0)
        } else {
            growth(measure, &seen.after(statements))
        };
        if let Some(growth) = growth.filter(|growth| *growth >= 0) {
            let message = format!(
                "the measure `{written}` of this loop {} in each iteration",
                change(growth)
            );
            found.push(advice(measure.span, "loop", message));
        }
    }
}

fn recursion(written: &Expr, checked: &ResolvedFunction, found: &mut Vec<Advice>) {
    let E::Block { statements, .. } = &checked.body.kind else {
        return;
    };
    let Some(S::Let { value: measure, .. }) = statements.first() else {
        return;
    };
    if location(measure.span) != location(written.span) {
        return;
    }
    hir::function_value::walk(checked, |expr| {
        let E::Call { callee, args, .. } = &expr.kind else {
            return;
        };
        if *callee != checked.id || args.len() != checked.params.len() {
            return;
        }
        let pairs = || checked.params.iter().zip(args);
        let same = pairs().all(|(param, arg)| {
            copied(&param.ty)
                && matches!(&arg.kind, E::Place(place)
                    if place.root == param.id && place.projections.is_empty())
        });
        let growth = if same {
            Some(0)
        } else {
            let given = |(param, arg): (&hir::ResolvedParam, &ResolvedExpr)| {
                (param.id.clone(), linear(arg, &Names::new()))
            };
            growth(measure, &pairs().map(given).collect())
        };
        if let Some(growth) = growth.filter(|growth| *growth >= 0) {
            let message = format!(
                "the measure `{}` of `{}` {} in this call",
                format::expr(written, 0),
                checked.name,
                change(growth)
            );
            found.push(advice(expr.span, "recursion", message));
        }
    });
}
