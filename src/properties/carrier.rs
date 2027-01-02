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
/// The file declares the name or the identity of the generated function.
pub(super) const REASON_HELPER_DEFINED: &str = "property_helper_defined";

fn is_carrier(ty: &Type) -> bool {
    matches!(ty, Type::Named { name, .. } if name == "Result" || name == "Option")
}

pub(super) struct Caller {
    pub(super) cases: Cases,
    pub(super) optional: Option<optional::Shape>,
}

/// The checked program with the function that calls `function`, when the
/// interpreter admits it. The error is the reason that replaces the ordinary
/// deferral, if there is one.
///
/// A failed `decreases` measure is reported by its place in the source, so a
/// program with one keeps its text in front of the generated function.
pub(super) fn calling_program(
    program: &Program,
    function: &Function,
    source: Option<&str>,
) -> Result<Caller, Option<&'static str>> {
    let optional = optional::Shape::select(program, function);
    if (optional.is_none() && !is_carrier(&function.return_type))
        || !function.type_parameters.is_empty()
        || !function.effects.is_empty()
    {
        return Err(None);
    }
    if program
        .functions
        .iter()
        .any(|other| other.name == CASE_NAME || other.stable_id == CASE_ID)
    {
        return Err(Some(REASON_HELPER_DEFINED));
    }
    let cases = admitted(program, function, source, optional.as_ref()).ok_or(None)?;
    Ok(Caller { cases, optional })
}

fn admitted(
    program: &Program,
    function: &Function,
    source: Option<&str>,
    optional: Option<&optional::Shape>,
) -> Option<Cases> {
    let helper = match optional {
        Some(shape) => shape.caller(&function.name, CASE_ID, CASE_NAME),
        None => result_caller(function)?,
    };
    let measured = !crate::interpreter::measures::sites(program).is_empty();
    let mut written = match source.filter(|_| measured) {
        Some(source) => source.to_owned(),
        None => format::canonical(program),
    };
    written.push_str(&helper);
    let calling = parse(&written, Path::new("property-case.spx")).ok()?;
    if verify::verify(&calling)
        .iter()
        .any(|item| item.severity.is_error())
    {
        return None;
    }
    Cases::new(&calling).filter(|cases| cases.admits(CASE_ID))
}

fn result_caller(function: &Function) -> Option<String> {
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
    Some(format!(
        "\n@id(\"{CASE_ID}\")\nfn {CASE_NAME}({}) -> i64\n{requires}{{\n    let {RESULT_NAME} = {}({});\n    0\n}}\n",
        params.join(", "),
        function.name,
        names.join(", "),
    ))
}

fn literal(expression: &Expr) -> Option<i128> {
    match &expression.kind {
        ExprKind::Int(value) => Some(i128::from(*value)),
        ExprKind::Int32(value) => Some(i128::from(*value)),
        ExprKind::Uint8(value) => Some(i128::from(*value)),
        ExprKind::Usize(value) => Some(i128::from(*value)),
        ExprKind::Unary {
            op: UnaryOp::Neg,
            value,
            ..
        } => literal(value).map(|value| -value),
        _ => None,
    }
}

/// Every value of an integer type that states domains.
fn range(ty: &Type) -> Option<(i128, i128)> {
    Some(match ty {
        Type::I64 => (i128::from(i64::MIN), i128::from(i64::MAX)),
        Type::I32 => (i128::from(i32::MIN), i128::from(i32::MAX)),
        Type::U8 => (0, i128::from(u8::MAX)),
        Type::Usize => (0, i128::from(u64::MAX)),
        _ => return None,
    })
}

fn names(expression: &Expr, name: &str) -> bool {
    matches!(&expression.kind, ExprKind::Var(found) if found == name)
}

/// The closed interval that the `requires` clauses of `function` state for its
/// `i64`, `i32`, `u8` or `usize` parameter `name`: comparisons of the name with
/// an integer literal, alone or joined by `&&`. `None` unless they state both
/// ends, so a one-sided guard such as `x > 0` keeps the full-range sample. The
/// lower end of `u8` and `usize` is zero without a clause.
pub(super) fn domain(function: &Function, name: &str) -> Option<(i128, i128)> {
    let param = function.params.iter().find(|param| param.name == name)?;
    let (least, most) = range(&param.ty)?;
    let (mut low, mut high) = (least, most);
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
            BinaryOp::Gt => low = low.max(bound + 1),
            BinaryOp::Le => high = high.min(bound),
            BinaryOp::Lt => high = high.min(bound - 1),
            BinaryOp::Eq => {
                low = low.max(bound);
                high = high.min(bound);
            }
            _ => {}
        }
    }
    ((low != least || least == 0) && high != most && low <= high).then_some((low, high))
}

