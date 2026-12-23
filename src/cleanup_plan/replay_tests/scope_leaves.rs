//! Hostile scope exits and loop paths that reach the replay without the
//! comparison with the rebuilt plan, which refuses them first in
//! `hir::validate`.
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

const LOOPS: &str = r#"module test.consecutive_loops;

@id("loops.main")
fn main() -> i64
{
    let word = "ab";
    let mut count = 0;
    loop { count += 1; if word == "k" { break; } if count > 3 { break; } }
    loop { let held = "h" + string_from_i64(count); count += string_len(held); if count > 9 { break; } }
    loop { count += 1; if word == "ab" { break; } count += 10 / count; }
    for i in 0..4 { if i == count { continue; } if count > 20 { break; } count += i; }
    count
}
"#;

fn swapped_targets(function: &ResolvedFunction) -> Vec<ResolvedFunction> {
    let edges = &function.cleanup_plan.edges;
    let mut plans = Vec::new();
    for (yes, taken) in edges.iter().enumerate() {
        let EdgeCondition::BooleanResult(site, true) = &taken.condition else {
            continue;
        };
        let refused = EdgeCondition::BooleanResult(site.clone(), false);
        for (no, other) in edges.iter().enumerate() {
            if other.from == taken.from && other.condition == refused {
                let mut hostile = function.clone();
                hostile.cleanup_plan.edges[yes].to = other.to;
                hostile.cleanup_plan.edges[no].to = taken.to;
                plans.push(hostile);
            }
        }
    }
    plans
}

fn dropped_transitions(function: &ResolvedFunction) -> Vec<ResolvedFunction> {
    let mut plans = Vec::new();
    for block in 0..function.cleanup_plan.blocks.len() {
        for transition in 0..function.cleanup_plan.blocks[block].transitions.len() {
            let mut hostile = function.clone();
            hostile.cleanup_plan.blocks[block]
                .transitions
                .remove(transition);
            plans.push(hostile);
        }
    }
    plans
}

fn dropped_finalizers(function: &ResolvedFunction) -> Vec<ResolvedFunction> {
    let mut plans = Vec::new();
    for exit in 0..function.cleanup_plan.exits.len() {
        for action in 0..function.cleanup_plan.exits[exit].finalize_in_order.len() {
            let mut hostile = function.clone();
            hostile.cleanup_plan.exits[exit]
                .finalize_in_order
                .remove(action);
            plans.push(hostile);
        }
    }
    plans
}

/// The comparison of joined paths with the typed body.
const COMPARED: &str = "cleanup CFG decision or ownership-event sequence disagrees with typed HIR";

/// Paths that left one loop on different ways join before the next (#2978).
/// Six swapped branches and seven dropped transitions reach the comparison of
/// the joined paths, which has to tell them from the typed body. The certificate
/// refuses the other four branches, each the condition of its loop. The flow of
/// ownership refuses the other transitions, and the exit check every finalizer.
#[test]
fn joined_loop_paths_still_refuse_every_changed_plan() {
    let parsed = crate::check(LOOPS, Path::new("consecutive-loops.spx")).unwrap();
    let program = hir::resolve(&parsed).unwrap();
    let function = function(&program, "loops.main");
    validate_structure(&program, &function).expect("canonical plan replays");
    let exits = "does not finalize its live region leaves in reverse initialization order";
    for (what, plans, compared, earlier) in [
        (
            "targets",
            swapped_targets(&function),
            6,
            &["loop certificate blocks do not match the condition branch and loop region"][..],
        ),
        (
            "transition",
            dropped_transitions(&function),
            7,
            &[
                "cleanup transfer reads a dead source leaf",
                "atomically consumes dead argument flag",
                "does not return its uniquely selected status",
                "loop certificate entry order differs from the replayed entry ownership",
                exits,
            ],
        ),
        ("finalizer", dropped_finalizers(&function), 0, &[exits]),
    ] {
        assert!(plans.len() > compared, "{what}: {}", plans.len());
        let mut reached = 0;
        for (index, hostile) in plans.iter().enumerate() {
            let Err(error) = validate_structure(&program, hostile) else {
                panic!("{what} {index} was accepted");
            };
            assert_eq!(error.code, "SPX-H006", "{what} {index}");
            let message = &error.message;
            if message.contains(COMPARED) {
                reached += 1;
            } else {
                assert!(
                    earlier.iter().any(|reason| message.contains(reason)),
                    "{what} {index}: {message}"
                );
            }
        }
        assert_eq!(reached, compared, "{what}");
    }
}
