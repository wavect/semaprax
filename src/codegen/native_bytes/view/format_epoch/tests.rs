use super::*;
use crate::codegen::native_bytes::NativeBytesProducer;
use crate::hir::ResolvedExprKind;
use crate::test_allocation_observer::{measure, Metrics};

fn with_site(
    count: usize,
    inspect: impl FnOnce(NativeBytesPlan, &CleanupPlan, &ExpressionId, &[ResolvedExpr]),
) {
    let template = "é{{x}}".to_owned() + &"{}!".repeat(count);
    let operands: String = [", \"owned\"", ", 4", ", 5u8", ", 6usize", ", true"]
        .into_iter()
        .cycle()
        .take(count)
        .collect();
    let source = format!(
        r#"module format.staging;
@id("main") fn main() -> i64 {{ string_len(string_format("{template}"{operands})) }}
"#
    );
    let program = crate::hir::resolve(&crate::check(&source, "format.spx").unwrap()).unwrap();
    let function = &program.functions[0];
    let plan = NativeBytesPlan::build(function).unwrap().unwrap();
    let mut site = None;
    crate::hir::function_value::walk(function, |expr| {
        if let ResolvedExprKind::LiteralFormat { args, .. } = &expr.kind {
            assert!(site.replace((&expr.id, args.as_slice())).is_none());
        }
    });
    let (call, args) = site.unwrap();
    assert_eq!(args.len(), count);
    inspect(plan, &function.cleanup_plan, call, args);
}

#[test]
fn native_format_epoch_borrows_exact_value_and_flag_through_drop() {
    for count in [0, 6, 32] {
        with_site(count, |plan, cleanup, call, args| {
            let view = NativeBytesView::ordinary(&plan, cleanup);
            view.authenticate_literal_format_commit(call, args).unwrap();
            let owners = args
                .iter()
                .enumerate()
                .filter(|(_, arg)| arg.ty == ResolvedType::String);
            let mut expected = 0;
            for (index, arg) in owners.clone() {
                let (place, value, flag) = view.format_epoch(call, index, arg).unwrap();
                assert_eq!(
                    place.storage,
                    view.call_argument_storage(call, index as u32).unwrap()
                );
                assert!(place.projections.is_empty());
                assert_eq!(
                    (value, flag, false),
                    view.call_argument(call, index as u32).unwrap()
                );
                expected += value.len() + flag.len();
            }
            // Only lookup and carrier names. Plan construction, transfer C
            // and output buffers are outside both observation windows.
            let ((), before) = measure(|| {
                for (index, _) in owners.clone() {
                    let index = index as u32;
                    let storage = view.call_argument_storage(call, index).unwrap();
                    let value = view.call_argument(call, index).unwrap().0.to_owned();
                    let flag = view.call_argument(call, index).unwrap().1.to_owned();
                    drop(std::hint::black_box((storage, value, flag)));
                }
            });
            let ((), after) = measure(|| {
                for (index, arg) in owners.clone() {
                    std::hint::black_box(view.format_epoch(call, index, arg).unwrap());
                }
            });
            eprintln!("OPT3289 fields={count} previous={before:?} borrowed={after:?}");
            assert_eq!(before.allocations, 2 * owners.count());
            assert_eq!(before.reallocations, 0);
            assert_eq!(before.allocated, expected);
            assert_eq!(before.freed, expected);
            assert!(!before.invalid && before.live == 0);
            assert_eq!(after, Metrics::default());
        });
    }
}

#[test]
fn native_format_epoch_refuses_foreign_duplicate_or_projected_carriers() {
    with_site(6, |plan, cleanup, call, args| {
        let view = NativeBytesView::ordinary(&plan, cleanup);
        let arg = &args[0];
        let (place, _, _) = view.format_epoch(call, 0, arg).unwrap();
        assert!(view.format_epoch(&arg.id, 0, arg).is_err());
        assert!(view.format_epoch(call, 5, arg).is_err());
        assert!(view.format_epoch(call, 0, &args[5]).is_err());
        assert!(view.format_epoch(call, 0, &args[1]).is_err());
        let mut scalar = arg.clone();
        scalar.ty = ResolvedType::I64;
        assert!(view.format_epoch(call, 0, &scalar).is_err());
        let mut borrowed = arg.clone();
        borrowed.ownership = OwnershipMode::Borrow;
        assert!(view.format_epoch(call, 0, &borrowed).is_err());
        let reject = |bad: &NativeBytesPlan| {
            let changed = NativeBytesView::ordinary(bad, cleanup);
            // The grouped source transition is still correct in isolation.
            changed
                .authenticate_literal_format_commit(call, args)
                .unwrap();
            assert!(changed.format_epoch(call, 0, arg).is_err());
        };
        let mut bad = plan.clone();
        bad.slots.remove(place);
        reject(&bad);
        let mut bad = plan.clone();
        bad.storage_leaves.remove(&place.storage);
        reject(&bad);
        let mut bad = plan.clone();
        bad.slots.get_mut(place).unwrap().kind = OwnedLeafKind::Bytes;
        reject(&bad);
        let mut projected = place.clone();
        projected
            .projections
            .push(DeclarationId::new("not.a.field"));
        let mut bad = plan.clone();
        bad.slots.get_mut(place).unwrap().place = projected.clone();
        reject(&bad);
        let mut bad = plan.clone();
        bad.storage_leaves.get_mut(&place.storage).unwrap()[0] = projected.clone();
        reject(&bad);
        let mut bad = plan.clone();
        let mut extra = bad.slots[place].clone();
        extra.place = projected.clone();
        bad.slots.insert(projected, extra);
        reject(&bad);

        // A second value expression sorts before or after the expected
        // epoch. Neither candidate may win, even if only one map was forged.
        for (index, other) in [(0, 5), (5, 0)] {
            let (current, _, _) = view.format_epoch(call, index, &args[index]).unwrap();
            let mut alternate = current.clone();
            let StorageId::CallArgument {
                value_expression, ..
            } = &mut alternate.storage
            else {
                panic!()
            };
            *value_expression = args[other].id.clone();
            for (storage, slots) in [(true, false), (false, true), (true, true)] {
                let mut bad = plan.clone();
                if storage {
                    bad.storage_leaves
                        .insert(alternate.storage.clone(), vec![alternate.clone()]);
                }
                if slots {
                    let mut extra = bad.slots[current].clone();
                    extra.place = alternate.clone();
                    bad.slots.insert(alternate.clone(), extra);
                }
                let changed = NativeBytesView::ordinary(&bad, cleanup);
                assert!(changed.format_epoch(call, index, &args[index]).is_err());
            }
        }
    });
}
