//! Common candidate projections and expression constructors for this harness.
use semaprax::ast::{Expr, ExprKind, Function, Program};
use semaprax::diagnostic::Diagnostic;
use semaprax::project::{ProjectCandidate, ProjectRevision, SemanticChange};
use serde_json::{json, Value};
use std::sync::Arc;

#[track_caller]
pub(crate) fn source_at<'a>(candidate: &'a ProjectCandidate, path: &str) -> &'a str {
    candidate
        .revision()
        .sources()
        .iter()
        .find(|source| source.path() == path)
        .unwrap_or_else(|| panic!("missing candidate source {path}"))
        .source()
}

#[track_caller]
pub(crate) fn core_source(candidate: &ProjectCandidate) -> &str {
    source_at(candidate, "src/core.spx")
}

#[track_caller]
pub(crate) fn module_source<'a>(candidate: &'a ProjectCandidate, module: &str) -> &'a str {
    source_at(candidate, &format!("src/{module}.spx"))
}

#[track_caller]
pub(crate) fn program_at(candidate: &ProjectCandidate, path: &str) -> Program {
    semaprax::parse(source_at(candidate, path), path).unwrap()
}

#[track_caller]
pub(crate) fn module_program(candidate: &ProjectCandidate, module: &str) -> Program {
    program_at(candidate, &format!("src/{module}.spx"))
}

#[track_caller]
pub(crate) fn function<'a>(program: &'a Program, target: &str) -> &'a Function {
    program
        .functions
        .iter()
        .find(|function| function.stable_id == target)
        .unwrap()
}

pub(crate) fn unwrapped(mut expr: &Expr) -> &Expr {
    while let ExprKind::Block { statements, tail } = &expr.kind {
        if !statements.is_empty() {
            break;
        }
        expr = tail;
    }
    expr
}

#[track_caller]
/// Unlike `unwrapped`, reject a block containing any statements.
pub(crate) fn empty_block_tail(mut expression: &Expr) -> &Expr {
    while let ExprKind::Block { statements, tail } = &expression.kind {
        assert!(statements.is_empty());
        expression = tail;
    }
    expression
}

pub(crate) fn integer(value: i64) -> Value {
    json!({"kind":"i64","value":value})
}

pub(crate) fn place(name: &str) -> Value {
    json!({"kind":"place","name":name})
}

#[track_caller]
pub(crate) fn replay(
    base: &ProjectCandidate,
    candidate: &ProjectCandidate,
    change: SemanticChange,
) {
    let restored = ProjectCandidate::replay(
        Arc::clone(base.base_revision()),
        base.base_revision().project_revision(),
        &[change],
        candidate.to_json().as_bytes(),
    )
    .unwrap();
    assert_eq!(restored.to_json(), candidate.to_json());
}

#[track_caller]
pub(crate) fn open(revision: &Arc<ProjectRevision>) -> ProjectCandidate {
    ProjectCandidate::open(Arc::clone(revision), revision.project_revision()).unwrap()
}

pub(crate) fn binding(name: &str, value: Value, body: Value) -> Value {
    json!({"kind":"let","name":name,"value":value,"body":body})
}

pub(crate) fn builtin(target: &str, arguments: Vec<Value>) -> Value {
    json!({"kind":"builtin_call","target":target,"arguments":arguments})
}

pub(crate) fn apply_with_change(
    base: &ProjectCandidate,
    intent: impl std::borrow::Borrow<Value>,
) -> Result<(ProjectCandidate, SemanticChange), Vec<Diagnostic>> {
    let change = SemanticChange::new(base.revision().project_revision(), intent.borrow())?;
    Ok((base.apply(base.candidate_digest(), &change)?, change))
}

pub(crate) fn replace_body(
    base: &ProjectCandidate,
    target: &str,
    body: Value,
) -> Result<(ProjectCandidate, SemanticChange), Vec<Diagnostic>> {
    apply_with_change(
        base,
        json!({"kind":"replace_function_body","target":target,"body":body}),
    )
}

pub(crate) fn try_apply(
    base: &ProjectCandidate,
    intent: impl std::borrow::Borrow<Value>,
) -> Result<ProjectCandidate, Vec<Diagnostic>> {
    apply_with_change(base, intent).map(|(candidate, _)| candidate)
}

#[track_caller]
pub(crate) fn apply(base: &ProjectCandidate, intent: Value) -> ProjectCandidate {
    try_apply(base, intent).unwrap()
}
