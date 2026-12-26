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
    resolved(SOURCE)
}

fn resolved(source: &str) -> ResolvedProgram {
    let checked = crate::check(source, "unplanned-release.spx").unwrap();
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

fn orders(program: &ResolvedProgram, id: &str) -> RefusalOrders {
    RefusalOrders::of(program, function(program, id)).unwrap()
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
        let refusals = RefusalOrders::of(&program, function).unwrap();
        let order = flags(refusals.shared().expect("the vectors agree"));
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

/// The builder has to rebuild the plan of the function: a forged vector gets no
/// order. Replay refuses that plan too, so no backend sees it.
#[test]
fn a_forged_vector_gets_no_order_and_is_refused_by_replay() {
    let mut program = program();
    let at = (program.functions.iter())
        .position(|function| function.id.as_str() == "main")
        .unwrap();
    let plan = &mut program.functions[at].cleanup_plan;
    let exit = (plan.exits.iter_mut())
        .max_by_key(|exit| exit.finalize_in_order.len())
        .unwrap();
    exit.finalize_in_order.swap(0, 1);
    let refused = RefusalOrders::of(&program, &program.functions[at]);
    assert_eq!(refused.err().map(|error| error.code), Some("SPX-H006"));
    assert!(crate::hir::validate(&program).is_err());
}

/// Two variants live at different depths. The join behind `side` sorts them, so
/// the plan releases `inner` first before it and `outer` first behind it.
const OPPOSING: &str = include_str!("opposing_variants.spx");

/// An assignment gives the older vector away and takes it back, before and
/// behind loops. No join sorts anything here.
const RENEWED: &str = r#"module app.main;

@id("app.plain")
fn plain(n: i64) -> i64
{
    let mut a = vec_with_capacity<i64>(9usize);
    let mut b = vec_with_capacity<i64>(9usize);
    let early = "early";
    let mut i = 0;
    while i < n {
        i = i + 1;
        let inner = "inner";
        b = vec_push<i64>(b, string_len(inner));
        a = vec_push<i64>(a, i);
        let after = "after";
        i = i + string_len(after) - 5;
    }
    a = vec_push<i64>(a, 1);
    let late = "late";
    string_len(early) + string_len(late) + i64_from_usize(vec_len<i64>(a) + vec_len<i64>(b))
}

@id("app.leaving")
fn leaving(n: i64) -> i64
{
    let mut a = vec_with_capacity<i64>(9usize);
    let mut b = vec_with_capacity<i64>(9usize);
    let early = "early";
    a = vec_push<i64>(a, 1);
    let mut i = 0;
    while i < n {
        i = i + 1;
        let inner = "inner";
        if i == 7 { break; } else { }
        b = vec_push<i64>(b, string_len(inner));
    }
    let late = "late";
    string_len(early) + string_len(late) + i64_from_usize(vec_len<i64>(a) + vec_len<i64>(b))
}

@id("main")
fn main() -> i64
{
    plain(3) + leaving(3)
}
"#;

/// The builder's own exit is the oracle for each operation that can also fail in
/// the language: the noted owners are its vector and the arguments it took.
#[test]
fn a_noted_state_is_the_vector_of_the_exit_at_the_same_operation() {
    let mut compared = 0;
    for source in [SOURCE, OPPOSING, RENEWED] {
        let program = resolved(source);
        for function in &program.functions {
            let plan = &function.cleanup_plan;
            let refusals = RefusalOrders::of(&program, function).unwrap();
            for site in refusals.notes.keys() {
                let Some(exit) = plan.operation_failure_exit(site, None) else {
                    continue;
                };
                let Some(mut noted) = refusals.at(plan, site, None) else {
                    continue;
                };
                let vector = flags(&exit.finalize_in_order);
                noted.retain(|action| {
                    !matches!(&action.source.storage,
                        StorageId::CallArgument { call, .. } if call == site)
                        || vector.contains(&action.guard_flag)
                });
                assert_eq!(flags(&noted), vector, "{site}");
                compared += usize::from(vector.len() > 1);
            }
        }
    }
    assert!(compared > 10, "{compared}");
}

/// The vectors of these functions contradict each other, so each literal has the
/// state of its own place: behind the renewal `a` goes first.
#[test]
fn a_function_with_opposing_vectors_has_no_shared_order() {
    let program = resolved(OPPOSING);
    assert!(orders(&program, "main").shared().is_none());

    let program = resolved(RENEWED);
    for id in ["app.plain", "app.leaving"] {
        let refusals = orders(&program, id);
        assert!(refusals.shared().is_none(), "{id}");
        let plan = &function(&program, id).cleanup_plan;
        let vectors = |site: &str| {
            let action = |action: &FinalizeAction| match &action.source.storage {
                StorageId::Value(value) => Some(value.as_str().to_owned()),
                _ => None,
            };
            let site = (refusals.notes.keys())
                .find(|key| key.as_str().ends_with(site))
                .unwrap_or_else(|| panic!("{site}"));
            let order = refusals.at(plan, site, None).expect("a literal is noted");
            (order.iter().filter_map(action))
                .filter(|value| value.ends_with("body.s0") || value.ends_with("body.s1"))
                .map(|value| value.ends_with("body.s0"))
                .collect::<Vec<_>>()
        };
        assert_eq!(vectors("body.s2.value"), [false, true], "`early` in {id}");
        assert_eq!(vectors("body.s6.value"), [true, false], "`late` in {id}");
    }
}

#[test]
fn a_site_that_the_builder_does_not_lower_gets_no_order() {
    let program = resolved(OPPOSING);
    let plan = &function(&program, "main").cleanup_plan;
    let foreign = &function(&program, "app.fold").body.id;
    assert!(orders(&program, "main").at(plan, foreign, None).is_none());
}
