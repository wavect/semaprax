use super::super::{
    borrowed_leaf, call_identity, dependency_identity_max,
    shared_local_callees::modular_pair::selected_estimates,
};
use super::{discount, discounts};
use crate::ast::{Expr, ExprKind, Program, UnaryOp};
use crate::bounded_output::{reserve_active_required, set_active_floor, with_limit_usage_refusal};
use crate::cleanup::CleanupStorageOrigin;
use crate::cleanup_plan::StorageId;
use crate::hir::{self, OwnershipMode, ResolvedExprKind, ResolvedType};
use crate::test_allocation_observer::measure;
use crate::workspace_graph::{index_authored, synthetic_program, HIR_IDENTITY_COPY_FACTOR};

const SOURCE: &str = r#"module views;
@id("views.width") fn width(line: borrow Slice<u8>) -> usize
    requires byte_len(line) > 0usize
    ensures result == byte_len(line)
{ byte_len(line) }
@id("views.size") fn size(text: borrow str) -> i64 { str_len_bytes(text) }
@id("views.main") fn main() -> i64 { 0 }
"#;

fn slots(programs: &[Program], reads: usize) {
    let program = programs.last().unwrap();
    let index = index_authored(programs).unwrap();
    for imports in [true, false] {
        let baseline = call_identity::discount_with_imports(program, &index, imports);
        assert_eq!(discount(program, &index, imports).unwrap(), baseline);
        assert_eq!(
            discounts(program, &index, programs, imports).unwrap(),
            (baseline + reads, 0)
        );
    }
}

#[test]
fn view_reads_keep_place_identities_cleanup_and_diagnostics() {
    let programs = [crate::check(SOURCE, "views.spx").unwrap()];
    let program = &programs[0];
    let index = index_authored(&programs).unwrap();
    let owned = synthetic_program(program, &index, &programs).unwrap();
    let before = hir::resolve(&owned).unwrap();
    slots(&programs, 4);

    // Same bytes but a different source owner cannot authorize the reduction.
    let copies = programs.clone();
    let foreign = index_authored(&copies).unwrap();
    let maximum = dependency_identity_max(program, &index, &programs).unwrap();
    let estimate = |authored| {
        let (full, retained) =
            selected_estimates(program, authored, &programs, Some(maximum), 6, true, None).unwrap();
        [full, retained]
    };
    // Isolate the original identity equation from owner-dependent root credit.
    let pair = crate::workspace_graph::expected_projection::mode6_identity::prior_roots(|| {
        (estimate(&foreign), estimate(&index))
    });
    for (old, new) in pair.0.into_iter().zip(pair.1) {
        assert_eq!(old.synthetic_ast, new.synthetic_ast);
        assert_eq!(old.runtime, new.runtime);
        assert_eq!(
            old.retained_hir - new.retained_hir,
            4 * maximum * HIR_IDENTITY_COPY_FACTOR
        );
    }

    let view = borrowed_leaf::construct(program).unwrap();
    let after = hir::resolve_source(&view, None).unwrap().0;
    hir::validate(&after).unwrap();
    assert_eq!(before, after);
    let mut reads = 0;
    for function in &after.functions {
        hir::function_value::walk(function, |expr| {
            let ResolvedExprKind::Place(place) = &expr.kind else {
                return;
            };
            if !matches!(expr.ty, ResolvedType::Str | ResolvedType::SliceU8) {
                return;
            }
            reads += 1;
            assert_eq!(place.root, function.params[0].id);
            assert!(place.projections.is_empty());
            assert_eq!(expr.ownership, OwnershipMode::Borrow);
            assert!(function.cleanup.slots.iter().all(|slot| !matches!(
                &slot.origin, CleanupStorageOrigin::Temporary { expression } if expression == &expr.id
            )));
            assert!(function.cleanup_plan.slots.iter().all(|slot| !matches!(
                &slot.storage, StorageId::Temporary(id) if id == &expr.id
            )));
        });
    }
    assert_eq!(reads, 4);

    let invalid = SOURCE.replace("str_len_bytes(text)", "byte_len(text)");
    let invalid = [crate::parse(&invalid, "views.spx").unwrap()];
    let authored = index_authored(&invalid).unwrap();
    let owned = synthetic_program(&invalid[0], &authored, &invalid).unwrap();
    let expected = hir::resolve(&owned).unwrap_err();
    slots(&invalid, 4);
    let view = borrowed_leaf::construct(&invalid[0]).unwrap();
    let actual = hir::resolve_source(&view, None).err().unwrap();
    assert!(!expected.is_empty());
    assert_eq!(actual, expected);
}

