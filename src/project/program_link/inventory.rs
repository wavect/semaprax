//! Reachable joined generic instances and their exact direct callback targets.
use std::collections::{BTreeMap, BTreeSet, VecDeque};

use crate::diagnostic::Diagnostic;
use crate::hir::{
    self, ResolvedExpr, ResolvedExprKind, ResolvedFunction, ResolvedProgram, ResolvedType, ValueId,
};
use serde_json::{json, Value};

const MAX_STATES: usize = 4096;
const MAX_EVENTS: usize = 131_072;

type Error = Vec<Diagnostic>;
type Environment = BTreeMap<ValueId, String>;
type CallbackBindings = Vec<(usize, String)>;

fn refusal() -> Error {
    vec![Diagnostic::io(
        "SPX-G227",
        "joined instance inventory has unsupported or ambiguous call targets",
    )]
}

#[derive(Default)]
struct Row {
    template: String,
    arguments: Vec<String>,
    effects: Vec<String>,
    entry: bool,
    test: bool,
    // Group by root and whole binding vector. Unioning each parameter on
    // its own would invent combinations that never occur at a call site.
    callbacks: BTreeSet<(bool, CallbackBindings)>,
}

fn target(expr: &ResolvedExpr, env: &Environment) -> Result<String, Error> {
    match &expr.kind {
        ResolvedExprKind::FunctionReference { target } => Ok(target.as_str().to_owned()),
        ResolvedExprKind::Place(place) if place.projections.is_empty() => {
            env.get(&place.root).cloned().ok_or_else(refusal)
        }
        _ => Err(refusal()),
    }
}

fn intrinsic(id: &str) -> bool {
    crate::vec_ops::by_id(id).is_some()
        || crate::box_ops::by_id(id).is_some()
        || crate::iterator_ops::by_id(id).is_some()
        || crate::string_ops::by_id(id).is_some()
}

