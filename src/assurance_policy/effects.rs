//! Per-function effects and effect calls for `semaprax.assurance-policy-delta.v2`.
//!
//! A call is an operation of the compiler that needs an effect, by its name, or
//! a function that declares one, by its identity. Calls are counted where the
//! source writes them, in evaluation order. How often one runs is not known.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};

use super::contracts::functions;
use crate::ast::Program;
use crate::diagnostic::Diagnostic;
use crate::hir::{self, ResolvedExpr, ResolvedExprKind};

#[derive(Default)]
struct Effects {
    name: String,
    declared: BTreeSet<String>,
    calls: Vec<String>,
}

fn effects(program: &Program) -> Result<BTreeMap<String, Effects>, Vec<Diagnostic>> {
    let mut found: BTreeMap<String, Effects> = functions(program)
        .map(|(name, function)| {
            let entry = Effects {
                name,
                declared: function.effects.iter().cloned().collect(),
                calls: Vec::new(),
            };
            (function.stable_id.clone(), entry)
        })
        .collect();
    let effectful: BTreeSet<String> = found
        .iter()
        .filter(|(_, entry)| !entry.declared.is_empty())
        .map(|(id, _)| id.clone())
        .collect();
    let resolved = hir::resolve(program)?;
    let plain = resolved.functions.iter().map(|item| (&item.id, &item.body));
    let generic = resolved
        .function_templates
        .iter()
        .map(|item| (&item.id, &item.body));
    for (id, body) in plain.chain(generic) {
        if let Some(entry) = found.get_mut(id.as_str()) {
            entry.calls = calls(body, &effectful);
        }
    }
    Ok(found)
}

fn calls(body: &ResolvedExpr, effectful: &BTreeSet<String>) -> Vec<String> {
    let mut found = Vec::new();
    let mut pending = vec![(body, false)];
    while let Some((expression, evaluated)) = pending.pop() {
        if !evaluated {
            // The operands of a call run before it.
            pending.push((expression, true));
            let mut children = Vec::new();
            hir::push_resolved_expression_children_in_authored_order(expression, &mut children);
            pending.extend(children.into_iter().map(|child| (child, false)));
            continue;
        }
        match &expression.kind {
            ResolvedExprKind::HostCommandCall(call) => {
                found.push(recorded(crate::command_io_ops::name(call.operation)).to_owned());
            }
            ResolvedExprKind::Call { callee, .. } => {
                let id = callee.as_str();
                if let Some(operation) = crate::host_io_ops::by_id(id) {
                    found.push(operation.name().to_owned());
                } else if id == crate::string_ops::FILE_READ_TEXT_ID
                    || id == crate::string_ops::FILE_STATUS_ID
                {
                    found.push(recorded(crate::string_ops::FILE_READ_TEXT_NAME).to_owned());
                } else if effectful.contains(id) {
                    found.push(format!("@{id}"));
                }
            }
            _ => {}
        }
    }
    found
}

/// The name a recording gives to `operation`. Two spellings of one write are
/// one name, because the compiler picks between them when it lowers `println`.
fn recorded(operation: &'static str) -> &'static str {
    match operation {
        "stdout_append" => "stdout_write",
        "stderr_append" => "stderr_write",
        "file_read_text" => "file_read",
        other => other,
    }
}

fn counted(calls: &[String]) -> BTreeMap<&str, usize> {
    let mut counts = BTreeMap::new();
    for call in calls {
        *counts.entry(call.as_str()).or_default() += 1;
    }
    counts
}

/// The calls of `from` that `other` has less often, and how many it lacks.
fn surplus(from: &[String], other: &[String]) -> Vec<(String, usize)> {
    let other = counted(other);
    counted(from)
        .into_iter()
        .filter_map(|(call, count)| {
            let more = count.saturating_sub(other.get(call).copied().unwrap_or(0));
            (more > 0).then(|| (call.to_owned(), more))
        })
        .collect()
}

pub(super) fn compare(base: &Program, candidate: &Program) -> Result<Value, Vec<Diagnostic>> {
    let (base, candidate) = (effects(base)?, effects(candidate)?);
    let ids: BTreeSet<&String> = base.keys().chain(candidate.keys()).collect();
    let nothing = Effects::default();
    let mut functions = Vec::new();
    let (mut added_effects, mut removed_effects) = (0, 0);
    let (mut added_calls, mut removed_calls, mut reordered) = (0, 0, 0);
    for id in ids {
        let (before, after) = (base.get(id), candidate.get(id));
        let (old, new) = (before.unwrap_or(&nothing), after.unwrap_or(&nothing));
        let gained: Vec<&String> = new.declared.difference(&old.declared).collect();
        let lost: Vec<&String> = old.declared.difference(&new.declared).collect();
        let more = surplus(&new.calls, &old.calls);
        let fewer = surplus(&old.calls, &new.calls);
        // With calls added or removed, a new order would be a guess.
        let moved = more.is_empty() && fewer.is_empty() && old.calls != new.calls;
        if gained.is_empty() && lost.is_empty() && more.is_empty() && fewer.is_empty() && !moved {
            continue;
        }
        let total = |calls: &[(String, usize)]| calls.iter().map(|(_, count)| count).sum::<usize>();
        added_effects += gained.len();
        removed_effects += lost.len();
        added_calls += total(&more);
        removed_calls += total(&fewer);
        reordered += usize::from(moved);
        let rows = |calls: &[(String, usize)]| -> Vec<Value> {
            calls
                .iter()
                .map(|(call, count)| json!({ "call": call, "count": count }))
                .collect()
        };
        functions.push(json!({
            "base_name": before.map(|function| &function.name),
            "calls": { "added": rows(&more), "removed": rows(&fewer), "reordered": moved },
            "candidate_name": after.map(|function| &function.name),
            "effects": { "added": gained, "removed": lost },
            "function": match (before, after) {
                (Some(_), None) => "removed",
                (None, Some(_)) => "added",
                _ => "kept",
            },
            "stable_id": id,
        }));
    }
    Ok(json!({
        "counts": {
            "added_calls": added_calls,
            "added_effects": added_effects,
            "removed_calls": removed_calls,
            "removed_effects": removed_effects,
            "reordered": reordered,
        },
        "functions": functions,
    }))
}
