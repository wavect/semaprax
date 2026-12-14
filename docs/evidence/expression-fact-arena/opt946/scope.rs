//! Private probe attached only to disposable historical builds by scope.py.
use super::*;
use crate::bounded_output as ledger;
use crate::cleanup_plan::replay::{validate_program_context, MAX_REPLAY_WORK_UNITS};
use crate::scope_meter::{measure, Metrics};

fn complete(metrics: Metrics) {
    assert!(!metrics.invalid);
    assert_eq!(metrics.live, 0);
    assert_eq!(metrics.allocated, metrics.freed);
}

fn fixture() -> ResolvedProgram {
    let source = r#"module facts.scopes;
@id("leaf") fn leaf(n:i64)->i64 { n }
@id("nested") fn nested()->i64 { leaf(leaf(leaf(42))) }
@id("tiny") fn tiny()->i64 { 7 }
@id("main") fn main()->i64 { leaf(nested()) }
"#;
    crate::hir::resolve(&crate::check(source, "scopes.spx").unwrap()).unwrap()
}

fn setup<'a>(program: &'a ResolvedProgram, budget: &mut ReplayBudget) -> Backing<'a> {
    let function = &program.functions[0];
    budget.prepare_builder(function).unwrap();
    budget
        .reserve_bytes(function, Backing::ACQUISITION_BYTES, "scope acquisition")
        .unwrap();
    Backing::acquire(program, function, budget).unwrap()
}

fn warm<'a>(program: &'a ResolvedProgram, budget: &mut ReplayBudget) -> Backing<'a> {
    let mut owner = setup(program, budget);
    for function in &program.functions[..2] {
        let facts = with_backing(function, program, budget, &mut owner).unwrap();
        let Facts::Arena(arena) = &*facts else {
            panic!("ordinary route bypassed arena")
        };
        let calls = arena.entries().filter(|(_, fact)| fact.is_some()).count();
        assert_eq!(
            calls,
            if function.id.as_str() == "nested" {
                3
            } else {
                0
            }
        );
    }
    owner
}

type Storage = (usize, usize, usize, usize, usize, usize);
fn retained(owner: &Backing<'_>) -> Storage {
    let state = empty_backing(owner, 2);
    #[cfg(sparse_candidate)]
    assert!(state.5 >= 3);
    state
}
fn empty_backing(owner: &Backing<'_>, next: usize) -> Storage {
    assert_eq!(owner.next_function, next);
    let (arena, frames) = owner.empty.as_ref().unwrap();
    assert!(frames.iter().all(Option::is_none));
    assert!(arena.nodes.is_empty() && arena.root == NIL && arena.first == NIL);
    let (ptr, cap) = payload_state(arena);
    (
        arena.nodes.as_ptr() as usize,
        arena.nodes.capacity(),
        frames.as_ptr() as usize,
        frames.capacity(),
        ptr,
        cap,
    )
}

fn reject(
    program: &ResolvedProgram,
    budget: &mut ReplayBudget,
    owner: &mut Backing<'_>,
    reason: &str,
) {
    let before = retained(owner);
    let error = with_backing(&owner.program.functions[2], program, budget, owner)
        .err()
        .unwrap();
    assert_eq!(error.code, "SPX-H006");
    assert!(error.message.contains(reason), "{error:?}");
    assert_eq!(retained(owner), before);
}

