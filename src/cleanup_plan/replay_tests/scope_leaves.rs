//! Hostile scope-exit plans that reach the replay without the comparison with
//! the rebuilt plan, which refuses them first in `hir::validate`.
use super::*;
use crate::cleanup_plan::{CleanupRegionId, ExitContinuation};

const RENEWED: &str = r#"module test.scope_leaves;

@id("scope.main")
fn main() -> i64
{
    let word = "ab";
    let mut names = vec_with_capacity<string>(3usize);
    let mut total = 0;
    for i in 0..3 {
        names = vec_push<string>(names, "k" + string_from_i64(i));
        total += 12 / (5 - i) + string_len(word);
    }
    total
}
"#;

fn fixture() -> (ResolvedProgram, ResolvedFunction) {
    let parsed = crate::check(RENEWED, Path::new("scope-leaves.spx")).unwrap();
    let program = hir::resolve(&parsed).unwrap();
    let function = function(&program, "scope.main");
    validate_structure(&program, &function).expect("canonical plan replays");
    (program, function)
}

fn refused(program: &ResolvedProgram, function: &ResolvedFunction, reason: &str) {
    let error = validate_structure(program, function).unwrap_err();
    assert_eq!(error.code, "SPX-H006");
    assert!(
        error.message.contains("failed independent replay") && error.message.contains(reason),
        "{error:?}"
    );
}

/// `replay_exit` finds the flags that leave through the storages of the leaving
/// regions. A leaf outside every region would never leave, so
/// `validate_regions` has to refuse it before any path runs.
#[test]
fn a_leaf_outside_every_region_never_reaches_a_scope_exit() {
    let (program, function) = fixture();
    let mut forged = 0;
    for region in 0..function.cleanup_plan.regions.len() {
        for slot in 0..function.cleanup_plan.regions[region].slots.len() {
            let mut hostile = function.clone();
            hostile.cleanup_plan.regions[region].slots.remove(slot);
            refused(
                &program,
                &hostile,
                "storage not assigned to exactly one region",
            );
            forged += 1;
        }
    }
    assert!(forged > 1);
}

#[test]
fn a_scope_exit_into_an_unknown_region_is_refused() {
    let (program, function) = fixture();
    for exit in 0..function.cleanup_plan.exits.len() {
        let mut hostile = function.clone();
        hostile.cleanup_plan.exits[exit]
            .leaves_regions
            .push(CleanupRegionId(9999));
        refused(&program, &hostile, "exit");
    }
}

/// The renewed vector keeps its place below the text created for its value.
#[test]
fn a_failure_after_a_renewal_has_one_release_order() {
    let (program, function) = fixture();
    let mut forged = 0;
    for exit in 0..function.cleanup_plan.exits.len() {
        let mut hostile = function.clone();
        let forged_exit = &mut hostile.cleanup_plan.exits[exit];
        if forged_exit.finalize_in_order.len() < 2
            || !matches!(
                forged_exit.continuation,
                ExitContinuation::ReturnFailure { .. }
            )
        {
            continue;
        }
        forged_exit.finalize_in_order.swap(0, 1);
        refused(&program, &hostile, "reverse initialization order");
        forged += 1;
    }
    assert!(forged > 0);
}
