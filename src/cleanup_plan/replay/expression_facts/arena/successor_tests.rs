//! Isolated successor experiment. Both production collectors supply complete
//! rows. Replay just vector growth, publication of the ordered links and one
//! entries walk per lease. AVL topology is copied, not rebuilt or repriced.
use super::*;
use crate::cleanup_plan::replay::expression_facts::with_budget;
use crate::test_allocation_observer::{measure, Metrics};
use physical_storage::{PhysicalRefusal, PhysicalReservation};
use std::mem::size_of;

struct Narrow<'hir> {
    key: ExpressionId,
    fact: Option<CallFact<'hir>>,
    left: usize,
    right: usize,
    parent: usize,
    next: u32,
    height: u8,
}

// FactCapacity starts at MAX_REPLAY_WORK_UNITS. All three insertion paths
// (prepared, fallback, before-prefix) spend at least arena_work(3) before
// every push. A new lease starts empty even when it retains the allocation.
const MAX_ROWS: usize = MAX_REPLAY_WORK_UNITS / 3;
const _: () = assert!(MAX_ROWS < u32::MAX as usize);

fn links(index: usize, after: usize) -> Option<(u32, u32)> {
    if index >= MAX_ROWS || (after != NIL && after >= index) {
        return None;
    }
    let next = if after == NIL {
        u32::MAX
    } else {
        u32::try_from(after).ok()?
    };
    Some((u32::try_from(index).ok()?, next))
}

fn decode(link: u32) -> usize {
    if link == u32::MAX {
        NIL
    } else {
        link as usize
    }
}

#[test]
fn successor_checks_publication_bound_and_distinct_nil() {
    assert_eq!(links(0, NIL), Some((0, u32::MAX)));
    assert_eq!(decode(u32::MAX), NIL);
    let last = MAX_ROWS - 1;
    let (own, after) = links(last, last - 1).unwrap();
    assert_eq!((decode(own), decode(after)), (last, last - 1));
    assert_eq!(links(last, last), None);
    assert_eq!(links(MAX_ROWS, NIL), None);
    assert_eq!(links(u32::MAX as usize, NIL), None);
    assert_eq!(links(NIL, 0), None);
}

// Hold the same actual pre-order inputs and derive insertion neighbours
// independently by key order on the already-published prefix. This harness
// directory stays outside both windows, as do the original collector rows.
struct Input<'hir> {
    arena: Arena<'hir>,
    neighbours: Vec<(usize, usize)>,
}

fn input(function: &ResolvedFunction, selected: bool) -> Input<'_> {
    let (arena, refused, paid) = crate::bounded_output::with_limit_usage(usize::MAX, || {
        let mut budget = ReplayBudget::new();
        if selected {
            budget.payer = AllocationPayer::SelectedReservation;
            budget.physical = Some(Box::new(PhysicalReservation::new(usize::MAX)));
        }
        let Facts::Arena(arena) = with_budget(function, &mut budget).unwrap() else {
            panic!("expected the paid expression arena");
        };
        assert!(arena.balanced());
        if selected {
            assert!(budget.physical.as_ref().unwrap().charged() > 0);
        }
        arena
    });
    assert!(!refused && paid > 0);
    let mut keys = std::collections::BTreeMap::<ExpressionId, usize>::new();
    let mut neighbours = Vec::new();
    for (i, node) in arena.nodes.iter().enumerate() {
        let before = keys
            .range(..node.key.clone())
            .next_back()
            .map_or(NIL, |(_, &i)| i);
        let after = keys
            .range(node.key.clone()..)
            .next()
            .map_or(NIL, |(_, &i)| i);
        assert!(keys.insert(node.key.clone(), i).is_none());
        neighbours.push((before, after));
    }
    Input { arena, neighbours }
}

// Explicit candidate control model, not an attribution of production debit.
// In addition to actual backing, pay both sides of the checked index pair
// and each widening, including their separate reservation calls. No offsets
// against the baseline AVL work, node account, or iterator are assumed.
const PAYMENT: usize = 2 * size_of::<(&mut PhysicalReservation, usize)>()
    + 2 * size_of::<Result<(), PhysicalRefusal>>();