fn scopes(program: &ResolvedProgram) {
    for case in ["expired", "nested", "budget", "program", "unwind"] {
        let mut held = None;
        let mut stored = None;
        let (_, overflow, _, first) = ledger::with_limit_usage_refusal(usize::MAX, || {
            held = Some(ReplayBudget::new());
            let budget = held.as_mut().unwrap();
            let mut owner = warm(program, budget);
            match case {
                "expired" => stored = Some(owner),
                "nested" => {
                    let (_, failed, paid, _) = ledger::with_limit_usage_refusal(1 << 20, || {
                        reject(program, budget, &mut owner, "another invocation");
                    });
                    assert!(!failed && paid == 0);
                    assert!(ledger::active_refused());
                    assert!(!ledger::reserve_active_required(0));
                }
                "budget" => {
                    let mut foreign = ReplayBudget::new();
                    foreign.prepare_builder(&program.functions[2]).unwrap();
                    reject(program, &mut foreign, &mut owner, "another invocation");
                }
                "program" => {
                    let other = fixture();
                    reject(&other, budget, &mut owner, "another typed program");
                }
                "unwind" => {
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        let _lease =
                            with_backing(&program.functions[2], program, budget, &mut owner)
                                .unwrap();
                        std::panic::resume_unwind(Box::new(()));
                    }));
                    assert!(result.is_err());
                    assert_eq!(owner.next_function, 3);
                    assert!(owner.empty.as_ref().unwrap().0.nodes.is_empty());
                    drop(with_backing(&program.functions[3], program, budget, &mut owner).unwrap());
                    assert_eq!(owner.next_function, 4);
                }
                _ => unreachable!(),
            }
        });
        if case == "expired" {
            let (_, failed, paid, _) = ledger::with_limit_usage_refusal(1 << 20, || {
                reject(
                    program,
                    held.as_mut().unwrap(),
                    stored.as_mut().unwrap(),
                    "another invocation",
                );
            });
            assert!(!failed && paid == 0);
        }
        assert_eq!(overflow, case == "nested");
        assert_eq!(first.map(|r| r.requested), (case == "nested").then_some(0));
        println!(
            "scope {case} overflow={overflow} first={:?}",
            first.map(|r| r.requested)
        );
    }
}

fn invoice(program: &ResolvedProgram, limit: usize, floor: usize) -> (bool, usize) {
    let (ok, failed, used, first) = ledger::with_limit_usage_refusal(limit, || {
        assert!(ledger::set_active_floor(floor));
        let (ok, metrics) = measure(|| validate_program_context(program).is_ok());
        complete(metrics);
        if limit == usize::MAX {
            println!("invocation {metrics:?}");
        }
        if ledger::active_refused() {
            assert!(!ledger::reserve_active_required(0));
        }
        ok
    });
    println!(
        "invocation limit={limit} floor={floor} ok={ok} failed={failed} used={used} first={:?}",
        first.map(|r| (r.requested, r.remaining, r.floor))
    );
    assert_eq!(ok, !failed);
    assert_eq!(first.is_some(), failed);
    (ok, used)
}

#[path = "alternating.rs"]
mod alternating;
#[path = "lookup.rs"]
mod lookup;
#[path = "status.rs"]
mod status;

pub(crate) fn scope_probe() {
    match std::env::args().nth(1).as_deref() {
        Some("--alternating") => return alternating::run(),
        Some("--lookup") => return lookup::run(),
        Some("--status") => return status::run(),
        None => (),
        Some(other) => panic!("unknown scope probe {other}"),
    }
    let program = fixture();
    crate::cleanup_plan::replay::selected_entry::selected_scope::run(&program);
    scopes(&program);
    duplicates();
    depth_boundaries(&program);
    producer_boundaries(&program);
    invocation_boundaries(&program);
}

fn invocation_boundaries(program: &ResolvedProgram) {
    let (ok, exact) = invoice(program, usize::MAX, 0);
    assert!(ok && exact > 0);
    for (limit, floor, success) in [
        (exact, 0, true),
        (exact + 1, 1, true),
        (exact - 1, 0, false),
        (exact, 1, false),
        (0, 0, false),
    ] {
        let (ok, used) = invoice(program, limit, floor);
        assert_eq!(ok, success);
        if ok {
            assert_eq!(used, exact);
        }
    }
}
#[cfg(sparse_candidate)]
fn payload_state(arena: &Arena<'_>) -> (usize, usize) {
    assert!(arena.payloads.is_empty());
    (arena.payloads.as_ptr() as usize, arena.payloads.capacity())
}
#[cfg(not(sparse_candidate))]
fn payload_state(_: &Arena<'_>) -> (usize, usize) {
    (0, 0)
}

