//! Only the provider scan changes. Exercise the original local() as an
//! independent oracle inside the very same full and retained estimates.
use super::tests::{programs, SOURCE};
use super::*;
use crate::bounded_output::{reserve_active_required, with_limit_usage_refusal};
use crate::test_allocation_observer::measure;
use crate::workspace_graph::expected_projection::{call_carriers, dependency_identity_max};
use std::cell::Cell;

thread_local! {
    static PRIOR: Cell<bool> = const { Cell::new(false) };
}

pub(super) fn previous() -> bool {
    PRIOR.get()
}

struct Prior(bool);
impl Drop for Prior {
    fn drop(&mut self) {
        PRIOR.set(self.0);
    }
}

pub(super) fn select_previous(value: bool) -> impl Drop {
    Prior(PRIOR.replace(value))
}

fn chain(position: usize, calls: usize) -> Vec<Program> {
    let [_, remote] = programs();
    let mut p = vec![remote];
    while p.len() < position {
        let n = p.len();
        p.push(
            crate::parse(
                &format!("module extra{n}; @id(\"extra{n}\") fn f()->i64{{1}}"),
                format!("extra{n}.spx"),
            )
            .unwrap(),
        );
    }
    let body = ["helper(1)", "other(2)"]
        .into_iter()
        .cycle()
        .take(calls)
        .collect::<Vec<_>>()
        .join("+");
    let source = SOURCE.replace("remote(0)+helper(1)+helper(2)", &body);
    p.insert(position - 1, crate::parse(&source, "modular.spx").unwrap());
    p
}

#[test]
fn provider_position_cold_dense_and_complete_estimates() {
    let _prior_signatures = super::record_signatures::deferred_tests::previous();
    for (position, calls) in [(1, 1), (1, 20), (14, 1), (14, 20)] {
        let p = chain(position, calls);
        let index = crate::workspace_graph::index_authored(&p).unwrap();
        let program = &p[position - 1];
        let ctx = Context {
            program,
            authored: &index,
            programs: &p,
        };
        let maximum = dependency_identity_max(program, &index, &p).unwrap();
        let run = |prior| {
            let _guard = select_previous(prior);
            let costs = [true, false].map(|imports| {
                let read = |limit| {
                    with_limit_usage_refusal(limit, || {
                        measure(|| {
                            let result =
                                call_carriers::count_modular(ctx, imports)
                                    .ok()
                                    .map(|(a, b)| {
                                        assert_eq!(b.slots, calls);
                                        (
                                            (
                                                a.bytes,
                                                a.roots,
                                                a.retained,
                                                a.current_retained,
                                                a.retention_closed,
                                            ),
                                            b.bytes,
                                        )
                                    });
                            if result.is_none() {
                                assert!(!reserve_active_required(0));
                            }
                            result
                        })
                    })
                };
                let ((value, heap), refused, paid, first) = read(usize::MAX);
                assert!(!refused && first.is_none() && paid > 0);
                assert!(!heap.invalid && heap.live == 0 && heap.allocated == heap.freed);
                let value = value.unwrap();
                assert_eq!(value.1, paid);
                for (limit, success) in [
                    (paid, true),
                    (paid - 1, false),
                    (paid / 2, false),
                    (0, false),
                ] {
                    let ((observed, heap), refused, used, first) = read(limit);
                    assert_eq!(observed, success.then_some(value));
                    assert_eq!((refused, first.is_some()), (!success, !success));
                    assert!(used <= limit && !heap.invalid && heap.live == 0);
                    assert_eq!(heap.allocated, heap.freed);
                }
                value
            });
            let ((pair, heap), refused, paid, first) = with_limit_usage_refusal(usize::MAX, || {
                measure(|| {
                    super::super::modular_pair::selected_estimates(
                        program,
                        &index,
                        &p,
                        Some(maximum),
                        6,
                        true,
                        None,
                    )
                    .unwrap()
                })
            });
            assert!(!refused && first.is_none() && !heap.invalid && heap.live == 0);
            assert_eq!(heap.allocated, heap.freed);
            (costs, [pair.0, pair.1], paid, heap)
        };
        let (old, before, prior_paid, prior_heap) = run(true);
        let (new, after, paid, heap) = run(false);
        assert_eq!(prior_heap, heap);
        assert_eq!(prior_paid + new[0].1 + new[1].1, paid + old[0].1 + old[1].1);
        for (i, (a, b)) in before.into_iter().zip(after).enumerate() {
            assert_eq!(old[i].0, new[i].0);
            let (prior, now) = (old[i].1, new[i].1);
            assert_eq!(a.retained_hir + now, b.retained_hir + prior);
            assert_eq!(
                a.retained_clone_and_hir + now,
                b.retained_clone_and_hir + prior
            );
            assert_eq!(a.raw_clone_and_hir + now, b.raw_clone_and_hir + prior);
            assert_eq!(a.retained_scratch, b.retained_scratch);
            assert_eq!(a.synthetic_ast, b.synthetic_ast);
            assert_eq!(a.transient_import_clone, b.transient_import_clone);
            assert_eq!(a.runtime, b.runtime);
            if position == 14 {
                assert!(now < prior);
            }
            eprintln!("OPT3349 position={position} calls={calls} arm={i} prior={prior} now={now} pair={prior_paid}->{paid} heap={heap:?}");
        }
    }
}