const PUBLISH: usize =
    PAYMENT + 2 * size_of::<(usize, usize)>() + 2 * size_of::<Option<(u32, u32)>>();
const READ: usize = PAYMENT + 2 * size_of::<u32>() + 2 * size_of::<usize>();

trait Row<'hir>: Sized {
    fn append(
        rows: &mut Vec<Self>,
        node: &Node<'hir>,
        before: usize,
        after: usize,
        payer: &mut PhysicalReservation,
    ) -> Result<(), PhysicalRefusal>;
    fn check(
        &self,
        node: &Node<'hir>,
        payer: &mut PhysicalReservation,
    ) -> Result<usize, PhysicalRefusal>;
}

macro_rules! row {
    ($name:ident, $publish:expr, $read:expr) => {
        impl<'hir> Row<'hir> for $name<'hir> {
            fn append(
                rows: &mut Vec<Self>,
                node: &Node<'hir>,
                before: usize,
                after: usize,
                payer: &mut PhysicalReservation,
            ) -> Result<(), PhysicalRefusal> {
                let (index, next) = ($publish)(rows.len(), after, payer)?;
                rows.push(Self {
                    key: node.key.clone(),
                    fact: node.fact.clone(),
                    left: node.left,
                    right: node.right,
                    parent: node.parent,
                    next,
                    height: node.height,
                });
                if before != NIL {
                    rows[before].next = index;
                }
                Ok(())
            }

            fn check(
                &self,
                node: &Node<'hir>,
                payer: &mut PhysicalReservation,
            ) -> Result<usize, PhysicalRefusal> {
                assert_eq!(self.key, node.key);
                assert_eq!(
                    (self.left, self.right, self.parent, self.height),
                    (node.left, node.right, node.parent, node.height)
                );
                match (&self.fact, &node.fact) {
                    (None, None) => {}
                    (Some(a), Some(b)) => {
                        assert_eq!(a.callee, b.callee);
                        assert_eq!(a.instance, b.instance);
                        assert_eq!(a.arguments, b.arguments);
                        assert_eq!(a.type_arguments, b.type_arguments);
                    }
                    _ => panic!("changed fact presence"),
                }
                ($read)(self.next, payer)
            }
        }
    };
}

row!(
    Node,
    |i, after, _| Ok::<_, PhysicalRefusal>((i, after)),
    |next, _| Ok(next)
);
row!(
    Narrow,
    |i, after, payer: &mut PhysicalReservation| {
        payer.reserve(PUBLISH)?;
        Ok::<_, PhysicalRefusal>(links(i, after).unwrap())
    },
    |next, payer: &mut PhysicalReservation| {
        payer.reserve(READ)?;
        Ok(decode(next))
    }
);

