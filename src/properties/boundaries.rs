//! Samples of a law at the constants that it compares with (#3072).
//!
//! A seeded sample seldom lands in a short range: `total >= 5000 && total <
//! 5010` holds for ten values of `i64`. A law is therefore also evaluated at
//! every integer literal that the law, and each function that it calls
//! directly or through others, compares a value with, and at both neighbours
//! of that literal. These cases come after the seeded ones and are counted
//! apart, so every number that a report gave before is the same.
//!
//! The literals and the inputs are `i64`, `i32`, `u8` and by-value `usize`
//! (#4242). A value is kept in a range that holds all four, and an input takes
//! it only when its own type does: the neighbour below `0usize` and the one
//! above `255u8` are left out, never wrapped.
//!
//! A case that stops at run time is counted apart too, and its reason and
//! measure are reported like those of a seeded case (#4241). A case that
//! `requires` rejects is only filtered.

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

/// `5000`, `-3`, `200u8` and `5000usize`.
fn literal(side: &Expr) -> Option<i128> {
    match &side.kind {
        ExprKind::Int(value) => Some(i128::from(*value)),
        ExprKind::Int32(value) => Some(i128::from(*value)),
        ExprKind::Uint8(value) => Some(i128::from(*value)),
        ExprKind::Usize(value) => Some(i128::from(*value)),
        ExprKind::Unary {
            op: UnaryOp::Neg,
            value,
        } => match &value.kind {
            ExprKind::Int(value) => value.checked_neg().map(i128::from),
            ExprKind::Int32(value) => Some(-i128::from(*value)),
            _ => None,
        },
        _ => None,
    }
}

/// The literals with their neighbours, in ascending order. No neighbour
/// overflows here; [`made`] leaves out one that its input cannot hold.
///
/// Only a value inside `admitted`, the range that some input of the law can
/// hold, is kept and counted against the limit. The neighbour above the
/// largest `i64` therefore takes no room from a law without a `usize` input,
/// whose values are the ones it had before #4242.
fn values<'a>(
    program: &'a Program,
    function: &'a Function,
    admitted: &std::ops::RangeInclusive<i128>,
) -> Vec<i128> {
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
                            let near = [value - 1, value, value + 1];
                            found.extend(near.into_iter().filter(|near| admitted.contains(near)));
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

/// `value` as an input of `param`, when its type is admitted and holds it.
fn made(param: &crate::ast::Param, value: i128) -> Option<Value> {
    match (param.mode, &param.ty) {
        (_, Type::I64) => i64::try_from(value).ok().map(Value::Int),
        (_, Type::I32) => i32::try_from(value).ok().map(Value::Int32),
        (_, Type::U8) => u8::try_from(value).ok().map(Value::Uint8),
        (ParamMode::Value, Type::Usize) => u64::try_from(value).ok().map(Value::Usize),
        _ => None,
    }
}

/// The cases of `function`, a law: for each, the parameters that take a value
/// and that value. First each integer parameter alone at every value, the
/// others as seeded, then all of them at one value.
pub(super) fn cases(program: &Program, function: &Function) -> Vec<Vec<(usize, Value)>> {
    if !function.is_law() {
        return Vec::new();
    }
    let places: Vec<usize> = (0..function.params.len())
        .filter(|position| made(&function.params[*position], 0).is_some())
        .collect();
    // Nothing is below `i64`; only a `usize` input holds a value above it.
    let sized = places
        .iter()
        .any(|position| function.params[*position].ty == Type::Usize);
    let top = if sized {
        i128::from(u64::MAX)
    } else {
        i128::from(i64::MAX)
    };
    let values = values(program, function, &(i128::from(i64::MIN)..=top));
    let at = |position: usize, value: i128| {
        made(&function.params[position], value).map(|value| (position, value))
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

/// The additive members of a law that was sampled at constants. `stopped`
/// cases are named only when there are some.
pub(super) fn json(cases: usize, held: usize, stopped: usize) -> String {
    if cases == 0 {
        return String::new();
    }
    let stops = match stopped {
        0 => String::new(),
        stopped => bformat!(",\"boundary_runtime_failures\":{stopped}"),
    };
    bformat!(",\"boundary_cases\":{cases},\"boundary_held\":{held}{stops}")
}