/// `value` inside the stated interval. A fixed first case keeps its value or
/// takes the nearer end; the first two sampled cases are the two ends, and
/// every later one is spread over the whole interval.
pub(super) fn place(value: Value, (low, high): (i128, i128), sampled: Option<usize>) -> Value {
    let (exact, bits) = match &value {
        Value::Int(n) => (i128::from(*n), *n as u64),
        Value::Int32(n) => (i128::from(*n), u64::from(*n as u32)),
        Value::Uint8(n) => (i128::from(*n), u64::from(*n)),
        Value::Usize(n) => (i128::from(*n), *n),
        _ => return value,
    };
    let placed = match sampled {
        None => exact.clamp(low, high),
        Some(0) => low,
        Some(1) => high,
        Some(_) => low + i128::from(bits) % (high - low + 1),
    };
    match value {
        Value::Int(_) => Value::Int(placed as i64),
        Value::Int32(_) => Value::Int32(placed as i32),
        Value::Uint8(_) => Value::Uint8(placed as u8),
        _ => Value::Usize(placed as u64),
    }
}

/// The stops of an operation that `--strict` takes for an unguarded failure.
/// An overflow is not one: every `a + b` without bounds has one, and the
/// report counts it in `runtime_reasons`.
const UNGUARDED: [&str; 2] = ["division_by_zero", "remainder_by_zero"];

/// Explain counterexamples, missing coverage and selected runtime failures.
/// A filtered sample can still have an admitted extra boundary case.
pub fn strict_failures(report: &str) -> Vec<String> {
    let Ok(report) = serde_json::from_str::<serde_json::Value>(report) else {
        return vec!["the report is not JSON".to_owned()];
    };
    let mut failures = timed::failures(&report);
    for function in report["functions"].as_array().into_iter().flatten() {
        let name = function["name"].as_str().unwrap_or_default();
        if function["outcome"] == "deferred" {
            let reason = function["reason"].as_str().unwrap_or_default();
            let note = if reason == REASON_HELPER_DEFINED {
                format!(
                    ": rename `{CASE_NAME}` or the identity `{CASE_ID}`, which the file defines"
                )
            } else {
                String::new()
            };
            failures.push(format!("`{name}` is deferred ({reason}){note}"));
        }
        if let Some(index) = function["counterexample"]["index"].as_u64() {
            failures.push(format!("`{name}` has a counterexample to ensures[{index}]"));
        } else if function["ensures"]
            .as_array()
            .is_some_and(|clauses| !clauses.is_empty())
            && function["cases_attempted"]
                .as_u64()
                .is_some_and(|n| n > 0 && function["filtered_cases"].as_u64() == Some(n))
            && function["boundary_held"].as_u64().unwrap_or(0) == 0
        {
            failures.push(format!("`{name}` filtered every sampled input through `requires` and checked no postcondition"));
        }
        // An input that met `requires` and stopped the function is a witness
        // of an operation that nothing guards (#3071).
        let stops = function["runtime_reasons"].as_array().into_iter().flatten();
        let stops: Vec<&str> = stops
            .filter_map(serde_json::Value::as_str)
            .filter(|reason| {
                UNGUARDED.contains(reason) || reason.contains("index") || reason.contains("bounds")
            })
            .collect();
        if !stops.is_empty() {
            failures.push(format!(
                "`{name}` stops for an input that meets its `requires` ({}); state the condition \
                 in `requires` or handle the case",
                stops.join(", ")
            ));
        }
        for reason in [
            "call_depth_exceeded",
            "measure_not_decreasing",
            data::LOOP_INVARIANT_VIOLATED,
            data::QUANTIFIER_VIOLATED,
        ] {
            let reasons = function["runtime_reasons"].as_array();
            if reasons.is_some_and(|reasons| reasons.iter().any(|found| found == reason)) {
                failures.push(format!("`{name}` has a case with {reason}"));
            }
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
    if report["truncation"]["truncated"] == true {
        let reasons = report["truncation"]["reasons"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(serde_json::Value::as_str)
            .collect::<Vec<_>>();
        failures.push(format!(
            "property report truncated ({})",
            reasons.join(", ")
        ));
    }
    failures
}