#[test]
fn view_reads_exclude_collisions_captures_other_types_and_incomplete_walks() {
    let parse = |function: &str| {
        crate::parse(
            &format!("module views; @id(\"views.read\") fn {function}"),
            "views.spx",
        )
        .unwrap()
    };
    for function in [
        "read(value:borrow str)->i64 {let value=0; value}",
        "read(value:borrow str)->i64 {match true {value=>value,}}",
        "read(value:borrow str)->i64 {for value in items {0} value}",
        "read(value:borrow str)->i64 {let f=fn()->i64{str_len_bytes(value)}; f()}",
        "read<T>(value:borrow str, x:T)->i64 {str_len_bytes(value)}",
        "read(value:own Bytes)->i64 {value}",
        "read(value:borrow Row)->i64 {value}",
        "read(value:borrow string)->i64 {value}",
    ] {
        slots(&[parse(function)], 0);
    }
    let mut duplicate = parse("read(value:borrow str)->i64 {str_len_bytes(value)}");
    let params = &mut duplicate.functions[0].params;
    params.push(params[0].clone());
    slots(&[duplicate], 0);
    // Only the first view is held inline. A view initializer never makes
    // a local scalar, and a second view does not get the first one's credit.
    slots(
        &[parse(
            "read(a:borrow str,b:borrow str)->i64 {let v=a; str_len_bytes(v)+str_len_bytes(b)}",
        )],
        1,
    );
    let mut deep = parse("read(value:borrow str)->i64 {str_len_bytes(value)}");
    let f = &mut deep.functions[0];
    let mut nested = Expr {
        kind: ExprKind::Bool(true),
        span: f.span,
    };
    for _ in 0..129 {
        nested = Expr {
            kind: ExprKind::Unary {
                op: UnaryOp::Not,
                value: Box::new(nested),
            },
            span: f.span,
        };
    }
    f.ensures.push(nested);
    slots(&[deep], 0);
}

#[test]
fn view_reads_keep_the_original_scratch_invoice_floor_and_drop() {
    let programs = [
        crate::parse("module provider; @id(\"p\") fn size()->i64{0}", "p.spx").unwrap(),
        crate::parse(
            r#"module consumer; use function @id("p") from provider as size;
            @id("read") fn read(a:borrow str,b:borrow str)->i64{str_len_bytes(a)+size()}"#,
            "c.spx",
        )
        .unwrap(),
    ];
    slots(&programs, 1);
    let index = index_authored(&programs).unwrap();
    for imports in [false, true] {
        let (old, failed, paid, _) = with_limit_usage_refusal(usize::MAX, || {
            discount(&programs[1], &index, imports).unwrap()
        });
        assert!(!failed && paid > 0);
        for (limit, floor) in [(paid, 0), (paid - 1, 0), (0, 0), (paid, 1), (paid + 1, 1)] {
            let ((result, heap), refused, used, first) = with_limit_usage_refusal(limit, || {
                assert!(set_active_floor(floor));
                measure(|| {
                    let result = discounts(&programs[1], &index, &programs, imports)
                        .map_err(|errors| errors[0].code);
                    if result.is_err() {
                        assert!(!reserve_active_required(0));
                    }
                    result
                })
            });
            assert!(!heap.invalid && heap.live == 0);
            assert_eq!(heap.allocated, heap.freed);
            if limit - floor >= paid {
                assert_eq!(result, Ok((old + 1, 0)));
                assert_eq!(used, paid);
                assert_eq!(heap.allocated, paid);
                assert!(!refused && first.is_none());
            } else {
                assert_eq!(result, Err("SPX-G171"));
                assert!(refused);
                assert_eq!(first.unwrap().floor, floor);
            }
        }
    }
}
