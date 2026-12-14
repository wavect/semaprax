//! Project-route evidence for the Bounded Language Command I/O v1 borrowed-`str`
//! argument root.
//!
//! `arg_utf8(index)` produces a `borrow str` over the single invocation-owned
//! argument arena, and checked-HIR validation must authenticate that root for a
//! local binding. The linked single-module regressions in
//! `tests/useful_data/line_filter_project_v7.rs` reassemble the committed v7
//! sources by hand, so only a manifest-driven case pins the route the CLI
//! actually takes for `check`, `run`, and `test`.

use crate::command_fixture::{fixture, EXAMPLES, LINES};
use semaprax::project::{
    with_authenticated_project, ProjectExecutionOptions, ProjectExecutionOutcome,
};

#[test]
fn every_committed_spxgrep_manifest_admits_through_the_project_check_route() {
    for example in EXAMPLES {
        let project = fixture(example);
        with_authenticated_project(&project.manifest(), |snapshot| snapshot.check())
            .unwrap_or_else(|errors| {
                panic!("{example} must admit on the project route: {errors:?}")
            });
    }
}

#[test]
fn command_argument_projects_still_execute_their_declared_tests() {
    for example in EXAMPLES {
        let project = fixture(example);
        let execution = with_authenticated_project(&project.manifest(), |snapshot| {
            snapshot.execute_test(&ProjectExecutionOptions::default())
        })
        .unwrap_or_else(|errors| panic!("{example} must run its tests: {errors:?}"));
        assert_eq!(
            execution.outcome(),
            &ProjectExecutionOutcome::Returned(0),
            "{example}"
        );
    }
}

#[test]
fn a_mutable_command_argument_local_still_fails_closed_on_the_project_route() {
    let project = fixture(LINES);
    let app = project.path().join("src/app.spx");
    let source = std::fs::read_to_string(&app).unwrap();
    let hostile = source.replace(
        "let needle_text = arg_utf8(0usize);",
        "let mut needle_text = arg_utf8(0usize);",
    );
    assert_ne!(hostile, source, "the v7 app must bind arg_utf8 to a local");
    std::fs::write(&app, hostile).unwrap();
    let errors = with_authenticated_project(&project.manifest(), |snapshot| snapshot.check())
        .expect_err("a mutable borrowed-str command local must fail closed");
    assert!(
        errors.iter().any(|error| error.code == "SPX-T264"
            && error.message
                == "byte-slice alias `needle_text` must be immutable and cannot be reassigned"),
        "{errors:?}"
    );
}

#[test]
fn retained_hir_still_rejects_a_mutable_command_argument_alias_independently() {
    use semaprax::hir::{self, ResolvedExprKind, ResolvedStatement};
    let project = fixture(LINES);
    let mut program = with_authenticated_project(&project.manifest(), |snapshot| {
        snapshot.check()?;
        // `main` returns zero independently. The configured command is a
        // selected export, retained in the public API closure of this revision.
        Ok(snapshot.retain_revision().public_api_program().clone())
    })
    .unwrap();
    hir::validate(&program).unwrap();
    let function = program
        .functions
        .iter_mut()
        .find(|function| function.id.as_str() == "spxgrep-lines.run")
        .expect("the retained selected-export closure must contain its command");
    let ResolvedExprKind::Block { tail, .. } = &mut function.body.kind else {
        panic!("the checked command retains its block body");
    };
    let ResolvedExprKind::If { then_branch, .. } = &mut tail.kind else {
        panic!("the checked command retains its argument-count condition");
    };
    let ResolvedExprKind::Block { statements, .. } = &mut then_branch.kind else {
        panic!("the argument branch retains its checked bindings");
    };
    let mut changed = false;
    for statement in statements {
        let ResolvedStatement::Let {
            binding, mutable, ..
        } = statement
        else {
            continue;
        };
        if binding.name != "needle_text" {
            continue;
        }
        assert!(!*mutable);
        *mutable = true;
        changed = true;
    }
    assert!(
        changed,
        "the original command-argument binding must be changed"
    );
    let error = hir::validate(&program).unwrap_err();
    assert_eq!(error.code, "SPX-H006");
    assert_eq!(
        error.message,
        "borrowed-str local alias must be immutable and unprojected"
    );
}
