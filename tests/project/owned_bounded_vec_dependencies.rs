use super::project_runtime::{compile_and_run_c, run_internal_wasm};
use std::process::Command;

use semaprax::cleanup_plan::CleanupTransition;
use semaprax::hir::{
    self, DeclarationId, ResolvedExpr, ResolvedExprKind, ResolvedStatement, ResolvedType,
};
use semaprax::project::{with_authenticated_project, ProjectExecutionOutcome};
use semaprax::{codegen, wasm};

const DEPENDENCY: &str = r#"
module acme.vec;

@id("acme.vec.sum")
fn sum() -> i64 {
    let mut values = vec_with_capacity<i64>(3usize);
    values = vec_push<i64>(values, 6);
    values = vec_push<i64>(values, 7);
    values = vec_push<i64>(values, 8);
    vec_get<i64>(values, 0usize) + vec_get<i64>(values, 1usize) + vec_get<i64>(values, 2usize)
}

@id("acme.vec.main")
fn main() -> i64 { sum() }
"#;

const LOCAL: &str = r#"
module consumer.local;

@id("consumer.local.sum")
fn sum() -> i64 {
    let mut values = vec_with_capacity<i64>(3usize);
    values = vec_push<i64>(values, 6);
    values = vec_push<i64>(values, 7);
    values = vec_push<i64>(values, 8);
    vec_get<i64>(values, 0usize) + vec_get<i64>(values, 1usize) + vec_get<i64>(values, 2usize)
}
"#;

const APP: &str = r#"
module consumer.app;
use function @id("acme.vec.sum") from acme.vec as dependency_sum;
use function @id("consumer.local.sum") from consumer.local as local_sum;

@id("consumer.public")
fn published_scalar() -> i64 { 7 }

@id("consumer.main")
fn main() -> i64 { dependency_sum() + local_sum() }
"#;

const TESTS: &str = r#"
module consumer.tests;
use function @id("acme.vec.sum") from acme.vec as dependency_sum;
use function @id("consumer.local.sum") from consumer.local as local_sum;

@id("consumer.tests.main")
fn main() -> i64 { dependency_sum() + local_sum() }
"#;

const MANIFEST: &str = r#"schema = "semaprax.manifest.v1"

[package]
name = "consumer"
version = "0.1.0"

[modules]
entry = "consumer.app"
sources = ["src/app.spx", "src/local.spx", "src/tests.spx"]
tests = ["consumer.tests"]

[exports]
web = ["consumer.public"]

[dependencies]
acme.vec = "^1.0.0"

[dependency-sources]
acme.vec = "vendor/acme-vec.subject.json"
"#;

fn fixture() -> crate::image_project::ProjectFixture {
    crate::dependency_fixture::project(
        "project-owned-vec",
        "acme.vec",
        "vendor/acme-vec.subject.json",
        DEPENDENCY,
        MANIFEST,
        &[
            ("src/app.spx", APP),
            ("src/local.spx", LOCAL),
            ("src/tests.spx", TESTS),
        ],
    )
}

fn vec_type(element: ResolvedType) -> ResolvedType {
    ResolvedType::Nominal {
        declaration: DeclarationId::new("core.vec"),
        arguments: vec![element],
    }
}

