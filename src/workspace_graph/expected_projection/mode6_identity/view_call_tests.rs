use super::super::{
    borrowed_leaf, dependency_identity_max, shared_local_callees::modular_pair::selected_estimates,
};
use super::{discount, discounts};
use crate::ast::{Expr, ExprKind, Program, UnaryOp};
use crate::bounded_output::{reserve_active_required, set_active_floor, with_limit_usage_refusal};
use crate::byte_ops::ByteOp;
use crate::cleanup::CleanupStorageOrigin;
use crate::cleanup_plan::StorageId;
use crate::hir::{self, OwnershipMode, ResolvedExprKind, ResolvedStatement};
use crate::test_allocation_observer::measure;
use crate::workspace_graph::{index_authored, synthetic_program, HIR_IDENTITY_COPY_FACTOR};

pub(super) const SOURCE: &str = r#"module views;
@id("views.main") fn main() -> i64 {
    let raw = [65u8, 66u8];
    let slice = array_as_slice(raw);
    let buffer = bytes_copy(slice);
    let view = bytes_as_slice(buffer);
    let owner = "AB";
    let text = string_as_str(owner);
    let encoded = str_as_bytes(text);
    if byte_len(encoded) == byte_len(view) { 1 } else { 0 }
}"#;

fn slots(programs: &[Program], additional: usize) {
    let program = programs.last().unwrap();
    let index = index_authored(programs).unwrap();
    for imports in [false, true] {
        let baseline = discount(program, &index, imports).unwrap();
        assert_eq!(
            discounts(program, &index, programs, imports).unwrap(),
            (baseline + additional, 0)
        );
    }
}

#[test]
fn view_calls_retain_three_identities_operands_and_cleanup() {
    let _prior = super::locals::before_view_reads();
    let programs = [crate::check(SOURCE, "views.spx").unwrap()];
    slots(&programs, 4);
    let program = &programs[0];
    let index = index_authored(&programs).unwrap();
    let copies = programs.clone();
    let foreign = index_authored(&copies).unwrap();
    let same_module = [program.clone(), program.clone()];
    for others in [&copies[..], &same_module[..]] {
        assert_eq!(
            discounts(program, &index, others, true).unwrap(),
            (discount(program, &index, true).unwrap(), 0)
        );
    }
    let maximum = dependency_identity_max(program, &index, &programs).unwrap();
    // first_imports selects the starting phase. One full-first request
    // returns both estimates, while starting with retained is refused.
    let estimate = |authored| {
        let pair = |first_imports| {
            selected_estimates(
                program,
                authored,
                &programs,
                Some(maximum),
                6,
                first_imports,
                None,
            )
        };
        let Err(errors) = pair(false) else {
            panic!("accepted retained-first pair")
        };
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].code, "SPX-G171");
        let (full, retained) = pair(true).unwrap();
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

    let owned = synthetic_program(program, &index, &programs).unwrap();
    let view = borrowed_leaf::construct(program).unwrap();
    let resolved = hir::resolve_source(&view, None).unwrap().0;
    hir::validate(&resolved).unwrap();
    assert_eq!(hir::resolve(&owned).unwrap(), resolved);
    let function = &resolved.functions[0];
    let ResolvedExprKind::Block { statements, .. } = &function.body.kind else {
        panic!("missing main block")
    };
    for (source, target, op) in [
        (0, 1, ByteOp::ArrayAsSlice),
        (2, 3, ByteOp::BytesAsSlice),
        (4, 5, ByteOp::StringAsStr),
        (5, 6, ByteOp::StrAsBytes),
    ] {
        let ResolvedStatement::Let { binding, .. } = &statements[source] else {
            panic!("missing named root")
        };
        let ResolvedStatement::Let { value, .. } = &statements[target] else {
            panic!("missing view initializer")
        };
        let ResolvedExprKind::BorrowPlace { operation, place } = &value.kind else {
            panic!("expected BorrowPlace")
        };
        assert_eq!(operation.as_str(), op.id());
        assert_eq!(place.root, binding.id);
        assert!(place.projections.is_empty());
        assert_eq!(value.ownership, OwnershipMode::Borrow);
        assert_eq!(value.ty, op.return_type());
        assert!(function.cleanup.slots.iter().all(|slot| !matches!(
            &slot.origin, CleanupStorageOrigin::Temporary { expression } if expression == &value.id
        )));
        assert!(function.cleanup_plan.slots.iter().all(|slot| !matches!(
            &slot.storage, StorageId::Temporary(id) if id == &value.id
        )));
    }

    let invalid = SOURCE.replace("bytes_as_slice(buffer)", "bytes_as_slice(raw)");
    let invalid = [crate::parse(&invalid, "views.spx").unwrap()];
    slots(&invalid, 4);
    let index = index_authored(&invalid).unwrap();
    let owned = synthetic_program(&invalid[0], &index, &invalid).unwrap();
    let expected = hir::resolve(&owned).err().unwrap();
    let view = borrowed_leaf::construct(&invalid[0]).unwrap();
    let actual = hir::resolve_source(&view, None).err().unwrap();
    assert!(!expected.is_empty());
    assert_eq!(actual, expected);
}

