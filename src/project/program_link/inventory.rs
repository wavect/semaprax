//! Reachable joined generic instances and the callback targets they receive.
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::rc::Rc;

use crate::diagnostic::Diagnostic;
use crate::hir::{ResolvedExprKind, ResolvedProgram};
use serde_json::{json, Value};

mod flow;
use flow::{callable, Analysis, Environment, Flow, Target};

const MAX_STATES: usize = 4096;

type Error = Vec<Diagnostic>;
type CallbackBindings = Vec<(usize, Flow)>;

fn refusal() -> Error {
    vec![Diagnostic::io(
        "SPX-G227",
        "joined instance inventory has unsupported or ambiguous call targets",
    )]
}

fn exhausted() -> Error {
    vec![Diagnostic::io(
        "SPX-G228",
        "joined callback flow analysis exceeds its bound",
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

/// A reachable callable use whose target set is not known.
#[derive(Eq, Ord, PartialEq, PartialOrd)]
struct Unresolved {
    test: bool,
    line: usize,
    column: usize,
    reason: &'static str,
}

#[derive(Default)]
struct Found {
    rows: BTreeMap<String, Row>,
    unresolved: BTreeSet<Unresolved>,
}

/// The joined inventory. An open root may reach instances it does not list.
pub(super) struct Inventory {
    pub(super) rows: Vec<Value>,
    pub(super) unresolved: Vec<Value>,
    pub(super) entry_open: bool,
    pub(super) test_open: bool,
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
    test: bool,
    found: &mut Found,
) -> Result<(), Error> {
    if program.function_instances.len() > MAX_STATES {
        return Err(exhausted());
    }
    let mut analysis = Analysis::new(program)?;
    let empty = Rc::new(Environment::new());
    let mut queue = VecDeque::new();
    let mut seen = BTreeSet::new();
    let mut pending: Vec<_> = roots.into_iter().map(|id| (id, empty.clone())).collect();
    loop {
        for state in pending.drain(..) {
            if seen.insert(state.clone()) {
                queue.push_back(state);
            }
        }
        if seen.len() > MAX_STATES {
            return Err(exhausted());
        }
        let Some((id, env)) = queue.pop_front() else {
            return Ok(());
        };
        if let Some(instance) = analysis.instance(&id) {
            let row = found.rows.entry(id.clone()).or_insert_with(|| Row {
                template: instance.template.as_str().to_owned(),
                arguments: instance
                    .type_arguments
                    .iter()
                    .map(|ty| ty.identity_key())
                    .collect(),
                effects: instance.function.effects.clone(),
                ..Row::default()
            });
            // The derived ID fixes the template and arguments, not the effects.
            if row.effects != instance.function.effects {
                return Err(refusal());
            }
            if test {
                row.test = true;
            } else {
                row.entry = true;
            }
            let bindings: CallbackBindings = instance
                .function
                .params
                .iter()
                .enumerate()
                .filter(|(_, param)| callable(&param.ty))
                .map(|(index, param)| {
                    let flow = env.get(&param.id).cloned();
                    (
                        index,
                        flow.unwrap_or_else(|| Flow::unknown("untracked_binding")),
                    )
                })
                .collect();
            if !bindings.is_empty() {
                row.callbacks.insert((test, bindings));
            }
        }
        let roots = analysis.roots(&id)?;
        for (expr, env) in analysis.scan(roots, &env, 0)? {
            let mut unknown = |reason| {
                found.unresolved.insert(Unresolved {
                    test,
                    line: expr.span.line,
                    column: expr.span.column,
                    reason,
                });
            };
            match &expr.kind {
                ResolvedExprKind::Invoke { callable, .. } => {
                    for flow in analysis.value(callable, &env, 0)? {
                        match flow.target {
                            Target::Function(id) | Target::Closure(id) => {
                                pending.push((id, empty.clone()));
                            }
                            Target::Unknown(reason) => unknown(reason),
                        }
                    }
                }
                ResolvedExprKind::Call {
                    callee,
                    instance,
                    args,
                    ..
                } => match analysis.callee(callee, instance.as_ref())? {
                    Some((id, function)) => {
                        for next in analysis.arguments(function, args, &env, 0)? {
                            pending.push((id.to_owned(), next));
                        }
                    }
                    None if args.iter().any(|arg| callable(&arg.ty)) => {
                        unknown("compiler_operation_callback");
                    }
                    None => {}
                },
                _ => {}
            }
        }
    }
}

fn binding(project: &super::ProjectProgram, argument: usize, flow: Flow) -> Value {
    let resolution = flow.resolution();
    let (kind, target, reason) = match flow.target {
        Target::Function(id) => ("function", Some(id), None),
        Target::Closure(id) => ("closure", Some(id), None),
        Target::Unknown(reason) => ("unknown", None, Some(reason)),
    };
    let producers: Vec<_> = flow
        .producers
        .into_iter()
        .map(|producer| {
            let (path, line) = project.place(producer.line);
            json!({
                "callee":producer.callee, "instance":producer.instance,
                "path":path, "line":line, "column":producer.column,
            })
        })
        .collect();
    json!({
        "argument":argument, "target":target, "target_kind":kind,
        "resolution":resolution, "reason":reason, "producers":producers,
    })
}

pub(super) fn inventory(
    project: &super::ProjectProgram,
    entry: &ResolvedProgram,
) -> Result<Inventory, Error> {
    let mut found = Found::default();
    let entry_roots = std::iter::once(entry.entrypoint.as_str().to_owned())
        .chain(project.web_exports.iter().cloned());
    walk(entry, entry_roots, false, &mut found)?;
    let test_roots = project
        .test_main()
        .map(str::to_owned)
        .into_iter()
        .chain(project.case_functions().map(|f| f.stable_id.clone()))
        .chain(project.law_functions().map(|f| f.stable_id.clone()));
    walk(project.whole(), test_roots, true, &mut found)?;
    let root = |test: bool| if test { "test" } else { "entry" };
    let open = |test: bool| found.unresolved.iter().any(|item| item.test == test);
    let (entry_open, test_open) = (open(false), open(true));
    let unresolved = found
        .unresolved
        .iter()
        .map(|item| {
            let (path, line) = project.place(item.line);
            json!({
                "root":root(item.test), "path":path, "line":line,
                "column":item.column, "reason":item.reason,
            })
        })
        .collect();
    let rows = found
        .rows
        .into_iter()
        .map(|(id, row)| {
            json!({
                "template_id": row.template, "instance_id": id, "type_arguments": row.arguments,
                "entry": row.entry, "test": row.test, "effects": row.effects,
                "callback_targets": row.callbacks.into_iter().map(|(test, bindings)| json!({
                    "root": root(test),
                    "bindings":bindings.into_iter()
                        .map(|(argument, flow)| binding(project, argument, flow))
                        .collect::<Vec<_>>(),
                })).collect::<Vec<_>>()
            })
        })
        .collect();
    Ok(Inventory {
        rows,
        unresolved,
        entry_open,
        test_open,
    })
}

#[cfg(test)]
mod tests;
