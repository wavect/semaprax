//! Functions that return `Result` or `Option`, and the sample domain a
//! function states in its `requires` clauses.
//!
//! The reference interpreter takes a scalar or text result from an entry. A
//! function with a `Result` or `Option` result is therefore called from one
//! generated function with the same parameters and `requires` clauses, which
//! binds the result and returns `0`. The interpreter checks the `ensures`
//! clauses of the called function, so a false one is its counterexample.

use super::*;
use crate::interpreter::property_case::Cases;

/// The identity and the name of the generated calling function.
pub(super) const CASE_ID: &str = "semaprax.property.case";
const CASE_NAME: &str = "semaprax_property_case";
const RESULT_NAME: &str = "semaprax_property_result";

fn is_carrier(ty: &Type) -> bool {
    matches!(ty, Type::Named { name, .. } if name == "Result" || name == "Option")
}

/// The checked program with the function that calls `function`, when the
/// interpreter admits it.
pub(super) fn calling_program(program: &Program, function: &Function) -> Option<Cases> {
    if !is_carrier(&function.return_type)
        || !function.type_parameters.is_empty()
        || !function.effects.is_empty()
        || program
            .functions
            .iter()
            .any(|other| other.name == CASE_NAME || other.stable_id == CASE_ID)
    {
        return None;
    }
    let mut params = Vec::with_capacity(function.params.len());
    for param in &function.params {
        if param.mode == ParamMode::Own || !data::generates(param) {
            return None;
        }
        params.push(format!(
            "{}: {}",
            param.name,
            data::parameter_type_text(param)
        ));
    }
    let names: Vec<&str> = function
        .params
        .iter()
        .map(|param| param.name.as_str())
        .collect();
    let requires: String = function
        .requires
        .iter()
        .map(|clause| format!("    requires {}\n", format::expr(clause, 0)))
        .collect();
    let source = format!(
        "{}\n@id(\"{CASE_ID}\")\nfn {CASE_NAME}({}) -> i64\n{requires}{{\n    let {RESULT_NAME} = {}({});\n    0\n}}\n",
        format::canonical(program),
        params.join(", "),
        function.name,
        names.join(", "),
    );
    let calling = parse(&source, Path::new("property-case.spx")).ok()?;
    if verify::verify(&calling)
        .iter()
        .any(|item| item.severity.is_error())
    {
        return None;
    }
    Cases::new(&calling).filter(|cases| cases.admits(CASE_ID))
}

fn literal(expression: &Expr) -> Option<i64> {
    match &expression.kind {
        ExprKind::Int(value) => Some(*value),
        ExprKind::Unary {
            op: UnaryOp::Neg,
            value,
            ..
        } => literal(value)?.checked_neg(),
        _ => None,
    }
}

fn names(expression: &Expr, name: &str) -> bool {
    matches!(&expression.kind, ExprKind::Var(found) if found == name)
}

/// The closed interval that the `requires` clauses of `function` state for its
/// `i64` parameter `name`: comparisons of the name with an integer literal,
/// alone or joined by `&&`. `None` unless they state both ends, so a one-sided
/// guard such as `x > 0` keeps the full-range sample.
pub(super) fn domain(function: &Function, name: &str) -> Option<(i64, i64)> {
    let (mut low, mut high) = (i64::MIN, i64::MAX);
    let mut pending: Vec<&Expr> = function.requires.iter().collect();
    while let Some(clause) = pending.pop() {
        let ExprKind::Binary {
            op, left, right, ..
        } = &clause.kind
        else {
            continue;
        };
        if *op == BinaryOp::And {
            pending.push(left);
            pending.push(right);
            continue;
        }
        // `bound op name` is `name op' bound`.
        let (op, bound) = if names(left, name) {
            (*op, literal(right))
        } else if names(right, name) {
            let mirrored = match op {
                BinaryOp::Lt => BinaryOp::Gt,
                BinaryOp::Le => BinaryOp::Ge,
                BinaryOp::Gt => BinaryOp::Lt,
                BinaryOp::Ge => BinaryOp::Le,
                other => *other,
            };
            (mirrored, literal(left))
        } else {
            continue;
        };
        let Some(bound) = bound else {
            continue;
        };
        match op {
            BinaryOp::Ge => low = low.max(bound),
            BinaryOp::Gt => low = low.max(bound.saturating_add(1)),
            BinaryOp::Le => high = high.min(bound),
            BinaryOp::Lt => high = high.min(bound.saturating_sub(1)),
            BinaryOp::Eq => {
                low = low.max(bound);
                high = high.min(bound);
            }
            _ => {}
        }
    }
    (low != i64::MIN && high != i64::MAX && low <= high).then_some((low, high))
}

/// `value` inside the stated interval. A fixed first case keeps its value or
/// takes the nearer end; the first two sampled cases are the two ends, and
/// every later one is spread over the whole interval.
pub(super) fn place(value: i64, (low, high): (i64, i64), sampled: Option<usize>) -> i64 {
    match sampled {
        None => value.clamp(low, high),
        Some(0) => low,
        Some(1) => high,
        Some(_) => {
            let width = i128::from(high) - i128::from(low) + 1;
            let offset = i128::from(value as u64) % width;
            (i128::from(low) + offset) as i64
        }
    }
}

/// Why `--strict` fails a report: every deferred function and every function
/// with a case that exceeded the call depth.
pub fn strict_failures(report: &str) -> Vec<String> {
    let Ok(report) = serde_json::from_str::<serde_json::Value>(report) else {
        return vec!["the report is not JSON".to_owned()];
    };
    let mut failures = Vec::new();
    for function in report["functions"].as_array().into_iter().flatten() {
        let name = function["name"].as_str().unwrap_or_default();
        if function["outcome"] == "deferred" {
            let reason = function["reason"].as_str().unwrap_or_default();
            failures.push(format!("`{name}` is deferred ({reason})"));
        }
        let deep = function["runtime_reasons"]
            .as_array()
            .is_some_and(|reasons| reasons.iter().any(|reason| reason == "call_depth_exceeded"));
        if deep {
            failures.push(format!("`{name}` has a case with call_depth_exceeded"));
        }
    }
    let listed = report["functions"].as_array().map_or(0, Vec::len);
    let deferred = report["summary"]["functions_deferred"]
        .as_u64()
        .unwrap_or(0);
    if failures.is_empty() && deferred > 0 {
        failures.push(format!(
            "{deferred} functions are deferred; {listed} functions fit the report"
        ));
    }
    failures
}