#[test]
fn view_calls_exclude_collisions_incomplete_walks_and_indirect_roots() {
    let parse = |function: &str| {
        crate::parse(
            &format!("module views; @id(\"views.read\") fn {function}"),
            "views.spx",
        )
        .unwrap()
    };
    let direct = "read(s:borrow string)->i64 {str_len_bytes(string_as_str(s))}";
    slots(&[parse(direct)], 1);
    // The nested operand excludes the outer call only.
    slots(
        &[parse(
            "read(s:borrow string)->usize {byte_len(str_as_bytes(string_as_str(s)))}",
        )],
        1,
    );
    // One parameter read (#3262), one independent direct view call.
    slots(
        &[parse(
            "read(s:borrow str)->usize {byte_len(str_as_bytes(s))}",
        )],
        2,
    );
    for function in [
        "read(s:borrow string)->i64 {let s=1; string_as_str(s)}",
        "read(s:borrow string)->i64 {let string_as_str=1; string_as_str(s)}",
        "read(s:borrow string)->i64 {string_as_str(s,s)}",
        "read(s:borrow string)->i64 {string_as_str<i64>(s)}",
        "read<T>(s:borrow string,x:T)->i64 {string_as_str(s)}",
        "read(s:borrow Row)->i64 {string_as_str(s.field)}",
        "read(s:borrow string)->i64 {str_as_bytes(make(s))}",
        "read(s:borrow string)->i64 {let f=fn()->i64{str_len_bytes(string_as_str(s))}; f()}",
        "read()->i64 {let a=string_as_str(s); let s=1; 0}",
        "read()->i64 {let s=1; let s=2; string_as_str(s)}",
        "read()->i64 {string_as_str(missing)}",
    ] {
        slots(&[parse(function)], 0);
    }
    let mut duplicate = parse(direct);
    let params = &mut duplicate.functions[0].params;
    params.push(params[0].clone());
    slots(&[duplicate], 0);
    slots(
        &[parse(&format!(
            "{direct} @id(\"builtin\") fn string_as_str()->i64{{0}}"
        ))],
        0,
    );
    let consumer = format!(
        "module c; use function @id(\"p\") from provider as string_as_str; @id(\"c\") fn {direct}"
    );
    slots(
        &[
            crate::parse("module provider; @id(\"p\") fn remote()->i64{0}", "p.spx").unwrap(),
            crate::parse(&consumer, "c.spx").unwrap(),
        ],
        0,
    );
    let mut deep = parse(direct);
    let f = &mut deep.functions[0];
    let mut expr = Expr {
        kind: ExprKind::Bool(true),
        span: f.span,
    };
    for _ in 0..129 {
        expr = Expr {
            kind: ExprKind::Unary {
                op: UnaryOp::Not,
                value: Box::new(expr),
            },
            span: f.span,
        };
    }
    f.ensures.push(expr);
    slots(&[deep], 0);
}

#[test]
fn view_calls_keep_scratch_exact_short_floor_sticky_and_drop() {
    let _prior = super::locals::before_view_reads();
    let programs = [crate::parse(SOURCE, "views.spx").unwrap()];
    let index = index_authored(&programs).unwrap();
    for imports in [false, true] {
        let (old, failed, paid, _) = with_limit_usage_refusal(usize::MAX, || {
            discount(&programs[0], &index, imports).unwrap()
        });
        assert!(!failed && paid > 0);
        for (limit, floor) in [(paid, 0), (paid - 1, 0), (0, 0), (paid, 1), (paid + 1, 1)] {
            let ((result, heap), refused, used, first) = with_limit_usage_refusal(limit, || {
                assert!(set_active_floor(floor));
                measure(|| {
                    let result = discounts(&programs[0], &index, &programs, imports)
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
                assert_eq!(result, Ok((old + 4, 0)));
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
