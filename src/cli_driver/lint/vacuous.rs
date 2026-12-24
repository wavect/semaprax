//! SPX-LINT012: contract clauses that hold for every value.
//!
//! A clause is reported only when its truth is established from its own
//! shape and evaluating it cannot fail: literals, plain names, `!`, `&&`,
//! `||` and comparisons. A call, arithmetic, an index or a float comparison
//! of one value with itself keeps the rule silent.
use super::values::{decided, places, Set};
use super::{location, Location, Program, Span};
use semaprax::ast::{BinaryOp as B, UnaryOp};
use semaprax::hir::{ResolvedExpr, ResolvedExprKind as E, ResolvedType};
use semaprax::project::CheckedModule;
use std::collections::BTreeMap;

pub(super) fn collect(program: &Program, checked: &CheckedModule<'_>) -> BTreeMap<Location, Span> {
    let by_id: BTreeMap<_, _> = checked
        .functions
        .iter()
        .map(|f| (f.id.as_str(), *f))
        .collect();
    let mut found = BTreeMap::new();
    for function in &program.functions {
        let Some(checked) = by_id.get(function.stable_id.as_str()) else {
            continue;
        };
        for clause in checked.requires.iter().chain(&checked.ensures) {
            let authored = function
                .requires
                .iter()
                .chain(&function.ensures)
                .find(|authored| location(authored.span) == location(clause.span));
            // A literal `true` is already the review rule SPX-LINT009.
            if let Some(authored) = authored {
                if always(clause) == Some(true) && !matches!(clause.kind, E::Bool(true)) {
                    found.insert(location(authored.span), authored.span);
                }
            }
        }
    }
    found
}

/// The value the expression has whenever it is evaluated, when it cannot fail.
pub(super) fn always(expr: &ResolvedExpr) -> Option<bool> {
    match &expr.kind {
        E::Bool(value) => Some(*value),
        E::Unary {
            op: UnaryOp::Not,
            value,
        } => always(value).map(|value| !value),
        E::Binary { op, left, right } => match op {
            B::Or | B::And => {
                // The value that decides the result alone.
                let decides = *op == B::Or;
                match always(left) {
                    Some(value) if value == decides => Some(decides),
                    Some(_) => always(right),
                    None if total(left) && always(right) == Some(decides) => Some(decides),
                    None if total(left) && total(right) && opposite(left, right) => Some(decides),
                    None => None,
                }
            }
            B::Eq | B::Ne | B::Lt | B::Le | B::Gt | B::Ge if total(left) && total(right) => {
                compare(*op, left, right)
            }
            _ => None,
        },
        _ => None,
    }
}

fn compare(op: B, left: &ResolvedExpr, right: &ResolvedExpr) -> Option<bool> {
    if let (Some(a), Some(b)) = (number(left), number(right)) {
        return Some(match op {
            B::Eq => a == b,
            B::Ne => a != b,
            B::Lt => a < b,
            B::Le => a <= b,
            B::Gt => a > b,
            _ => a >= b,
        });
    }
    if exact(&left.ty) && same(left, right) {
        return Some(matches!(op, B::Eq | B::Le | B::Ge));
    }
    // Nothing unsigned lies below zero.
    let unsigned = matches!(left.ty, ResolvedType::U8 | ResolvedType::Usize);
    match (unsigned, number(left), number(right), op) {
        (true, _, Some(0), B::Ge) | (true, Some(0), _, B::Le) => Some(true),
        (true, _, Some(0), B::Lt) | (true, Some(0), _, B::Gt) => Some(false),
        _ => None,
    }
}

/// How a clause is known to hold whenever it is evaluated, and to evaluate
/// without failing: by its literals alone, by its shape, or by the range of one
/// value. `None` when that is not decided. No arithmetic takes part.
pub(super) fn proof(clause: &ResolvedExpr) -> Option<&'static str> {
    if !total(clause) || decided(clause) != Some(true) {
        return None;
    }
    let mut reads = Vec::new();
    places(clause, &mut reads);
    Some(if reads.is_empty() {
        "constant"
    } else if always(clause) == Some(true) {
        "identity"
    } else {
        "interval"
    })
}

/// Evaluation reads names and literals only, so it cannot fail or act.
fn total(expr: &ResolvedExpr) -> bool {
    match &expr.kind {
        E::Place(place) => place.projections.is_empty(),
        E::Unary {
            op: UnaryOp::Not,
            value,
        } => total(value),
        E::Binary { op, left, right } => {
            matches!(
                op,
                B::Eq | B::Ne | B::Lt | B::Le | B::Gt | B::Ge | B::And | B::Or
            ) && total(left)
                && total(right)
        }
        E::Float32(_) | E::Float64(_) => true,
        // `-(-9223372036854775808)` overflows although it is written out.
        _ => number(expr).is_some_and(|value| {
            Set::of(&expr.ty).is_some_and(|all| Set::point(value).within(&all))
        }),
    }
}

/// `!a` beside `a`, or two comparisons of which exactly one holds.
fn opposite(left: &ResolvedExpr, right: &ResolvedExpr) -> bool {
    let negates = |a: &ResolvedExpr, b: &ResolvedExpr| matches!(&a.kind, E::Unary { op: UnaryOp::Not, value } if same(value, b));
    if negates(left, right) || negates(right, left) {
        return true;
    }
    let (
        E::Binary {
            op: a,
            left: al,
            right: ar,
        },
        E::Binary {
            op: b,
            left: bl,
            right: br,
        },
    ) = (&left.kind, &right.kind)
    else {
        return false;
    };
    matches!(
        (a, b),
        (B::Eq, B::Ne)
            | (B::Ne, B::Eq)
            | (B::Lt, B::Ge)
            | (B::Ge, B::Lt)
            | (B::Le, B::Gt)
            | (B::Gt, B::Le)
    ) && exact(&al.ty)
        && same(al, bl)
        && same(ar, br)
}

fn same(left: &ResolvedExpr, right: &ResolvedExpr) -> bool {
    match (&left.kind, &right.kind) {
        (E::Place(a), E::Place(b)) => a == b,
        (E::Unary { op: a, value: x }, E::Unary { op: b, value: y }) => a == b && same(x, y),
        (
            E::Binary {
                op: a,
                left: al,
                right: ar,
            },
            E::Binary {
                op: b,
                left: bl,
                right: br,
            },
        ) => a == b && same(al, bl) && same(ar, br),
        _ => left.ty == right.ty && number(left).is_some() && number(left) == number(right),
    }
}

/// Types whose values always equal themselves. Floats have NaN.
fn exact(ty: &ResolvedType) -> bool {
    matches!(
        ty,
        ResolvedType::I64
            | ResolvedType::I32
            | ResolvedType::U8
            | ResolvedType::Usize
            | ResolvedType::Char
            | ResolvedType::Bool
    )
}

pub(super) fn number(expr: &ResolvedExpr) -> Option<i128> {
    Some(match &expr.kind {
        E::Int(value) => i128::from(*value),
        E::Int32(value) => i128::from(*value),
        E::Uint8(value) => i128::from(*value),
        E::Usize(value) => i128::from(*value),
        E::Char(value) => i128::from(*value),
        E::Bool(value) => i128::from(*value),
        // `-3` is a negation of `3`.
        E::Unary {
            op: UnaryOp::Neg,
            value,
        } => -number(value)?,
        _ => return None,
    })
}
