//! Samples of a law at the constants that it compares with (#3072).
//!
//! A seeded sample seldom lands in a short range: `total >= 5000 && total <
//! 5010` holds for ten values of `i64`. A law is therefore also evaluated at
//! every integer literal that the law, and each function that it calls
//! directly or through others, compares a value with, and at both neighbours
//! of that literal. These cases come after the seeded ones and are counted
//! apart, so every number that a report gave before is the same.

use super::*;

/// The most literals read for one law.
const CONSTANTS: usize = 32;
/// The most cases added for one law.
const CASES: usize = 256;

fn comparison(op: BinaryOp) -> bool {
    matches!(
        op,
        BinaryOp::Eq | BinaryOp::Ne | BinaryOp::Lt | BinaryOp::Le | BinaryOp::Gt | BinaryOp::Ge
    )
}

/// `5000` and `-3`.
fn literal(side: &Expr) -> Option<i64> {
    match &side.kind {
        ExprKind::Int(value) => Some(*value),
        ExprKind::Int32(value) => Some(i64::from(*value)),
        ExprKind::Unary {
            op: UnaryOp::Neg,
            value,
        } => match &value.kind {
            ExprKind::Int(value) => value.checked_neg(),
            ExprKind::Int32(value) => Some(-i64::from(*value)),
            _ => None,
        },
        _ => None,
    }
}

/// The literals with their neighbours, in ascending order.
fn values<'a>(program: &'a Program, function: &'a Function) -> Vec<i64> {
    let mut found = BTreeSet::new();
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    let mut waiting = vec![function];
    while let Some(next) = waiting.pop() {
        if !seen.insert(next.name.as_str()) {
            continue;
        }
        let clauses = next.requires.iter().chain(&next.ensures);
        for clause in clauses.chain(std::iter::once(&next.body)) {
            clause.visit_all_nodes(&mut |node| match &node.kind {
                ExprKind::Binary { op, left, right } if comparison(*op) => {
                    for value in [left, right].into_iter().filter_map(|side| literal(side)) {
                        if found.len() < 3 * CONSTANTS {
                            let near = [value.checked_sub(1), Some(value), value.checked_add(1)];
                            found.extend(near.into_iter().flatten());
                        }
                    }
                }
                ExprKind::Call { name, .. } => {
                    let callee = program.functions.iter().find(|item| item.name == *name);
                    waiting.extend(callee);
                }
                _ => {}
            });
        }
    }
    found.into_iter().collect()
}

/// The cases of `function`, a law: for each, the parameters that take a value
/// and that value. First each integer parameter alone at every value, the
/// others as seeded, then all of them at one value.
pub(super) fn cases(program: &Program, function: &Function) -> Vec<Vec<(usize, Value)>> {
    if !function.is_law() {
        return Vec::new();
    }
    let made = |ty: &Type, value: i64| match ty {
        Type::I64 => Some(Value::Int(value)),
        Type::I32 => i32::try_from(value).ok().map(Value::Int32),
        _ => None,
    };
    let places: Vec<usize> = (0..function.params.len())
        .filter(|position| made(&function.params[*position].ty, 0).is_some())
        .collect();
    let values = values(program, function);
    let at = |position: usize, value: i64| {
        made(&function.params[position].ty, value).map(|value| (position, value))
    };
    let mut cases: Vec<Vec<(usize, Value)>> = Vec::new();
    for &position in &places {
        cases.extend(
            values
                .iter()
                .filter_map(|value| Some(vec![at(position, *value)?])),
        );
    }
    if places.len() > 1 {
        for &value in &values {
            let all: Option<Vec<_>> = places.iter().map(|position| at(*position, value)).collect();
            cases.extend(all);
        }
    }
    cases.truncate(CASES);
    cases
}

/// The additive members of a law that was sampled at constants.
pub(super) fn json(cases: usize, held: usize) -> String {
    if cases == 0 {
        return String::new();
    }
    bformat!(",\"boundary_cases\":{cases},\"boundary_held\":{held}")
}
