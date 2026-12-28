//! Post-resolution characterization only. Nothing here authorizes a source
//! selector, a lower forecast, or a smaller cleanup construction allowance.
use super::super::{
    dependency_identity_max, prelude_forecast,
    shared_local_callees::modular_pair::selected_estimates,
};
use crate::bounded_output::{reserve_active_required, set_active_floor, with_limit_usage_refusal};
use crate::byte_ops::{self, ByteOp};
use crate::call_index::PersistentCallIndex;
use crate::hir::{self, ResolvedExprKind};
use crate::test_allocation_observer::{measure, Metrics};
use crate::workspace_graph::{index_authored, synthetic_program, HIR_IDENTITY_COPY_FACTOR};

#[test]
fn static_byte_calls_keep_both_mode_six_invoices_and_no_callee_backing() {
    let _before = super::byte_reads::previous();
    // Unmodified at_in and skip_space, including the byte_len postcondition.
    let (source, _) = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/std/data-json-doc/src/doc.spx"
    ))
    .split_once("@id(\"std.data.json.doc.string_end\")")
    .unwrap();
    for imports in [false, true] {
        let mut consumer = source.to_owned();
        if imports {
            consumer = consumer.replace(
                "module std.data.json.doc;",
                r#"module std.data.json.doc; use function @id("provider.inc") from provider as inc;"#,
            );
            consumer.push_str(r#"@id("doc.main") fn main()->i64 { inc(3) }"#);
        }
        let mut programs = vec![crate::parse(&consumer, "doc.spx").unwrap()];
        if imports {
            programs.push(
                crate::parse(
                    r#"module provider; @id("provider.inc") fn inc(x:i64)->i64 { x+1 }"#,
                    "provider.spx",
                )
                .unwrap(),
            );
        }
        let p = &programs[0];
        let index = index_authored(&programs).unwrap();
        let maximum = dependency_identity_max(p, &index, &programs).unwrap();
        let synthetic = synthetic_program(p, &index, &programs).unwrap();
        let resolved = hir::resolve(&synthetic).unwrap();
        hir::validate(&resolved).unwrap();
        let calls = PersistentCallIndex::build(&resolved).unwrap();
        let mut counts = [0usize; 2];
        for function in &resolved.functions {
            hir::function_value::walk(function, |expr| {
                let ResolvedExprKind::Call {
                    callee,
                    type_arguments,
                    instance,
                    args,
                } = &expr.kind
                else {
                    return;
                };
                let (slot, operation) = match callee.as_str() {
                    byte_ops::LEN_ID => (0, ByteOp::Len),
                    byte_ops::GET_ID => (1, ByteOp::Get),
                    _ => return,
                };
                counts[slot] += 1;
                assert!(type_arguments.is_empty() && instance.is_none());
                assert_eq!(args.len(), operation.arity());
                let site = calls.site(expr.id.as_str()).unwrap();
                assert_eq!(callee, &site.callee);
                for id in [callee, &site.callee] {
                    assert!(id.is_compiler_static());
                    assert_eq!(id.owned_allocation_bytes(), 0);
                    let receipt = with_limit_usage_refusal(0, || {
                        measure(|| drop(std::hint::black_box((*id).clone())))
                    });
                    assert_eq!(receipt, (((), Metrics::default()), false, 0, None));
                }
            });
        }
        assert_eq!(counts, [2, 2]);
        drop(calls);
        drop(resolved);

        // Recover the exact occurrence term by increasing only the maximum.
        // Remove the independent prelude increment before counting slots.
        let estimate = |width| selected_estimates(p, &index, &programs, Some(width), 6, true, None);
        let run = |width, prior: bool| {
            let _guard = prior.then(super::header_tests::previous);
            let ((pair, heap), refused, paid, first) = with_limit_usage_refusal(usize::MAX, || {
                measure(|| {
                    let (full, retained) = estimate(width).unwrap();
                    [full, retained]
                })
            });
            assert!(!refused && first.is_none() && paid > 0);
            assert!(!heap.invalid && heap.live == 0 && heap.allocated == heap.freed);
            (pair, paid, heap)
        };
        let _ = run(maximum, true);
        let prelude = |width| {
            prelude_forecast::retained_upper(&crate::prelude::base_schema::BASE, width).unwrap()
        };
        let prelude_step = prelude(maximum + 1) - prelude(maximum);
        let mut slopes = [0; 2];
        for prior in [true, false] {
            let (pair, paid, heap) = run(maximum, prior);
            // Replay the physical pair charge, independently of the logical
            // builder limit and of the cleanup parameter writes below.
            let _guard = prior.then(super::header_tests::previous);
            for limit in [paid, paid - 1] {
                let ((ok, metrics), failed, used, first) = with_limit_usage_refusal(limit, || {
                    measure(|| match estimate(maximum) {
                        Ok((full, retained)) => {
                            assert_eq!(full.raw_clone_and_hir, pair[0].raw_clone_and_hir);
                            assert_eq!(retained.raw_clone_and_hir, pair[1].raw_clone_and_hir);
                            true
                        }
                        Err(errors) => {
                            assert_eq!(errors[0].code, "SPX-G171");
                            assert!(!reserve_active_required(0));
                            false
                        }
                    })
                });
                assert_eq!(ok, limit == paid);
                assert_eq!(failed, !ok);
                assert_eq!(first.is_some(), !ok);
                assert!(
                    !metrics.invalid && metrics.live == 0 && metrics.allocated == metrics.freed
                );
                if ok {
                    assert_eq!(used, paid);
                }
            }
            drop(_guard);
            let (larger, next_paid, next_heap) = run(maximum + 1, prior);
            assert_eq!((paid, &heap), (next_paid, &next_heap));
            for (arm, (base, next)) in pair.into_iter().zip(larger).enumerate() {
                let step = next.retained_hir - base.retained_hir;
                assert_eq!(next.raw_clone_and_hir - base.raw_clone_and_hir, step);
                assert_eq!(
                    next.retained_clone_and_hir - base.retained_clone_and_hir,
                    step
                );
                assert_eq!(
                    base.raw_clone_and_hir,
                    base.retained_clone_and_hir + base.transient_import_clone
                );
                assert_eq!(base.synthetic_ast, next.synthetic_ast);
                assert_eq!(base.runtime, next.runtime);
                assert_eq!(base.transient_import_clone, next.transient_import_clone);
                assert_eq!(base.retained_scratch, next.retained_scratch);
                let slope = step - prelude_step;
                assert_eq!(slope % HIR_IDENTITY_COPY_FACTOR, 0);
                if prior {
                    slopes[arm] = slope;
                } else {
                    assert_eq!(slopes[arm], slope);
                }
                let occurrences = slope * maximum;
                let gross = counts.iter().sum::<usize>() * maximum * HIR_IDENTITY_COPY_FACTOR;
                assert!(gross <= occurrences && occurrences <= base.retained_hir);
                eprintln!("OPT3353 imports={imports} prior_header={prior} arm={arm} maximum={maximum} occurrences={occurrences} four_slot_envelope={gross} credit=0 hir={} retained={} raw={} paid={paid} heap={heap:?}", base.retained_hir, base.retained_clone_and_hir, base.raw_clone_and_hir);
            }
        }
    }
}

