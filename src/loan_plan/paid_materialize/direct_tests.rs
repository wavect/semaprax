//! The previous attachment still builds both unions before either conversion.
//! Its selection also keeps the canonical caller's historical middle arm exact.
use super::*;
use crate::bounded_output::cfg_reservation::{CfgReservation, Refused};
use crate::bounded_output::{set_active_floor, with_limit_usage_refusal};
use crate::test_allocation_observer::{current_metrics, measure, Metrics};
use std::mem::size_of;

thread_local! {
    static PREVIOUS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

// Keep the full #3298 stage executable, including its nontrivial heap
// path and all original selector and cold charges.
thread_local! {
    pub(super) static HEAP_ROW: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
struct HeapRow(bool);
impl HeapRow {
    fn select() -> Self {
        Self(HEAP_ROW.replace(true))
    }
}
impl Drop for HeapRow {
    fn drop(&mut self) {
        HEAP_ROW.set(self.0);
    }
}

pub(super) fn previous_selected() -> bool {
    PREVIOUS.with(std::cell::Cell::get)
}

pub(super) fn previous<T>(operation: impl FnOnce() -> T) -> T {
    struct Reset(bool);
    impl Drop for Reset {
        fn drop(&mut self) {
            PREVIOUS.with(|slot| slot.set(self.0));
        }
    }
    let _reset = Reset(PREVIOUS.with(|slot| slot.replace(true)));
    operation()
}

fn run(
    available: usize,
    floor: usize,
    build: impl FnOnce(&CfgReservation) -> bool,
) -> (bool, usize, Metrics) {
    let ((ok, heap), refused, used, first) = with_limit_usage_refusal(available + floor, || {
        assert!(set_active_floor(floor));
        measure(|| {
            let Ok(owner) = CfgReservation::acquire() else {
                return false;
            };
            let ok = build(&owner);
            if !ok {
                let reason = owner.first().unwrap();
                let paid = current_metrics().allocated;
                assert_eq!(owner.reserve(0), Err(reason));
                let retry = ordered_union::endpoint(
                    std::iter::from_fn(|| -> Option<&[LoanId]> { panic!("read after refusal") }),
                    &owner,
                );
                assert!(retry.is_err());
                assert_eq!(owner.first(), Some(reason));
                assert_eq!(current_metrics().allocated, paid);
            }
            ok
        })
    });
    assert_eq!(ok, !refused);
    assert_eq!(ok, first.is_none());
    if let Some(first) = first {
        assert_eq!(first.floor, floor);
    }
    assert!(used <= available);
    assert!(!heap.invalid && heap.live == 0);
    assert_eq!(heap.allocated, heap.freed);
    assert!(heap.allocated <= used);
    (ok, used, heap)
}

#[derive(Default, Debug)]
struct Rows {
    empty: usize,
    one: usize,
    multi: usize,
}
impl Rows {
    fn add<'a>(&mut self, input: impl Iterator<Item = &'a [LoanId]>) {
        match input.map(<[LoanId]>::len).sum::<usize>() {
            0 => self.empty += 1,
            1 => self.one += 1,
            _ => self.multi += 1,
        }
    }

    fn check(&self, cold: usize, before: (bool, usize, Metrics), after: (bool, usize, Metrics)) {
        assert!(before.0 && after.0);
        let gross = self.empty * size_of::<Vec<LoanId>>()
            + self.one * (size_of::<Vec<&[LoanId]>>() + size_of::<&[LoanId]>());
        let selector = cold
            + (self.empty + self.one + self.multi)
                * (3 * size_of::<LoanId>() + 6 * size_of::<bool>());
        let net = before.1 as i128 - after.1 as i128;
        eprintln!(
            "OPT3298 {self:?} gross={gross} cold={cold} total_added={selector} net={net} old={before:?} current={after:?}"
        );
        assert_eq!(before.1 + selector, after.1 + gross);
        assert_eq!(before.2.allocations, after.2.allocations + self.one);
        assert_eq!(
            before.2.allocated,
            after.2.allocated + self.one * size_of::<&[LoanId]>()
        );
        assert_eq!(before.2.reallocations, after.2.reallocations);
        assert!(after.2.highwater <= before.2.highwater);
    }
}

#[test]
fn direct_endpoint_rows_exact_order_payment_and_release() {
    let _stage = HeapRow::select();
    let a = LoanId(0);
    let b = LoanId(u16::MAX);
    for input in [
        vec![],
        vec![vec![], vec![]],
        vec![vec![a]],
        vec![vec![], vec![b], vec![]],
        vec![vec![a, a]],
        vec![vec![b], vec![b]],
        vec![vec![a, b], vec![a]],
        vec![vec![b, a, b], vec![], vec![a]],
    ] {
        let expected = input
            .iter()
            .flatten()
            .copied()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect::<Vec<_>>();
        let row = |old: bool, limit, floor| {
            run(limit, floor, |owner| {
                let parts = input.iter().map(Vec::as_slice);
                let result = if old {
                    ordered_union::merge(parts, owner)
                        .and_then(|v| compact_ids::from_vec_paid(v, owner))
                } else {
                    if owner.array::<ordered_union::Selector>(1).is_err() {
                        return false;
                    }
                    ordered_union::endpoint(parts, owner)
                };
                let Ok(ids) = result else {
                    return false;
                };
                assert_eq!(ids.as_ref(), expected.as_slice());
                true
            })
        };
        let old = row(true, usize::MAX, 0);
        let new = row(false, usize::MAX, 0);
        if input.iter().all(|ids| ids.is_sorted()) {
            let mut rows = Rows::default();
            rows.add(input.iter().map(Vec::as_slice));
            rows.check(0, old, new);
        } else {
            assert!(old.0 && new.0);
            assert_eq!(old.1 + size_of::<ordered_union::Selector>(), new.1);
            assert_eq!(old.2.allocated, new.2.allocated);
        }
        for (prior, exact) in [(true, old.1), (false, new.1)] {
            for floor in [0, 5] {
                for available in [0, exact - 1, exact, exact + 1] {
                    assert_eq!(row(prior, available, floor).0, available >= exact);
                }
            }
        }
    }
}

#[test]
fn direct_endpoint_rows_reject_foreign_owner_before_reading() {
    with_limit_usage_refusal(usize::MAX, || {
        let owner = CfgReservation::acquire().unwrap();
        let (result, refused, used, first) = with_limit_usage_refusal(4096, || {
            ordered_union::endpoint(
                std::iter::from_fn(|| -> Option<&[LoanId]> { panic!("foreign input read") }),
                &owner,
            )
        });
        assert!(result.is_err());
        assert_eq!(owner.first(), Some(Refused::Detached));
        assert_eq!((refused, used, first), (false, 0, None));
    });
}

#[test]
fn direct_endpoint_rows_reconcile_complete_funded_attachment() {
    let _stage = HeapRow::select();
    for uses in [1, 3, 17] {
        let (program, index) = boundary_tests::fixture_with_uses(uses, true);
        let function = &program.functions[index];
        let expected = saved_planner::build_plan(&program, function).unwrap();
        // Count actual directed contributions, including repeated IDs across
        // edges. Neither a union length nor an attached row sizes production.
        let mut rows = Rows::default();
        for index in 0..expected.endpoints.len() {
            for incoming in [true, false] {
                rows.add(
                    expected
                        .edges
                        .iter()
                        .filter(|e| usize::from(if incoming { e.to } else { e.from }) == index)
                        .map(|e| e.live.as_ref()),
                );
            }
        }
        assert!(rows.empty > 0 && rows.one > 0);
        let build = |limit| {
            run(limit, 0, |owner| {
                let Ok(actual) = build_plan_with_reservation(&program, function, owner) else {
                    return false;
                };
                assert_eq!(actual, expected);
                assert_eq!(actual.endpoints.capacity(), actual.endpoints.len());
                assert_eq!(actual.edges.capacity(), actual.edges.len());
                true
            })
        };
        let old = previous(|| build(usize::MAX));
        let new = build(usize::MAX);
        if size_of::<ordered_union::Selector>() < size_of::<Vec<LoanId>>() {
            rows.check(size_of::<EndpointCold>(), old, new);
        } else {
            assert_eq!(old.1, new.1);
            assert_eq!(old.2.allocated, new.2.allocated);
        }
        for available in [0, new.1 - 1, new.1] {
            assert_eq!(build(available).0, available >= new.1);
        }
    }
}

type Observation = (bool, usize, Metrics);

fn compare_slice(eligible: usize, build: impl Fn(usize, usize) -> Observation) -> usize {
    let old = {
        let _stage = HeapRow::select();
        build(usize::MAX, 0)
    };
    let current = build(usize::MAX, 0);
    assert!(old.0 && current.0);
    let backing = eligible * size_of::<&[LoanId]>();
    assert_eq!(
        old.1,
        current.1 + backing + eligible * size_of::<Vec<&[LoanId]>>()
    );
    assert_eq!(old.2.allocations, current.2.allocations + eligible);
    assert_eq!(old.2.allocated, current.2.allocated + backing);
    assert_eq!(old.2.reallocations, current.2.reallocations);
    assert!(current.2.highwater <= old.2.highwater);
    eprintln!(
        "OPT3325 slices={eligible} saved={} old={old:?} current={current:?}",
        old.1 - current.1
    );
    for (prior, exact) in [(true, old.1), (false, current.1)] {
        let _stage = prior.then(HeapRow::select);
        for floor in [0, 5] {
            for available in [0, exact - 1, exact] {
                assert_eq!(build(available, floor).0, available == exact);
            }
        }
    }
    current.1
}

#[test]
fn direct_endpoint_rows_single_slice_preserves_union_and_payer_frontiers() {
    let (a, b, c) = (LoanId(0), LoanId(42), LoanId(u16::MAX));
    for (eligible, input) in [
        (0, vec![vec![]]),
        (0, vec![vec![a]]),
        (1, vec![vec![a, a]]),
        (1, vec![vec![], vec![a, a, b, c, c], vec![]]),
        (1, vec![vec![a, c]]),
        (0, vec![vec![a], vec![a]]),
        (0, vec![vec![a, b], vec![c]]),
        (0, vec![vec![c, a, c]]),
    ] {
        let expected = input
            .iter()
            .flatten()
            .copied()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect::<Vec<_>>();
        compare_slice(eligible, |limit, floor| {
            run(limit, floor, |owner| {
                if owner.array::<ordered_union::Selector>(1).is_err() {
                    return false;
                }
                let Ok(ids) = ordered_union::endpoint(input.iter().map(Vec::as_slice), owner)
                else {
                    return false;
                };
                assert_eq!(ids.as_ref(), expected.as_slice());
                true
            })
        });
    }
}

#[test]
fn direct_endpoint_rows_single_slice_reconciles_paid_plans() {
    let mut total = 0;
    for uses in [1, 3, 17] {
        let (program, index) = boundary_tests::fixture_with_uses(uses, true);
        let function = &program.functions[index];
        let expected = saved_planner::build_plan(&program, function).unwrap();
        // Count nonempty edge slices on the independently built plan. The
        // merged output alone cannot distinguish multiple contributors.
        let mut eligible = 0;
        for index in 0..expected.endpoints.len() {
            for incoming in [true, false] {
                let mut nonempty = expected.edges.iter().filter(|e| {
                    usize::from(if incoming { e.to } else { e.from }) == index && !e.live.is_empty()
                });
                if nonempty.next().is_some_and(|e| e.live.len() > 1) && nonempty.next().is_none() {
                    eligible += 1;
                }
            }
        }
        total += eligible;
        let build = |limit, floor| {
            run(limit, floor, |owner| {
                let Ok(plan) = build_plan_with_reservation(&program, function, owner) else {
                    return false;
                };
                assert_eq!(plan, expected);
                assert_eq!(plan.endpoints.capacity(), plan.endpoints.len());
                assert_eq!(plan.edges.capacity(), plan.edges.len());
                true
            })
        };
        let original = previous(|| build(usize::MAX, 0));
        assert!(original.0);
        let direct = size_of::<ordered_union::Selector>() < size_of::<Vec<LoanId>>();
        let current = compare_slice(if direct { eligible } else { 0 }, build);
        eprintln!(
            "OPT3325 uses={uses} pre3298={} current={current} net={}",
            original.1,
            original.1 as i128 - current as i128
        );
    }
    assert!(total > 0);
}