#[test]
fn provider_position_missing_copy_foreign_and_exhaustion_remain_closed() {
    let _prior_signatures = super::record_signatures::deferred_tests::previous();
    let p = chain(14, 1);
    let index = crate::workspace_graph::index_authored(&p).unwrap();
    let program = &p[13];
    let ctx = Context {
        program,
        authored: &index,
        programs: &p,
    };
    let owner = &program.functions[2];
    let target = &program.functions[0];
    let copy = target.clone();
    let mut missing = p[..13].to_vec();
    missing.push(program.clone());
    for prior in [true, false] {
        let _guard = select_previous(prior);
        for providers in [&p[..13], &missing[..]] {
            let foreign = Context {
                programs: providers,
                ..ctx
            };
            let read = |limit| {
                with_limit_usage_refusal(limit, || {
                    measure(|| {
                        let mut session = None;
                        let result = Session::observe(&mut session, foreign, owner, target, 1)
                            .and_then(|()| {
                                assert_eq!(session.as_ref().unwrap().provider, 0);
                                Session::finish(session, foreign)
                            });
                        match result {
                            Ok(settled) => {
                                assert_eq!(settled.slots, 0);
                                Some(settled.bytes)
                            }
                            Err(reason) => {
                                assert_eq!(reason, Failure::Physical);
                                assert!(!reserve_active_required(0));
                                None
                            }
                        }
                    })
                })
            };
            let ((value, heap), refused, paid, first) = read(usize::MAX);
            assert!(!refused && first.is_none() && paid > 0);
            assert_eq!(value, Some(paid));
            assert!(!heap.invalid && heap.live == 0 && heap.allocated == heap.freed);
            for (limit, success) in [(paid, true), (paid - 1, false), (0, false)] {
                let ((observed, heap), refused, used, first) = read(limit);
                assert_eq!(observed, success.then_some(paid));
                assert_eq!((refused, first.is_some()), (!success, !success));
                assert!(
                    used <= limit
                        && !heap.invalid
                        && heap.live == 0
                        && heap.allocated == heap.freed
                );
            }
            eprintln!(
                "OPT3349 prior={prior} missing={} bytes={paid}",
                providers.len()
            );
        }
        let mut session = None;
        Session::observe(&mut session, ctx, owner, target, 1).unwrap();
        assert_eq!(
            session.as_ref().unwrap().provider,
            if prior { 0 } else { 14 }
        );
        Session::observe(&mut session, ctx, owner, &copy, 1).unwrap();
        Session::observe(&mut session, ctx, owner, target, 2).unwrap();
        assert_eq!(Session::checkpoint(&session), 1);
        // Same start and pointer, different slice length (and wrong member).
        assert_eq!(
            Session::observe(
                &mut session,
                Context {
                    programs: &p[..13],
                    ..ctx
                },
                owner,
                target,
                1
            ),
            Err(Failure::Foreign)
        );
        assert_eq!(
            session.as_ref().unwrap().invoice.work(super::super::WORK),
            Err(Failure::Work)
        );
        Session::observe(&mut session, ctx, owner, &program.functions[1], 1).unwrap();
        Session::rollback(&mut session, 1).unwrap();
        assert_eq!(Session::finish(session, ctx).unwrap().slots, 0);

        for short in [false, true] {
            let mut held = Session {
                context: ctx,
                invoice: Invoice::acquire_with::<Acquire<'_, '_>>().unwrap(),
                slots: 0,
                exhausted: false,
                excluded: false,
                provider: 0,
                owner: None,
                target: None,
                aliases: Aliases::default(),
            };
            let units = 14 + target.stable_id.len() + index.len() + 1;
            held.invoice
                .work(super::super::WORK - 2 * units + usize::from(short))
                .unwrap();
            assert!(held.local_function(target).unwrap());
            assert_eq!(
                held.local_function(target),
                if short { Err(Failure::Work) } else { Ok(true) }
            );
            assert_eq!(held.invoice.work(1), Err(Failure::Work));
        }
    }
}

// Restore the complete 68ae290ec input. The prior alias inverse checks
// its exact digest before applying its own independent predecessor edits.
pub(super) fn previous_source(current: &str) -> String {
    use sha2::{Digest, Sha256};
    assert_eq!(
        format!(
            "{:x}",
            crate::digest_hex::LowerHex(Sha256::digest(current.as_bytes()))
        ),
        "964984212f0b416946115cdd1cdc3c8c75dd8b56d387acfb10829ce36264a6c4"
    );
    let mut previous = current.to_owned();
    for (start,end,original) in [
        (19105,19169,""),
        (12152,12205,"                    || !local(context, target, &held.invoice)?\n"),
        (11741,11793,"                    || !local(context, owner, &held.invoice)?\n"),
        (8825,8858,""),
        (4220,7188,""),
        (1181,1351,""),
        (163,290,"use super::{\n    compiler, local, Context, Costs, Failure, Function, Index, Invoice, Program, MAX_HEADERS,\n};\n"),
    ] {
        previous.replace_range(start..end,original);
    }
    previous
}
