//! Previous owned construction and borrowed byte signatures on the same ledger.
use super::call_parameters::FrameParams;
use super::*;
use crate::bounded_output::{set_active_floor, with_limit_usage_refusal};
use crate::byte_ops::{self, ByteOp};
use crate::test_allocation_observer::{measure, Metrics};
use std::mem::{align_of, size_of};

thread_local! {
    static PRIOR: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub(in crate::cleanup_plan::build) fn previous_selected() -> bool {
    PRIOR.get()
}

struct Prior(bool);
impl Drop for Prior {
    fn drop(&mut self) {
        PRIOR.set(self.0);
    }
}

fn prior() -> Prior {
    Prior(PRIOR.replace(true))
}

#[test]
fn byte_frames_preserve_signatures_and_every_parameter_write_through_drop() {
    assert_eq!(size_of::<FrameParams<'_>>(), size_of::<CallParams<'_>>());
    assert_eq!(align_of::<FrameParams<'_>>(), align_of::<CallParams<'_>>());
    assert_eq!(
        size_of::<Option<FrameParams<'_>>>(),
        size_of::<Option<CallParams<'_>>>()
    );
    for op in ByteOp::ALL.into_iter().chain([ByteOp::Partition]) {
        let expected = byte_ops::resolved_params(op);
        let frame = FrameParams::byte(op);
        let borrowed = matches!(op, ByteOp::Len | ByteOp::Get);
        assert_eq!(matches!(&frame, FrameParams::Byte(_)), borrowed);
        assert_eq!(frame.owned_capacity() == 0, borrowed);
        assert_eq!(expected.len(), op.arity());
        assert_eq!(
            frame.owner_count(),
            expected
                .iter()
                .filter(|p| p.ownership == OwnershipMode::Own)
                .count()
        );
        for (index, param) in expected.iter().enumerate() {
            assert_eq!(frame.ownership(index), param.ownership);
            assert_eq!(frame.ty(index), &param.ty);
        }
        if !borrowed {
            continue;
        }
        let exact = 22 * op.arity();
        let receipt = |old: bool, limit, floor| {
            let _guard = old.then(prior);
            let (((), heap), hard, used, first) = with_limit_usage_refusal(limit, || {
                assert!(set_active_floor(floor));
                measure(|| drop(std::hint::black_box(FrameParams::byte(op))))
            });
            assert!(!heap.invalid && heap.live == 0 && heap.allocated == heap.freed);
            if old {
                assert!(heap.allocated > 0);
            } else {
                assert_eq!(heap, Metrics::default());
            }
            if limit == exact && floor == 0 {
                assert_eq!((hard, used, first.as_ref()), (false, exact, None));
                eprintln!(
                    "OPT3363 operation={} prior={old} writes={used} heap={heap:?}",
                    op.id()
                );
            }
            (hard, used, first)
        };
        // Include partial writes within either ID and optional floor-only misses.
        for limit in 0..=exact + 1 {
            for floor in 0..=limit {
                let before = receipt(true, limit, floor);
                assert_eq!(
                    before,
                    receipt(false, limit, floor),
                    "{op:?} {limit}/{floor}"
                );
                if limit == exact && floor == 1 {
                    assert!(!before.0 && before.1 < exact && before.2.is_none());
                }
                if limit == exact - 1 && floor == 0 {
                    assert!(before.0 && before.2.is_some());
                }
            }
        }
    }
}

fn bytes_program() -> ResolvedProgram {
    let source = r#"module cleanup.byte_frames;
@id("width") fn width(input: borrow Slice<u8>) -> usize { byte_len(input) }
@id("lookup") fn lookup(input: borrow Slice<u8>, at: usize) -> Option<u8> { byte_get(input, at) }
@id("main") fn main() -> i64 { 0 }
"#;
    crate::hir::resolve(&crate::check(source, "byte-frames.spx").unwrap()).unwrap()
}

#[test]
fn byte_frames_real_plans_match_owned_recursive_and_independent_replay() {
    let p = bytes_program();
    crate::cleanup_plan::replay::validate_program(&p).unwrap();
    for id in ["width", "lookup"] {
        let f = function(&p, id);
        let current = lower(&p, f, &f.body, false);
        let recursive = lower(&p, f, &f.body, true);
        PlanBuilder::assert_lowering_oracle(
            &current.builder,
            &recursive.builder,
            &current.result,
            &recursive.result,
            &f.body,
        );
        assert!(current.builder.blocks.iter().flat_map(|b| &b.transitions).any(|t|
            matches!(t, CleanupTransition::CallCommit { arguments, .. } if arguments.is_empty())));
        assert_eq!(encoded(current), encoded(recursive));
    }
    let expected = p
        .functions
        .iter()
        .map(|f| f.cleanup_plan.clone())
        .collect::<Vec<_>>();
    let (_, overflow, exact, _) =
        with_limit_usage_refusal(usize::MAX, || build_program_plans(&p).unwrap());
    assert!(!overflow && exact > 0);
    for old in [true, false] {
        let _guard = old.then(prior);
        let (((), heap), hard, used, first) = with_limit_usage_refusal(exact, || {
            measure(|| {
                let plans = build_program_plans(&p).unwrap();
                assert_eq!(plans, expected);
                drop(std::hint::black_box(plans));
            })
        });
        assert_eq!((hard, used, first), (false, exact, None));
        assert!(!heap.invalid && heap.live == 0 && heap.allocated == heap.freed);
        eprintln!("OPT3363 plans prior={old} writes={used} heap={heap:?}");
    }
    for limit in [exact, exact - 1, 0] {
        let run = |old: bool| {
            let _guard = old.then(prior);
            let (result, hard, used, first) =
                with_limit_usage_refusal(limit, || build_program_plans(&p));
            if limit == exact {
                assert!(!hard && used == exact);
                assert_eq!(result.unwrap(), expected);
            } else {
                assert!(hard);
                assert_eq!(result.unwrap_err().code, "SPX-H006");
            }
            (hard, used, first)
        };
        assert_eq!(run(true), run(false));
    }
}

#[test]
fn byte_frames_refuse_malformed_calls_before_publication() {
    let foreign = program().function_instances.first().unwrap().id.clone();
    for id in ["width", "lookup"] {
        for instance_error in [true, false] {
            let mut p = bytes_program();
            let f = p
                .functions
                .iter_mut()
                .find(|f| f.id.as_str() == id)
                .unwrap();
            let ResolvedExprKind::Block { tail, .. } = &mut f.body.kind else {
                panic!("expected block")
            };
            let ResolvedExprKind::Call { args, instance, .. } = &mut tail.kind else {
                panic!("expected call")
            };
            let reason = if instance_error {
                *instance = Some(foreign.clone());
                "must be monomorphic"
            } else {
                args.pop().unwrap();
                "inconsistent arity"
            };
            let f = function(&p, id);
            let before = crate::cache_codec::encode(&f.cleanup_plan).unwrap();
            let err = lower(&p, f, &f.body, false).result.unwrap_err();
            assert_eq!(err.code, "SPX-H006");
            assert!(err.message.contains(reason), "{err:?}");
            assert_eq!(
                crate::cleanup_plan::replay::validate_program(&p)
                    .unwrap_err()
                    .code,
                "SPX-H006"
            );
            assert_eq!(attach_program_plans(&mut p).unwrap_err().code, "SPX-H006");
            assert_eq!(
                crate::cache_codec::encode(&function(&p, id).cleanup_plan).unwrap(),
                before
            );
        }
    }
}