fn replay<'hir, T: Row<'hir>>(
    inputs: &[&Input<'hir>],
    payer: &mut PhysicalReservation,
) -> Result<(), PhysicalRefusal> {
    let mut rows = Vec::new();
    for input in inputs {
        let mut first = NIL;
        for (node, &(before, after)) in input.arena.nodes.iter().zip(&input.neighbours) {
            payer.reserve(0)?;
            if rows.len() == rows.capacity() {
                let target =
                    physical_storage::replay_growth_capacity(rows.capacity(), rows.len() + 1)
                        .unwrap();
                payer.reserve_array::<T>(target)?;
                let mut replacement = Vec::new();
                replacement.try_reserve_exact(target).unwrap();
                assert_eq!(replacement.capacity(), target);
                replacement.append(&mut rows);
                rows = replacement;
            }
            T::append(&mut rows, node, before, after, payer)?;
            if before == NIL {
                first = rows.len() - 1;
            }
        }
        assert_eq!(rows.len(), input.arena.len());
        assert_eq!(first, input.arena.first);
        let mut at = first;
        for (key, _) in input.arena.entries() {
            let node = &input.arena.nodes[at];
            assert_eq!(key, &node.key);
            at = rows[at].check(node, payer)?;
            assert_eq!(at, node.next);
        }
        assert_eq!(at, NIL);
        rows.clear();
    }
    Ok(())
}

fn observe<'hir, T: Row<'hir>>(inputs: &[&Input<'hir>], controls: usize) -> (usize, Metrics) {
    let last = inputs
        .iter()
        .map(|x| x.arena.len())
        .max()
        .unwrap()
        .next_power_of_two();
    let backing = (2 * last - 1) * size_of::<T>();
    let exact = backing + controls;
    let mut complete = None;
    for limit in [exact, exact - 1, 0] {
        let ((result, metrics), refused, paid) =
            crate::bounded_output::with_limit_usage(limit, || {
                measure(|| {
                    let mut payer = PhysicalReservation::new(usize::MAX);
                    let result = replay::<T>(inputs, &mut payer);
                    if result.is_err() {
                        assert_eq!(payer.reserve(0), Err(PhysicalRefusal::EnclosingBudget));
                    }
                    result
                })
            });
        assert!(!metrics.invalid);
        assert_eq!(metrics.live, 0);
        assert_eq!(metrics.freed, metrics.allocated);
        assert_eq!(metrics.reallocations, 0);
        assert!(metrics.allocated <= paid);
        assert_eq!(refused, limit != exact);
        if limit == exact {
            result.unwrap();
            assert_eq!(paid, exact);
            assert_eq!(metrics.allocated, backing);
            assert_eq!(metrics.highwater, (last + last / 2) * size_of::<T>());
            complete = Some(metrics);
        } else {
            assert_eq!(result, Err(PhysicalRefusal::EnclosingBudget));
        }
    }
    (exact, complete.unwrap())
}

#[test]
fn successor_order_payload_and_paid_replacement_through_drop() {
    let nested = (0..24).fold("1".to_owned(), |body, _| format!("id({body})"));
    let source = format!(
        r#"module successor.facts;
@id("plain") fn id(x:i64)->i64 {{ x }}
@id("dense") fn dense()->i64 {{ {nested} }}
@id("mixed") fn main()->i64 {{ let x = id(4); id(x) + dense() }}
"#
    );
    let program = crate::hir::resolve(&crate::check(&source, "successor.spx").unwrap()).unwrap();
    let get = |id: &str| {
        program
            .functions
            .iter()
            .find(|f| f.id.as_str() == id)
            .unwrap()
    };
    let wide_bytes = size_of::<Node<'_>>();
    let narrow_bytes = size_of::<Narrow<'_>>();
    eprintln!(
        "OPT3285 bits={} row={wide_bytes}->{narrow_bytes} publish={PUBLISH} read={READ}",
        usize::BITS
    );
    for selected in [false, true] {
        let plain = input(get("plain"), selected);
        let dense = input(get("dense"), selected);
        let mixed = input(get("mixed"), selected);
        assert!(plain.arena.nodes.iter().all(|n| n.fact.is_none()));
        let calls = dense
            .arena
            .nodes
            .iter()
            .filter(|n| n.fact.is_some())
            .count();
        assert_eq!(calls, 24);
        for (name, inputs) in [
            ("plain", vec![&plain]),
            ("dense", vec![&dense]),
            ("mixed", vec![&mixed]),
            ("reuse", vec![&plain, &dense, &mixed, &plain, &dense]),
        ] {
            let n = inputs.iter().map(|x| x.arena.len()).sum::<usize>();
            let (old, wide) = observe::<Node<'_>>(&inputs, 0);
            let (new, narrow) = observe::<Narrow<'_>>(&inputs, n * (PUBLISH + READ));
            assert_eq!(wide.allocations, narrow.allocations);
            assert_eq!(wide.allocated / wide_bytes, narrow.allocated / narrow_bytes);
            assert_eq!(new - narrow.allocated, n * (PUBLISH + READ));
            eprintln!(
                "OPT3285 {name} selected={selected} n={n} model={old}->{new} {wide:?}->{narrow:?}"
            );
        }
    }
}

// The proposed successor changes publication only. Use the actual owner's
// duplicate and identity decisions, including the unprepared fallback. Mirror
// successful publications, never arbitrary keys, into a two-row candidate.
#[test]
fn successor_duplicate_and_foreign_keys_never_publish_or_pay_for_a_link() {
    let program = super::program();
    let function = program
        .functions
        .iter()
        .find(|f| f.id.as_str() == "cursor.main")
        .unwrap();
    for selected in [false, true] {
        let input = input(function, selected);
        let call = input
            .arena
            .nodes
            .iter()
            .find(|node| node.fact.is_some())
            .unwrap();
        for foreign in ["missing", "another"] {
            let ((), refused, paid) = crate::bounded_output::with_limit_usage(usize::MAX, || {
                let mut physical = PhysicalReservation::new(usize::MAX);
                let mut budget = ReplayBudget::new();
                let payer = if selected {
                    budget.payer = AllocationPayer::SelectedReservation;
                    capacity::Payer::Selected(&mut physical)
                } else {
                    capacity::Payer::ActiveBuilder
                };
                let mut capacity = capacity::FactCapacity::with_payer(function, payer).unwrap();
                let mut arena = Arena::new(&mut capacity).unwrap();
                let mut publication = PhysicalReservation::new(usize::MAX);
                publication.reserve_array::<Narrow<'_>>(2).unwrap();
                let backing = publication.charged();
                let mut rows = Vec::with_capacity(2);
                let mut reads = PhysicalReservation::new(usize::MAX);
                let mut attempt = |prepare: Option<&ExpressionId>,
                                   key: ExpressionId,
                                   payload: bool| {
                    arena.reserve_next(&mut capacity).unwrap();
                    if let Some(owner) = prepare {
                        // Both the active builder and paid_arena use this policy.
                        arena
                            .prepare_insert_work_with_capacity::<errors::Selected>(
                                function,
                                owner,
                                &mut budget,
                                &mut capacity,
                            )
                            .unwrap();
                    }
                    let prior = publication.charged();
                    let fact = if payload { call.fact.clone() } else { None };
                    let result = arena.insert(key, fact, &mut capacity);
                    if result == Ok(true) {
                        let i = rows.len();
                        assert!(i < 2);
                        // The first key sorts before the actual call. As in
                        // replay(), keep production AVL topology, not a second
                        // implementation of balancing or its work account.
                        let before = if i == 0 { NIL } else { 0 };
                        Narrow::append(&mut rows, &arena.nodes[i], before, NIL, &mut publication)
                            .unwrap();
                        if i == 1 {
                            rows[0].right = arena.nodes[0].right;
                            rows[0].height = arena.nodes[0].height;
                        }
                    } else {
                        assert_eq!(publication.charged(), prior);
                    }
                    assert_eq!(publication.charged(), backing + rows.len() * PUBLISH);
                    assert_eq!(arena.len(), rows.len());
                    assert!(arena.balanced());
                    assert_eq!(arena.first, 0);
                    for (i, row) in rows.iter().enumerate() {
                        let node = &arena.nodes[i];
                        assert_eq!(row.key.as_str().as_ptr(), node.key.as_str().as_ptr());
                        assert_eq!(row.check(node, &mut reads).unwrap(), node.next);
                    }
                    result
                };
                let first = ExpressionId::from_owned("!".into());
                assert!(first < call.key);
                assert_eq!(attempt(Some(&first), first.clone(), false), Ok(true));
                assert_eq!(attempt(None, call.key.clone(), true), Ok(true));
                // Try replacing a real call with no payload, then the converse.
                assert_eq!(attempt(Some(&call.key), call.key.clone(), false), Ok(false));
                assert_eq!(attempt(None, first.clone(), true), Ok(false));
                let key = ExpressionId::from_owned("missing".into());
                let other = ExpressionId::from_owned(foreign.into());
                assert_ne!(key.as_str().as_ptr(), other.as_str().as_ptr());
                assert_eq!(
                    attempt(Some(&key), other, false).unwrap_err().detail,
                    "expression-fact prepared insertion binding differs"
                );
                assert_eq!(
                    attempt(None, key, false).unwrap_err().detail,
                    "expression-fact insertion already failed"
                );
                assert_eq!(publication.charged(), backing + 2 * PUBLISH);
                assert_eq!(reads.charged(), 11 * READ);
                assert_eq!(physical.charged() > 0, selected);
            });
            assert!(!refused && paid > 0);
        }
    }
}
