//! Execute explicit concrete instances through the ordinary checked interpreter.
//! The caller supplies all selectors again at replay. Reports are evidence only.
mod resolve;
use super::{
    data, input_value, parameter_stream_seed, source_digest, timed, InputKind, MAX_CASES_LIMIT,
    MAX_TOTAL_STEPS,
};
use crate::declared_inputs::CaseBudget;
use crate::diagnostic::Diagnostic;
use crate::hir::{ResolvedFunctionInstance, ResolvedType};
use crate::interpreter::property_case::{CaseOutcome, Cases};
use crate::patch;
use serde_json::{json, Value};
use std::path::Path;

const MAX_REQUESTS: usize = 16;

fn refusal(message: &'static str) -> Vec<Diagnostic> {
    vec![Diagnostic::io("SPX-I207", message)]
}

fn scalar(ty: &ResolvedType) -> Result<InputKind, Vec<Diagnostic>> {
    Ok(match ty {
        ResolvedType::I64 => InputKind::Int,
        ResolvedType::I32 => InputKind::Int32,
        ResolvedType::U8 => InputKind::Uint8,
        ResolvedType::Usize => InputKind::Usize,
        ResolvedType::Char => InputKind::Char,
        ResolvedType::F32 => InputKind::Float32,
        ResolvedType::F64 => InputKind::Float64,
        ResolvedType::Bool => InputKind::Bool,
        _ => return Err(refusal("expected a scalar property instance")),
    })
}

/// The inputs of an instance that the interpreter admits.
fn admit(
    cases: &Cases,
    instance: &ResolvedFunctionInstance,
) -> Result<Vec<InputKind>, Vec<Diagnostic>> {
    let function = &instance.function;
    if !cases.admits(instance.id.as_str()) || function.params.len() > 64 {
        return Err(refusal(
            "property instance or callee outside checked interpreter profile",
        ));
    }
    function.params.iter().map(|p| scalar(&p.ty)).collect()
}

/// The members of a row that name its instance.
fn named(instance: &ResolvedFunctionInstance) -> Value {
    json!({"template":instance.template.as_str(),"instance":instance.id.as_str(),
        "type_arguments":instance.type_arguments.iter().map(ResolvedType::identity_key).collect::<Vec<_>>()})
}

fn sample(
    cases: &Cases,
    instance: &ResolvedFunctionInstance,
    kinds: &[InputKind],
    max_cases: usize,
    seed: u64,
    budget: &mut usize,
) -> Result<Value, Vec<Diagnostic>> {
    let function = &instance.function;
    let key = instance.id.as_str();
    let mut streams: Vec<_> = (0..kinds.len())
        .map(|i| parameter_stream_seed(seed, 0, i))
        .collect();
    let (mut attempted, mut passed, mut filtered) = (0, 0, 0);
    let mut failure = Value::Null;
    let mut reason = None;
    if function.ensures.is_empty() {
        reason = Some("missing_postcondition");
    } else {
        for index in 0..max_cases {
            if *budget == 0 {
                reason = Some("evaluation_step_budget_exhausted");
                break;
            }
            // Offset equal-typed parameters so adjacent booleans and integers
            // also exercise unequal inputs during the fixed boundary cases.
            let values: Vec<_> = kinds
                .iter()
                .zip(&mut streams)
                .enumerate()
                .map(|(i, (&kind, state))| {
                    let len = kind.lattice_len();
                    let case = if index < len {
                        (index + i) % len
                    } else {
                        index
                    };
                    input_value(kind, state, case)
                })
                .collect();
            let args = function
                .params
                .iter()
                .zip(&values)
                .map(|(p, v)| {
                    data::argument(v)
                        .map(|a| (p.name.clone(), a))
                        .ok_or_else(|| refusal("unsupported property argument"))
                })
                .collect::<Result<Vec<_>, _>>()?;
            let (steps, outcome) = cases.run(key, &args, *budget);
            *budget = budget.saturating_sub(steps.max(1));
            attempted += 1;
            failure = match outcome {
                CaseOutcome::Returned => {
                    passed += 1;
                    continue;
                }
                CaseOutcome::Filtered => {
                    filtered += 1;
                    continue;
                }
                CaseOutcome::Failed { clause, result } => {
                    json!({"phase":"ensures","clause":clause,"result":result})
                }
                CaseOutcome::CalleeRequires(id) => json!({"phase":"requires","callee":id}),
                CaseOutcome::CalleeEnsures {
                    function,
                    clause,
                    result,
                } => json!({"phase":"ensures","callee":function,"clause":clause,"result":result}),
                CaseOutcome::Status(status) => {
                    json!({"phase":"runtime","domain":status.domain_id(),"code":status.code()})
                }
                CaseOutcome::Measure(m) => {
                    json!({"phase":"decreases","before":m.before,"after":m.after})
                }
                CaseOutcome::DepthExceeded => {
                    reason = Some("call_depth_exceeded");
                    break;
                }
                CaseOutcome::Limit => {
                    reason = Some("evaluation_limit");
                    break;
                }
                CaseOutcome::Refused => {
                    return Err(refusal("interpreter refused a generated case"))
                }
            };
            failure["arguments"] = json!(values.iter().map(|v| v.render()).collect::<Vec<_>>());
            failure["case"] = json!(index);
            break;
        }
    }
    if passed == 0 && reason.is_none() && failure.is_null() {
        reason = Some("all_filtered");
    }
    let status = if !failure.is_null() {
        "failed"
    } else if reason.is_some() {
        "incomplete"
    } else {
        "passed"
    };
    let mut row = named(instance);
    row["status"] = json!(status);
    row["attempted"] = json!(attempted);
    row["passed"] = json!(passed);
    row["filtered"] = json!(filtered);
    row["failure"] = failure;
    row["reason"] = json!(reason);
    Ok(row)
}

