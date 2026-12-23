use super::*;
use crate::hir::{ResolvedFunction, ResolvedProgram};

/// A branch in an argument, a variant beside plain owners, and an append in a
/// loop: acquisition, slot numbers and block numbers all differ.
const SOURCE: &str = r#"module app.main;

@id("app.some")
fn some(a: string) -> Option<string>
{
    Option<string>::Some { value: a }
}

@id("app.show")
fn show(a: string, b: own Option<string>) -> i64
{
    string_len(a)
}

@id("app.two")
fn two(a: string, b: string) -> i64
{
    string_len(a) + string_len(b)
}

@id("app.branch")
fn branch(n: i64) -> i64
{
    two("a", if n == 1 { let q = "q"; string_concat(q, string_concat("b", "c")) } else { "z" })
}

@id("app.grow")
fn grow(n: i64) -> i64
{
    let mut text = "x";
    for i in 0..n {
        let twin = string_from_str(string_as_str(text));
        text += twin;
        0
    }
    string_len(text)
}

@id("main")
fn main() -> i64
{
    let plain = "x";
    let held = some("y");
    let late = "z";
    let n = string_len(late) + 1;
    show(plain, held) + n
}
"#;

fn program() -> ResolvedProgram {
    let checked = crate::check(SOURCE, "unplanned-release.spx").unwrap();
    let program = crate::hir::resolve(&checked).unwrap();
    crate::hir::validate(&program).unwrap();
    program
}

fn function<'a>(program: &'a ResolvedProgram, id: &str) -> &'a ResolvedFunction {
    let mut functions = program.functions.iter();
    functions.find(|item| item.id.as_str() == id).unwrap()
}

fn flags(actions: &[FinalizeAction]) -> Vec<LivenessFlagId> {
    actions.iter().map(|action| action.guard_flag).collect()
}

/// Whether `order` runs `vector` in the vector's own order.
fn honors(order: &[LivenessFlagId], vector: &[LivenessFlagId]) -> bool {
    let mut order = order.iter();
    vector.iter().all(|flag| order.any(|next| next == flag))
}

#[test]
fn the_order_honors_every_vector_of_the_plan_where_slot_numbers_do_not() {
    let program = program();
    let mut slot_numbers_differ = false;
    for function in &program.functions {
        let plan = &function.cleanup_plan;
        let order = flags(&plan.unplanned_release_order());
        let mut by_number = order.clone();
        by_number.sort_unstable();
        by_number.reverse();
        let distinct = by_number.iter().collect::<BTreeSet<_>>();
        assert_eq!(distinct.len(), order.len(), "{}", function.id);
        for exit in &plan.exits {
            let vector = flags(&exit.finalize_in_order);
            assert!(
                honors(&order, &vector),
                "{}: {order:?} {vector:?}",
                function.id
            );
            slot_numbers_differ |= !honors(&by_number, &vector);
        }
    }
    assert!(slot_numbers_differ);
}

/// The join has its own exit. The literals and the clone have none.
#[test]
fn only_an_operation_that_can_fail_has_a_planned_exit() {
    let program = program();
    let plan = &function(&program, "app.grow").cleanup_plan;
    let mut planned = 0;
    for block in &plan.blocks {
        for transition in &block.transitions {
            match transition {
                CleanupTransition::CallCommit { call, arguments } if arguments.len() == 2 => {
                    assert!(plan.operation_failure_exit(call, None).is_some());
                    planned += 1;
                }
                _ => {}
            }
        }
    }
    assert_eq!(planned, 1);
}

/// The order is read from the vectors: a forged one changes it. Replay refuses
/// that plan, so no backend sees it.
#[test]
fn a_forged_vector_moves_the_order_and_is_refused_by_replay() {
    let mut program = program();
    let at = (program.functions.iter())
        .position(|function| function.id.as_str() == "main")
        .unwrap();
    let plan = &mut program.functions[at].cleanup_plan;
    let exit = (plan.exits.iter())
        .max_by_key(|exit| exit.finalize_in_order.len())
        .unwrap();
    let pair = flags(&exit.finalize_in_order[..2]);
    assert!(honors(&flags(&plan.unplanned_release_order()), &pair));
    let total = plan.unplanned_release_order().len();

    // One forged vector contradicts the others: still every owner once.
    let id = exit.id.0 as usize;
    plan.exits[id].finalize_in_order.swap(0, 1);
    assert_eq!(plan.unplanned_release_order().len(), total);

    // All vectors forged alike: the order follows them.
    plan.exits[id].finalize_in_order.swap(0, 1);
    for exit in &mut plan.exits {
        let vector = flags(&exit.finalize_in_order);
        let place = |flag| vector.iter().position(|item| *item == flag);
        if let (Some(first), Some(second)) = (place(pair[0]), place(pair[1])) {
            exit.finalize_in_order.swap(first, second);
        }
    }
    let forged = flags(&plan.unplanned_release_order());
    assert!(honors(&forged, &[pair[1], pair[0]]));
    assert!(crate::hir::validate(&program).is_err());
}