fn assert_linked_vec(program: &hir::ResolvedProgram, function_id: &str, element: ResolvedType) {
    hir::validate(program).unwrap();
    let function = program
        .functions
        .iter()
        .find(|function| function.id.as_str() == function_id)
        .expect("retained Vec provider");
    let expected = vec_type(element.clone());
    assert!(function
        .cleanup
        .slots
        .iter()
        .any(|slot| slot.ty == expected));
    assert!(function
        .cleanup_plan
        .blocks
        .iter()
        .flat_map(|block| &block.transitions)
        .any(|transition| matches!(transition, CleanupTransition::Transfer { .. })));
    fn collect_calls(
        expression: &ResolvedExpr,
        calls: &mut Vec<(String, Option<hir::FunctionInstanceId>, Vec<ResolvedType>)>,
    ) {
        match &expression.kind {
            ResolvedExprKind::Call {
                callee,
                instance,
                type_arguments,
                args,
            } => {
                if callee.as_str().starts_with("core.vec.") {
                    calls.push((
                        callee.as_str().to_owned(),
                        instance.clone(),
                        type_arguments.clone(),
                    ));
                }
                for argument in args {
                    collect_calls(argument, calls);
                }
            }
            ResolvedExprKind::Binary { left, right, .. } => {
                collect_calls(left, calls);
                collect_calls(right, calls);
            }
            ResolvedExprKind::Block { statements, tail } => {
                for statement in statements {
                    match statement {
                        ResolvedStatement::Let { value, .. }
                        | ResolvedStatement::Assign { value, .. } => collect_calls(value, calls),
                        other => panic!("unexpected Vec fixture statement {other:?}"),
                    }
                }
                collect_calls(tail, calls);
            }
            ResolvedExprKind::Int(_)
            | ResolvedExprKind::Uint8(_)
            | ResolvedExprKind::Usize(_)
            | ResolvedExprKind::Place(_) => {}
            other => panic!("unexpected Vec fixture expression {other:?}"),
        }
    }
    let mut calls = Vec::new();
    collect_calls(&function.body, &mut calls);
    assert!(calls.iter().any(|(callee, instance, arguments)| {
        callee == "core.vec.with-capacity"
            && instance.is_none()
            && arguments == std::slice::from_ref(&element)
    }));
    assert!(
        calls
            .iter()
            .filter(|(callee, _, _)| callee == "core.vec.push")
            .count()
            == 3
    );
    assert!(
        calls
            .iter()
            .filter(|(callee, _, _)| callee == "core.vec.get")
            .count()
            == 3
    );
}

#[test]
fn internal_vec_crosses_project_and_authenticated_dependency_boundaries() {
    assert!(Command::new("clang")
        .arg("--version")
        .output()
        .unwrap()
        .status
        .success());
    assert!(Command::new("node")
        .arg("--version")
        .output()
        .unwrap()
        .status
        .success());
    let fixture = fixture();
    with_authenticated_project(&fixture.manifest(), |snapshot| {
        snapshot.check()?;
        assert_linked_vec(snapshot.entry_program(), "acme.vec.sum", ResolvedType::I64);
        assert_linked_vec(
            snapshot.entry_program(),
            "consumer.local.sum",
            ResolvedType::I64,
        );
        assert_linked_vec(snapshot.test_program(), "acme.vec.sum", ResolvedType::I64);
        for _ in 0..3 {
            assert_eq!(
                snapshot.execute_entry(&Default::default())?.outcome(),
                &ProjectExecutionOutcome::Returned(42)
            );
            assert_eq!(
                snapshot.execute_test(&Default::default())?.outcome(),
                &ProjectExecutionOutcome::Returned(42)
            );
        }
        let generated =
            codegen::emit_hir_c(snapshot.entry_program()).map_err(|error| vec![error])?;
        assert!(!generated.contains("memcpy(result, source"));
        for optimization in ["-O0", "-O2"] {
            compile_and_run_c(&generated, fixture.path(), optimization, "42");
        }
        let core =
            wasm::emit_resolved_module(snapshot.entry_program()).map_err(|error| vec![error])?;
        run_internal_wasm(&core, fixture.path(), 42);
        assert_eq!(snapshot.public_api_program().functions.len(), 1);
        assert_eq!(
            snapshot.public_api_program().functions[0].id.as_str(),
            "consumer.public"
        );
        snapshot.build_web_inline(wasm::MAX_PROJECT_WEB_BUILD_BYTES)?;
        Ok(())
    })
    .unwrap();
}

#[test]
fn vec_reaching_public_adapter_and_dependency_tamper_fail_before_execution() {
    let fixture = fixture();
    let manifest = std::fs::read_to_string(fixture.manifest()).unwrap();
    std::fs::write(
        fixture.manifest(),
        manifest.replace("web = [\"consumer.public\"]", "web = [\"consumer.main\"]"),
    )
    .unwrap();
    let errors = with_authenticated_project(&fixture.manifest(), |_| Ok(())).unwrap_err();
    assert!(errors.iter().any(|error| error.code == "SPX-W115"));

    std::fs::write(fixture.manifest(), MANIFEST).unwrap();
    let subject = fixture.path().join("vendor/acme-vec.subject.json");
    let tampered = std::fs::read_to_string(&subject)
        .unwrap()
        .replacen("1.0.0", "1.0.1", 1);
    std::fs::write(subject, tampered).unwrap();
    let errors = with_authenticated_project(&fixture.manifest(), |_| Ok(())).unwrap_err();
    assert!(errors.iter().any(|error| error.code == "SPX-J123"));
}