/// Sample only the supplied template identities and concrete scalar vectors.
/// Reports bind exact authored bytes, options and execution identities.
pub fn sample_instances(
    path: &Path,
    requests: &[(String, String)],
    max_cases: usize,
    seed: u64,
) -> Result<String, Vec<Diagnostic>> {
    sample_instances_within(path, requests, max_cases, seed, None)
}

/// [`sample_instances`], each instance as one case of `limit`.
pub fn sample_instances_within(
    path: &Path,
    requests: &[(String, String)],
    max_cases: usize,
    seed: u64,
    limit: Option<&CaseBudget>,
) -> Result<String, Vec<Diagnostic>> {
    if !(1..=MAX_REQUESTS).contains(&requests.len())
        || !(1..=MAX_CASES_LIMIT).contains(&max_cases)
        || requests
            .iter()
            .any(|(id, types)| id.is_empty() || types.is_empty() || types.len() > 256)
    {
        return Err(refusal(
            "expected 1 to 16 property instances and 1 to 4096 cases",
        ));
    }
    let canonical = patch::canonical_source_path(path)?;
    let snapshot = patch::read_source_snapshot(&canonical)?;
    let source = snapshot.source();
    let program = crate::check(source, path)?;
    let (augmented, resolved, keys) = resolve::resolve(&program, source, requests)?;
    let cases = Cases::linked(&resolved, &[augmented]);
    let mut budget = MAX_TOTAL_STEPS;
    // Every instance is admitted before the first one starts.
    let mut instances = Vec::new();
    for key in keys {
        let instance = resolved
            .function_instances
            .iter()
            .find(|i| i.id.as_str() == key)
            .ok_or_else(|| refusal("property instance disappeared during resolution"))?;
        instances.push((instance, admit(&cases, instance)?));
    }
    let mut rows = Vec::new();
    for (instance, kinds) in &instances {
        let run = || sample(&cases, instance, kinds, max_cases, seed, &mut budget);
        rows.push(match timed::bounded(limit, run) {
            Ok(row) => row?,
            Err((status, reason)) => {
                let mut row = named(instance);
                row["status"] = json!(status);
                row["reason"] = json!(reason);
                row
            }
        });
    }
    let count = |status: &str| rows.iter().filter(|row| row["status"] == status).count();
    let timed_out = count("timed_out") > 0;
    let totals = json!({"instances":rows.len(),"passed":count("passed"),"failed":count("failed"),
        "incomplete":count("incomplete"),"timed_out":count("timed_out"),"not_run":count("not_run")});
    let status = if rows.iter().any(|row| row["status"] == "failed") {
        "failed"
    } else if timed_out {
        "timed_out"
    } else if rows.iter().any(|row| row["status"] != "passed") {
        "incomplete"
    } else {
        "passed"
    };
    let mut report = json!({
        "schema":"semaprax.property-instances.v1","source":source_digest(source),
        "revision":crate::graph::revision(&program),"seed":seed,"max_cases":max_cases,
        "scope":"requested_instances","status":status,"instances":rows,
        "steps":MAX_TOTAL_STEPS-budget,"step_limit":MAX_TOTAL_STEPS
    });
    if timed_out {
        report["case_timeout_ms"] = json!(timed::limit_ms(limit));
        report["totals"] = totals;
    }
    let report = report.to_string();
    if report.len() >= 64 * 1024 {
        return Err(refusal("property instance report exceeds 65536 bytes"));
    }
    patch::validate_source_unchanged(&canonical, &snapshot)?;
    Ok(report)
}
