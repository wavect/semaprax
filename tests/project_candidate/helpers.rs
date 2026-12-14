//! Common candidate projections and expression constructors for this harness.
use semaprax::ast::{Expr, ExprKind, Function, Program};
use semaprax::diagnostic::Diagnostic;
use semaprax::project::{ProjectCandidate, ProjectRevision, SemanticChange};
use serde_json::{json, Value};
use std::sync::Arc;

#[track_caller]
pub(crate) fn source_at<'a>(candidate: &'a ProjectCandidate, path: &str) -> &'a str {
    revision_source(candidate.revision(), path)
}

#[track_caller]
fn revision_source<'a>(revision: &'a ProjectRevision, path: &str) -> &'a str {
    revision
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

/// Locate the selected body by stable ID so unrelated formatting and other
/// functions containing the same expression cannot change the edit target.
#[track_caller]
pub(crate) fn set_function_body(source: &mut String, target: &str, body: &str) {
    let program = semaprax::parse(source, "src/core.spx").unwrap();
    let span = &function(&program, target).body.span;
    source.replace_range(span.start..span.end, body);
}

#[track_caller]
pub(crate) fn calculator_with_add(label: &str, body: &str) -> crate::image_project::ProjectFixture {
    let fixture = crate::image_project::ProjectFixture::calculator_named(label);
    let mut source = std::fs::read_to_string(fixture.path().join("src/core.spx")).unwrap();
    let original = source.clone();
    set_function_body(&mut source, "calculator.add", &format!("{{\n{body}\n}}"));
    assert_ne!(source, original);
    fixture.write_source("src/core.spx", &source);
    fixture
}

#[test]
fn body_edit_uses_exact_id_with_duplicate_expressions_and_noncanonical_spacing() {
    let prefix = r#"module fixture.core;
@id("other") fn other(left:i64,right:i64)->i64 { left + right }
@id("calculator.add") fn add(left:i64,right:i64)->i64 "#;
    let suffix = "\n@id(\"trailing\") fn trailing()->i64 { 2 }\n";
    let mut source = format!("{prefix}{{left+right}}{suffix}");
    set_function_body(&mut source, "calculator.add", "{ right }");
    assert_eq!(source, format!("{prefix}{{ right }}{suffix}"));
}

#[track_caller]
pub(crate) fn expression_catalog<'a>(
    revision: &'a Arc<ProjectRevision>,
    target: &str,
) -> (Value, &'a str) {
    let candidate = open(revision);
    let catalog: Value =
        serde_json::from_str(&candidate.expression_catalog(target).unwrap()).unwrap();
    let source = revision_source(revision, catalog["source"]["path"].as_str().unwrap());
    (catalog, source)
}

/// Match the first exact snippet in catalog order, including rows that callers
/// may deliberately select to test rejection.
#[track_caller]
pub(crate) fn selection(
    revision: &Arc<ProjectRevision>,
    target: &str,
    snippet: &str,
) -> (String, String) {
    let (catalog, source) = expression_catalog(revision, target);
    let row = catalog["expressions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| {
            let start = row["source_span"]["start"].as_u64().unwrap() as usize;
            let end = row["source_span"]["end"].as_u64().unwrap() as usize;
            source.get(start..end) == Some(snippet)
        })
        .unwrap_or_else(|| panic!("missing expression {snippet:?} in {target}"));
    (
        row["expression_id"].as_str().unwrap().to_owned(),
        snippet.to_owned(),
    )
}