fn walk(
    program: &ResolvedProgram,
    roots: impl IntoIterator<Item = String>,
    is_test: bool,
    rows: &mut BTreeMap<String, Row>,
) -> Result<(), Error> {
    if program.function_instances.len() > MAX_STATES {
        return Err(vec![Diagnostic::io(
            "SPX-G228",
            "joined instance inventory exceeds its bound",
        )]);
    }
    let functions: BTreeMap<_, _> = program
        .functions
        .iter()
        .map(|f| (f.id.as_str().to_owned(), f))
        .collect();
    if functions.len() != program.functions.len() {
        return Err(refusal());
    }
    let instances: BTreeMap<_, _> = program
        .function_instances
        .iter()
        .map(|i| (i.id.as_str().to_owned(), i))
        .collect();
    if instances.len() != program.function_instances.len() {
        return Err(refusal());
    }
    if instances.keys().any(|id| functions.contains_key(id)) {
        return Err(refusal());
    }
    let mut queue: VecDeque<(String, Environment)> = roots
        .into_iter()
        .map(|id| (id, Environment::new()))
        .collect();
    let mut seen = BTreeSet::new();
    let mut events = 0usize;
    while let Some((id, mut env)) = queue.pop_front() {
        let identity = (id.clone(), env.clone());
        if !seen.insert(identity) {
            continue;
        }
        if seen.len() > MAX_STATES {
            return Err(vec![Diagnostic::io(
                "SPX-G228",
                "joined callback state budget exceeded",
            )]);
        }
        let function: &ResolvedFunction = if let Some(instance) = instances.get(&id) {
            if instance.function.id != instance.template
                || hir::FunctionInstanceId::derive(&instance.template, &instance.type_arguments)
                    != instance.id
            {
                return Err(refusal());
            }
            let arguments: Vec<_> = instance
                .type_arguments
                .iter()
                .map(|ty| ty.identity_key())
                .collect();
            let row = rows.entry(id.clone()).or_insert_with(|| Row {
                template: instance.template.as_str().to_owned(),
                arguments: arguments.clone(),
                effects: instance.function.effects.clone(),
                ..Row::default()
            });
            if row.template != instance.template.as_str()
                || row.arguments != arguments
                || row.effects != instance.function.effects
            {
                return Err(refusal());
            }
            if is_test {
                row.test = true;
            } else {
                row.entry = true;
            }
            let mut bindings = Vec::new();
            for (index, param) in instance.function.params.iter().enumerate() {
                if matches!(param.ty, ResolvedType::Function { .. }) {
                    let value = env.get(&param.id).ok_or_else(refusal)?;
                    bindings.push((index, value.clone()));
                }
            }
            if !bindings.is_empty() {
                row.callbacks.insert((is_test, bindings));
            }
            &instance.function
        } else {
            *functions.get(&id).ok_or_else(refusal)?
        };
        let mut failure = false;
        let mut pending = Vec::new();
        hir::function_value::walk(function, |expr| {
            events += 1;
            if failure || events > MAX_EVENTS || pending.len() + queue.len() >= MAX_STATES {
                failure = true;
                return;
            }
            match &expr.kind {
                ResolvedExprKind::Block { statements, .. } => {
                    // HIR binding IDs are lexical and unique. Resolve immutable
                    // aliases in source order before descending to their uses.
                    for statement in statements {
                        if let hir::ResolvedStatement::Let {
                            binding,
                            mutable: false,
                            value,
                            ..
                        } = statement
                        {
                            if matches!(binding.ty, ResolvedType::Function { .. }) {
                                if let Ok(value) = target(value, &env) {
                                    env.insert(binding.id.clone(), value);
                                }
                            }
                        }
                    }
                }
                ResolvedExprKind::Closure { .. } => failure = true,
                ResolvedExprKind::Invoke { callable, .. } => match target(callable, &env) {
                    Ok(value) if functions.contains_key(&value) => {
                        pending.push((value, Environment::new()))
                    }
                    _ => failure = true,
                },
                ResolvedExprKind::Call {
                    callee,
                    instance,
                    args,
                    ..
                } => {
                    let destination = instance
                        .as_ref()
                        .map(|i| i.as_str())
                        .unwrap_or_else(|| callee.as_str());
                    let called = if let Some(value) = instances.get(destination) {
                        if value.template != *callee {
                            failure = true;
                            return;
                        }
                        &value.function
                    } else if let Some(value) = functions.get(destination) {
                        *value
                    } else if instance.is_none() && intrinsic(callee.as_str()) {
                        if args
                            .iter()
                            .any(|arg| matches!(arg.ty, ResolvedType::Function { .. }))
                        {
                            failure = true;
                        }
                        return;
                    } else {
                        failure = true;
                        return;
                    };
                    if called.params.len() != args.len() {
                        failure = true;
                        return;
                    }
                    let mut next = Environment::new();
                    for (param, arg) in called.params.iter().zip(args) {
                        if matches!(param.ty, ResolvedType::Function { .. }) {
                            match target(arg, &env) {
                                Ok(value)
                                    if functions
                                        .get(&value)
                                        .and_then(|f| hir::function_value::signature(f))
                                        .as_ref()
                                        == Some(&param.ty) =>
                                {
                                    next.insert(param.id.clone(), value);
                                }
                                _ => {
                                    failure = true;
                                    return;
                                }
                            }
                        }
                    }
                    pending.push((destination.to_owned(), next));
                }
                _ => {}
            }
        });
        if failure {
            return Err(refusal());
        }
        queue.extend(pending);
    }
    Ok(())
}

pub(super) fn inventory(
    project: &super::ProjectProgram,
    entry: &ResolvedProgram,
) -> Result<Vec<Value>, Error> {
    let mut rows = BTreeMap::new();
    let entry_roots = std::iter::once(entry.entrypoint.as_str().to_owned())
        .chain(project.web_exports.iter().cloned());
    walk(entry, entry_roots, false, &mut rows)?;
    let test_roots = project
        .test_main()
        .map(str::to_owned)
        .into_iter()
        .chain(project.case_functions().map(|f| f.stable_id.clone()))
        .chain(project.law_functions().map(|f| f.stable_id.clone()));
    walk(project.whole(), test_roots, true, &mut rows)?;
    Ok(rows
        .into_iter()
        .map(|(id, row)| {
            json!({
                "template_id": row.template, "instance_id": id, "type_arguments": row.arguments,
                "entry": row.entry, "test": row.test, "effects": row.effects,
                "callback_targets": row.callbacks.into_iter().map(|(test, bindings)| json!({
                    "root": if test { "test" } else { "entry" },
                    "bindings":bindings.into_iter().map(|(argument,target)| json!({
                        "argument":argument, "target":target,
                    })).collect::<Vec<_>>(),
                })).collect::<Vec<_>>()
            })
        })
        .collect())
}
