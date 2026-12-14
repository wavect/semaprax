//! Common candidate projections and expression constructors for this harness.
use semaprax::ast::{Expr, ExprKind, Function, Program};
use semaprax::project::{ProjectCandidate, SemanticChange};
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