fn compare_facts(arena: &Arena<'_>, oracle: &BTreeMap<ExpressionId, Option<CallFact<'_>>>) {
    assert_eq!(arena.len(), oracle.len());
    assert_eq!(arena.entries().count(), oracle.len());
    for ((key, fact), (reference_key, reference)) in arena.entries().zip(oracle) {
        assert_eq!(key, reference_key);
        match (fact, reference) {
            (Some(a), Some(b)) => {
                assert_eq!(a.callee, b.callee);
                assert_eq!(a.instance, b.instance);
                assert_eq!(a.arguments, b.arguments);
                assert_eq!(a.type_arguments, b.type_arguments);
            }
            (None, None) => (),
            _ => panic!("missing or fabricated call"),
        }
    }
}

fn produce(
    function: &ResolvedFunction,
    route: &str,
    local: usize,
    work: usize,
    oracle: &BTreeMap<ExpressionId, Option<CallFact<'_>>>,
) -> (bool, usize) {
    use super::super::super::{paid_arena, with_budget};
    let mut budget = if route == "ordinary" {
        ReplayBudget::new()
    } else {
        match ReplayBudget::with_physical(function, local) {
            Ok(budget) => budget,
            Err(_) => return (false, 0),
        }
    };
    assert!(work <= budget.remaining);
    budget.remaining = work;
    let result = if route == "selected" {
        paid_arena(function, &mut budget).ok()
    } else {
        with_budget(function, &mut budget).ok()
    };
    let used = work - budget.remaining;
    if let Some(facts) = result {
        let Facts::Arena(arena) = facts else {
            panic!("expected full producer")
        };
        compare_facts(&arena, oracle);
        let calls = arena.entries().filter(|(_, fact)| fact.is_some()).count();
        let expected = match function.id.as_str() {
            "nested" => 3,
            "single" => 1,
            "main" => 2,
            _ => 0,
        };
        assert_eq!(calls, expected);
        (true, used)
    } else {
        (false, used)
    }
}

fn producer_boundaries(program: &ResolvedProgram) {
    for function in &program.functions {
        let oracle = super::super::super::expression_facts(function).unwrap();
        for route in ["ordinary", "legacy", "selected"] {
            let run = |cap, floor, local, work| {
                ledger::with_limit_usage_refusal(cap, || {
                    assert!(ledger::set_active_floor(floor));
                    let (result, metrics) =
                        measure(|| produce(function, route, local, work, &oracle));
                    complete(metrics);
                    if work == MAX_REPLAY_WORK_UNITS {
                        println!("allocation {} {route} {metrics:?}", function.id.as_str());
                    }
                    if ledger::active_refused() {
                        assert!(!ledger::reserve_active_required(0));
                    }
                    result
                })
            };
            let ((ok, work), failed, exact, first) =
                run(usize::MAX, 0, usize::MAX, MAX_REPLAY_WORK_UNITS);
            assert!(ok && !failed && first.is_none() && exact > 0 && work > 0);
            println!(
                "producer {} {route} exact={exact} work={work}",
                function.id.as_str()
            );
            for (cap, floor, success) in [
                (exact, 0, true),
                (exact + 1, 1, true),
                (exact - 1, 0, false),
                (exact, 1, false),
                (0, 0, false),
            ] {
                let ((ok, _), failed, used, first) = run(cap, floor, usize::MAX, work);
                assert_eq!(ok, success, "{route} cap={cap} floor={floor}");
                assert_eq!(failed, !success);
                assert_eq!(first.is_some(), !success);
                if success {
                    assert_eq!(used, exact);
                }
            }
            for short in 0..work {
                let ((ok, _), failed, _, _) = run(usize::MAX, 0, usize::MAX, short);
                assert!(!ok && !failed, "{route} short={short} work={work}");
            }
            if route != "ordinary" {
                for local in [0, exact - 1, exact] {
                    let ((ok, _), _, _, _) = run(usize::MAX, 0, local, work);
                    assert_eq!(ok, local == exact, "{route} local={local}");
                }
            }
        }
    }
}