#[test]
fn temporary_byte_signatures_retain_owned_operation_text_and_sticky_charges() {
    for op in [ByteOp::Len, ByteOp::Get] {
        let expected = (0..op.arity())
            .map(|i| format!("{}.param.{i}", op.id()))
            .collect::<Vec<_>>();
        let exact = expected.iter().map(String::len).sum::<usize>();
        assert_eq!(exact, 22 * op.arity());
        for (limit, floor) in [
            (0, 0),
            (exact - 1, 0),
            (exact, 0),
            (exact, 1),
            (exact + 1, 1),
        ] {
            let enough = limit - floor >= exact;
            let (((), heap), refused, paid, first) = with_limit_usage_refusal(limit, || {
                assert!(set_active_floor(floor));
                measure(|| {
                    let params = byte_ops::resolved_params(op);
                    if enough {
                        assert_eq!(params.len(), expected.len());
                        for (param, text) in params.iter().zip(&expected) {
                            assert_eq!(param.id.as_str(), text.as_str());
                        }
                    } else {
                        assert!(params.last().unwrap().id.as_str().is_empty());
                        // A floor-only miss is optional for budgeted_format.
                        // A hard overrun, in contrast, stays sticky.
                        assert_eq!(reserve_active_required(0), floor != 0);
                    }
                    drop(params);
                })
            });
            assert!(!heap.invalid && heap.live == 0 && heap.allocated == heap.freed);
            assert_eq!(refused, !enough && floor == 0);
            if enough {
                assert_eq!((paid, first), (exact, None));
                assert!(heap.highwater > exact);
                eprintln!(
                    "OPT3353 operation={} floor={floor} writes={exact} signature={heap:?}",
                    op.id()
                );
            } else {
                assert_eq!(first.is_some(), floor == 0);
                assert!(paid <= limit - floor);
            }
        }
    }
}
