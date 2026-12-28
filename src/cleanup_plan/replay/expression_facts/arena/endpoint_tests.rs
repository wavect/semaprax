//! #3309. Compare the changed physical roles, separately from the whole
//! invocation ledger. The old carriers retain the independent parent field.
use super::*;
use crate::test_allocation_observer::measure;
use physical_storage::{PhysicalRefusal, PhysicalReservation};
use std::mem::size_of;

#[allow(dead_code, reason = "exact pre-3309 layout witness")]
struct Previous {
    key: ExpressionId,
    len: usize,
    parent: usize,
    before: usize,
    after: usize,
    side: Ordering,
    found: bool,
    prefix: usize,
    work: usize,
}

#[allow(dead_code, reason = "exact pre-3309 enclosing layout witness")]
struct PreviousArena<'hir> {
    nodes: Vec<Node<'hir>>,
    shared_prefix: (usize, usize),
    pending: std::cell::RefCell<Option<Previous>>,
    insertion_failed: std::cell::Cell<bool>,
    root: usize,
    first: usize,
}

fn previous_preparation() -> usize {
    4 * size_of::<Previous>()
        + 2 * size_of::<Result<(), Diagnostic>>()
        + 2 * size_of::<(&PreviousArena<'_>, &ExpressionId)>()
        + 4 * size_of::<&[u8]>()
        + 12 * size_of::<usize>()
        + 2 * size_of::<Ordering>()
        + 2 * size_of::<&mut capacity::FactCapacity<'_, '_>>()
        + 2 * size_of::<Result<(), errors::EngineError>>()
}

fn program() -> ResolvedProgram {
    let source = r#"module endpoint;
@id("endpoint.plus") fn plus(n: i64) -> i64 { n + 1 }
@id("endpoint.main") fn main() -> i64 { plus(3) }"#;
    crate::hir::resolve(&crate::check(source, "endpoint.spx").unwrap()).unwrap()
}

// A selected physical loan, including the first actual node allocation.
// Refuse at the preparation frontier, before publication of the endpoint.
fn first(function: &ResolvedFunction, limit: usize, paying: bool, success: bool) -> usize {
    let mut physical = PhysicalReservation::new(limit);
    let mut budget = ReplayBudget::unobserved();
    if paying {
        budget.payer = AllocationPayer::SelectedReservation;
    }
    let key = &function.body.id;
    {
        let mut capacity =
            capacity::FactCapacity::with_payer(function, capacity::Payer::Selected(&mut physical))
                .unwrap();
        let mut arena = Arena::new(&mut capacity).unwrap();
        arena.reserve_next(&mut capacity).unwrap();
        let start = budget.remaining;
        let result = arena.prepare_insert_work_with_capacity::<errors::Selected>(
            function,
            key,
            &mut budget,
            &mut capacity,
        );
        assert_eq!(result.is_ok(), success);
        if success {
            // Empty search: authority, prefix, append/repair including selection.
            assert_eq!(start - budget.remaining, 8 + 7 + 54);
            assert!(arena.pending.borrow().is_some());
        } else {
            assert!(arena.pending.borrow().is_none());
            assert!(arena.insert(key.clone(), None, &mut capacity).is_err());
            assert_eq!(arena.len(), 0);
        }
    }
    if !success {
        assert_eq!(physical.reserve(0), Err(PhysicalRefusal::LocalLimit));
    }
    physical.charged()
}

#[test]
fn endpoint_layout_old_invoice_and_selected_exact_short_sticky() {
    let word = size_of::<usize>();
    let old = (size_of::<Previous>(), size_of::<PreviousArena<'_>>());
    let now = (size_of::<PreparedInsertion>(), size_of::<Arena<'_>>());
    assert_eq!(old, (8 * word, 17 * word));
    assert_eq!(now, (7 * word, 16 * word));
    let program = program();
    let function = &program.functions[0];
    let fixed = size_of::<capacity::FactCapacity<'_, '_>>()
        + size_of::<[FactFrame<'_>; 514]>()
        + size_of::<Node<'_>>();
    let previous = fixed + old.1 + previous_preparation();
    let current = first(function, usize::MAX, true, true);
    assert_eq!(first(function, usize::MAX, false, true), fixed + now.1);
    assert_eq!(previous - current, 5 * word);
    assert_eq!(first(function, current, true, true), current);
    assert_eq!(first(function, current - 1, true, false), fixed + now.1);
    eprintln!("ENDPOINT first old={old:?} now={now:?} previous={previous} current={current}");
}

#[test]
fn endpoint_noncall_neighbours_duplicates_and_foreign_owner() {
    let program = program();
    let function = &program.functions[0];
    let mut physical = PhysicalReservation::new(usize::MAX);
    let mut capacity =
        capacity::FactCapacity::with_payer(function, capacity::Payer::Selected(&mut physical))
            .unwrap();
    let mut arena = Arena::new(&mut capacity).unwrap();
    let mut budget = ReplayBudget::unobserved();
    for name in ["d", "b", "f", "c", "e", "a", "g"] {
        let key = ExpressionId::from_owned(name.into());
        arena.reserve_next(&mut capacity).unwrap();
        for expected in [true, false] {
            arena
                .prepare_insert_work_with_capacity::<errors::Selected>(
                    function,
                    &key,
                    &mut budget,
                    &mut capacity,
                )
                .unwrap();
            let work = capacity.remaining_arena_work();
            assert_eq!(
                arena.insert(key.clone(), None, &mut capacity).unwrap(),
                expected
            );
            if name == "d" && expected {
                assert_eq!(work - capacity.remaining_arena_work(), 18 + 7 + 4);
                assert_eq!(arena.nodes[arena.root].parent, NIL);
            }
            assert!(arena.balanced());
        }
    }
    let key = ExpressionId::from_owned("c".into());
    arena
        .prepare_insert_work_with_capacity::<errors::Selected>(
            function,
            &key,
            &mut budget,
            &mut capacity,
        )
        .unwrap();
    let foreign = ExpressionId::from_owned("c".into());
    assert!(arena.insert(foreign, None, &mut capacity).is_err());
    assert!(arena.insert(key, None, &mut capacity).is_err());
    assert_eq!(arena.len(), 7);
    assert!(arena
        .entries()
        .map(|(key, fact)| {
            assert!(fact.is_none());
            key.as_str()
        })
        .eq(["a", "b", "c", "d", "e", "f", "g"]));
}

#[test]
fn endpoint_cold_and_reused_backing_through_drop() {
    let program = program();
    let function = &program.functions[0];
    let actual_preparation =
        first(function, usize::MAX, true, true) - first(function, usize::MAX, false, true);
    let run = |limit| {
        let ((result, metrics), exhausted, paid, refusal) =
            crate::bounded_output::with_limit_usage_refusal(limit, || {
                let collect = || -> Result<[usize; 2], Diagnostic> {
                    let mut budget = ReplayBudget::new();
                    let first = &program.functions[0];
                    budget.prepare_builder(first)?;
                    budget.reserve_bytes(
                        first,
                        invocation::Backing::ACQUISITION_BYTES,
                        "endpoint acquisition",
                    )?;
                    let mut owner = invocation::Backing::acquire(&program, first, &mut budget)?;
                    let mut counts = [0; 2];
                    for (function, count) in program.functions.iter().zip(&mut counts) {
                        let lease =
                            invocation::with_backing(function, &program, &mut budget, &mut owner)?;
                        let Facts::Arena(arena) = &*lease else {
                            panic!("expected expression arena");
                        };
                        assert!(arena.balanced());
                        *count = arena.len();
                        assert_eq!(arena.entries().count(), *count);
                    }
                    Ok(counts)
                };
                measure(|| collect().ok())
            });
        assert!(!metrics.invalid);
        assert_eq!(metrics.live, 0);
        assert_eq!(metrics.allocated, metrics.freed);
        assert_eq!(exhausted, refusal.is_some());
        assert_eq!(result.is_none(), exhausted);
        if let Some(counts) = result {
            assert!(counts.into_iter().all(|n| n > 0));
            assert!(metrics.allocated <= paid);
            // Isolate only changed construction roles, without claiming a
            // complete old invocation invoice or backing allocation savings.
            for (phase, count) in ["cold", "reuse"].into_iter().zip(counts) {
                let prior = size_of::<PreviousArena<'_>>() + count * previous_preparation();
                let now = size_of::<Arena<'_>>() + count * actual_preparation;
                assert_eq!(prior - now, (1 + 4 * count) * size_of::<usize>());
                eprintln!("ENDPOINT {phase} rows={count} roles={prior}->{now}");
            }
            eprintln!("ENDPOINT invocation paid={paid} {metrics:?}");
        }
        (exhausted, paid)
    };
    let (exhausted, exact) = run(usize::MAX);
    assert!(!exhausted);
    assert_eq!(run(exact), (false, exact));
    assert!(run(exact - 1).0);
    assert!(run(0).0);
}

#[test]
fn endpoint_previous_complete_producer_is_byte_bound() {
    use sha2::{Digest, Sha256};
    let mut previous = include_str!("../arena.rs")
        .strip_suffix("\n#[cfg(test)]\nmod endpoint_tests;\n")
        .unwrap()
        .to_owned();
    for (count, current, old) in [
        (
            1,
            "    len: usize,\n    before: usize,",
            "    len: usize,\n    parent: usize,\n    before: usize,",
        ),
        (
            2,
            "            len: self.nodes.len(),\n            before,",
            "            len: self.nodes.len(),\n            parent,\n            before,",
        ),
        (
            2,
            "n.checked_add(54)) // includes one endpoint selection",
            "n.checked_add(53))",
        ),
        (
            1,
            "        } else if on_left {",
            "        } else if side == Ordering::Less {",
        ),
        (
            1,
            r#"        // The last descent set after on Less and before on Greater.
        // Equal here means an empty tree, with both endpoints NIL. Pay
        // one selection plus the original three append/link visits. The
        // bool replaces the old local Ordering in the prepaid frame.
        capacity.arena_work(4)?;
        let before = prepared.before;
        let after = prepared.after;
        let on_left = prepared.side == Ordering::Less;
        let parent = if on_left { after } else { before };"#,
            r#"        let (parent, before, after, side) = (
            prepared.parent,
            prepared.before,
            prepared.after,
            prepared.side,
        );
        capacity.arena_work(3)?;"#,
        ),
    ] {
        assert_eq!(previous.matches(current).count(), count);
        previous = previous.replace(current, old);
    }
    assert_eq!(
        format!(
            "{:x}",
            crate::digest_hex::LowerHex(Sha256::digest(previous.as_bytes()))
        ),
        "7e630a44b48fa76280525253d6289a90ee45806b14e2bc69054555adcfb33071"
    );
}