// Duplicate both a call key and a non-call key after an earlier lease
// populated the reusable backing. No failed producer may return an arena.
fn duplicates() {
    for index in [1, 2] {
        let mut program = fixture();
        let duplicate = program.functions[index].body.clone();
        program.functions[index].ensures.push(duplicate);
        let function = &program.functions[index];
        let error = super::super::super::expression_facts(function)
            .err()
            .unwrap();
        let (_, failed, _, first) = ledger::with_limit_usage_refusal(usize::MAX, || {
            let mut budget = ReplayBudget::new();
            let mut owner = setup(&program, &mut budget);
            for f in &program.functions[..index] {
                drop(with_backing(f, &program, &mut budget, &mut owner).unwrap());
            }
            let actual = with_backing(function, &program, &mut budget, &mut owner)
                .err()
                .unwrap();
            assert_eq!(actual.code, error.code);
            assert_eq!(actual.message, error.message);
            assert!(owner.empty.is_none());
            assert_eq!(owner.next_function, index);
        });
        assert!(!failed && first.is_none());
        println!("duplicate {} {}", function.id.as_str(), error.code);
    }
}

// Raw collector inputs only. The parser and verifier do not admit arbitrary depth.
fn depth_boundaries(program: &ResolvedProgram) {
    use super::super::super::{errors::EngineError, expression_facts, paid_arena, with_budget};
    let template = program
        .functions
        .iter()
        .find(|f| f.id.as_str() == "main")
        .unwrap();
    let ResolvedExprKind::Block { tail, .. } = &template.body.kind else {
        panic!("block")
    };
    for depth in [513, 514, 515] {
        for duplicate in [false, true] {
            let mut function = template.clone();
            // The two innermost calls are leaf(nested()). A repeated deepest
            // ID is visible at 514 and unreachable at 515.
            let mut root = tail.as_ref().clone();
            let ResolvedExprKind::Call { args, .. } = &root.kind else {
                panic!("call")
            };
            let deepest = args[0].id.clone();
            for level in 3..=depth {
                let mut next = template.body.clone();
                next.id = if level == depth && duplicate {
                    deepest.clone()
                } else {
                    ExpressionId::from_owned(format!("depth.{level}"))
                };
                let ResolvedExprKind::Block { tail, .. } = &mut next.kind else {
                    unreachable!()
                };
                **tail = root;
                root = next;
            }
            function.body = root;
            let oracle = expression_facts(&function);
            let expected = if depth > 514 {
                "depth"
            } else if duplicate {
                "duplicate"
            } else {
                "ok"
            };
            match &oracle {
                Ok(facts) => {
                    assert_eq!(expected, "ok");
                    assert_eq!(facts.len(), depth);
                }
                Err(e) if expected == "depth" => {
                    assert!(e.message.contains("exceeds the admitted depth"))
                }
                Err(e) => {
                    assert_eq!(expected, "duplicate");
                    assert!(e.message.contains("is repeated"));
                }
            }
            for route in ["ordinary", "legacy", "selected"] {
                let ((work, metrics), failed, exact, first) =
                    ledger::with_limit_usage_refusal(usize::MAX, || {
                        measure(|| {
                            let mut budget = if route == "ordinary" {
                                ReplayBudget::new()
                            } else {
                                ReplayBudget::with_physical(&function, usize::MAX).unwrap()
                            };
                            let result = if route == "selected" {
                                paid_arena(&function, &mut budget).map_err(|error| {
                                    let EngineError::Fact(receipt) = error else {
                                        panic!("expected fact refusal")
                                    };
                                    assert_eq!(receipt.source, function.body.id);
                                    assert_eq!(
                                        receipt.expression.as_ref(),
                                        (expected == "duplicate").then_some(&deepest)
                                    );
                                    receipt.legacy(&function)
                                })
                            } else {
                                with_budget(&function, &mut budget)
                            };
                            match (result, &oracle) {
                                (Ok(Facts::Arena(arena)), Ok(reference)) => {
                                    compare_facts(&arena, reference);
                                }
                                (Err(actual), Err(reference)) => {
                                    assert_eq!(actual.code, reference.code);
                                    assert_eq!(actual.message, reference.message);
                                }
                                _ => panic!("depth {depth} duplicate {duplicate} route {route}"),
                            }
                            MAX_REPLAY_WORK_UNITS - budget.remaining
                        })
                    });
                complete(metrics);
                assert!(!failed && first.is_none() && exact > 0 && work > 0);
                println!("boundary {depth} {duplicate} {route} {expected} work={work} exact={exact} {metrics:?}");
            }
        }
    }
}
