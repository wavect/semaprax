use super::super::super::{
    borrowed_leaf, dependency_identity_max, shared_local_callees::modular_pair::selected_estimates,
};
use super::super::{discount, discounts};
use crate::ast::{Expr, ExprKind, Program, UnaryOp};
use crate::bounded_output::{reserve_active_required, set_active_floor, with_limit_usage_refusal};
use crate::cleanup::CleanupStorageOrigin;
use crate::cleanup_plan::StorageId;
use crate::hir::{self, OwnershipMode, ResolvedExprKind, ResolvedType};
use crate::test_allocation_observer::measure;
use crate::workspace_graph::{index_authored, synthetic_program, HIR_IDENTITY_COPY_FACTOR};

const SOURCE: &str = r#"module results;
@id("results.main") fn main() -> i64 {
    let start = 2;
    let first = if start > 0 { start } else { 3 };
    let second = if true { first } else { start };
    second
}"#;

// The first If adds two slots for its named branch and two for itself.
// The second adds both branches and itself. The two newly active bindings
// each contribute one later read. The function root stays fully charged.
const EXTRA: usize = 4 + 6 + 2;

fn slots(programs: &[Program], extra: usize) {
    let program = programs.last().unwrap();
    let index = index_authored(programs).unwrap();
    for imports in [false, true] {
        let baseline = discount(program, &index, imports).unwrap();
        assert_eq!(
            discounts(program, &index, programs, imports).unwrap(),
            (baseline + extra, 0)
        );
    }
}

#[test]
fn scalar_results_preserve_complete_hir_and_both_estimates() {
    let programs = [crate::check(SOURCE, "results.spx").unwrap()];
    slots(&programs, EXTRA);
    let program = &programs[0];
    let index = index_authored(&programs).unwrap();
    let copies = programs.clone();
    let foreign = index_authored(&copies).unwrap();
    let maximum = dependency_identity_max(program, &index, &programs).unwrap();
    for imports in [false, true] {
        assert_eq!(
            discounts(program, &index, &copies, imports).unwrap(),
            (discount(program, &index, imports).unwrap(), 0)
        );
    }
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
            EXTRA * maximum * HIR_IDENTITY_COPY_FACTOR
        );
    }

    let owned = synthetic_program(program, &index, &programs).unwrap();
    let leaf = borrowed_leaf::construct(program).unwrap();
    let resolved = hir::resolve_source(&leaf, None).unwrap().0;
    hir::validate(&resolved).unwrap();
    assert_eq!(hir::resolve(&owned).unwrap(), resolved);
    let function = &resolved.functions[0];
    let mut branches = 0;
    hir::function_value::walk(function, |expr| {
        if let ResolvedExprKind::If {
            then_branch,
            else_branch,
            ..
        } = &expr.kind
        {
            branches += 1;
            for value in [expr, then_branch.as_ref(), else_branch.as_ref()] {
                assert_eq!(value.ty, ResolvedType::I64);
                assert_eq!(value.ownership, OwnershipMode::Value);
                assert!(!value.id.as_str().is_empty());
                assert!(function.cleanup.slots.iter().all(|slot| !matches!(
                    &slot.origin, CleanupStorageOrigin::Temporary { expression } if expression == &value.id
                )));
                assert!(function.cleanup_plan.slots.iter().all(|slot| !matches!(
                    &slot.storage, StorageId::Temporary(id) if id == &value.id
                )));
            }
        }
    });
    assert_eq!(branches, 2);

    let invalid = SOURCE.replace("{ 3 }", "{ \"owned\" }");
    let programs = [crate::parse(&invalid, "invalid.spx").unwrap()];
    let index = index_authored(&programs).unwrap();
    let owned = synthetic_program(&programs[0], &index, &programs).unwrap();
    let leaf = borrowed_leaf::construct(&programs[0]).unwrap();
    let expected = hir::resolve(&owned).unwrap_err();
    assert!(!expected.is_empty());
    assert_eq!(hir::resolve_source(&leaf, None).err().unwrap(), expected);
}

#[test]
fn scalar_results_require_both_branches_and_distinct_local_authority() {
    let parse = |function: &str| {
        crate::parse(
            &format!("module results; @id(\"read\") fn {function}"),
            "results.spx",
        )
        .unwrap()
    };
    let ordinary = "read(n:i64)->i64 {let prepared=1; if true {n} else {other()}}";
    slots(
        &[parse(&format!(
            "{ordinary} @id(\"o\") fn other()->i64{{1}}"
        ))],
        6,
    );
    // Only the independently scalar branch gets credit. Its parent and
    // sibling keep all slots under uncertainty.
    for suffix in [
        "",
        " @id(\"o\") fn other()->string{\"x\"}",
        " @id(\"o\") fn other(x:i64)->i64{x}",
        " @id(\"a\") fn other()->i64{1} @id(\"b\") fn other()->i64{2}",
    ] {
        slots(&[parse(&format!("{ordinary}{suffix}"))], 2);
    }
    for function in [
        "read(n:i64)->i64 {n}",
        "read(n:i64)->i64 {if true {1} else {2}}",
        "read(n:i64)->i64 {let a=match true {true=>1,false=>2,};a}",
        "read(n:i64)->i64 {let a=match true {true=>n,false=>2,};a}",
        "read(n:i64)->i64 {let n=1; if true {n} else {2}}",
        "read(n:i64)->i64 {if true {missing} else {2}}",
        "read(n:string)->string {if true {n} else {\"x\"}}",
        "read(n:borrow string)->i64 {if true {n} else {2}}",
        "read<T>(n:i64,x:T)->i64 {if true {n} else {2}}",
        "read(n:i64)->i64 {let f=fn()->i64{1}; if true {n} else {2}}",
        "read()->i64 {let x=if true {y} else {2}; let y=1; x}",
        "read()->i64 {let x=if true {let y=1; 0} else {y}; x}",
    ] {
        slots(&[parse(function)], 0);
    }
    let consumer = format!(
        "module c; use function @id(\"p\") from provider as other; @id(\"c\") fn {ordinary}"
    );
    slots(
        &[
            crate::parse("module provider; @id(\"p\") fn remote()->i64{0}", "p.spx").unwrap(),
            crate::parse(&consumer, "c.spx").unwrap(),
        ],
        2,
    );
    let mut deep = parse("read(n:i64)->i64 {if true {n} else {2}}");
    let function = &mut deep.functions[0];
    let mut expr = Expr {
        kind: ExprKind::Bool(true),
        span: function.span,
    };
    for _ in 0..129 {
        expr = Expr {
            kind: ExprKind::Unary {
                op: UnaryOp::Not,
                value: Box::new(expr),
            },
            span: function.span,
        };
    }
    function.ensures.push(expr);
    slots(&[deep], 0);
}

#[test]
fn scalar_results_keep_scratch_exact_short_floor_sticky_and_drop() {
    let programs = [crate::parse(SOURCE, "results.spx").unwrap()];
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
                assert_eq!(result, Ok((old + EXTRA, 0)));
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

#[test]
fn scalar_results_cover_normalizer_document_branches_without_view_credit_overlap() {
    // This dependency has borrowed parameters but no direct view operations.
    // A copy preserves the old parameter evidence (the same authored index)
    // while disabling the exact module witness for the new result proof.
    let source = include_str!("../../../../../std/data-json-doc/src/doc.spx");
    let programs = [crate::parse(source, "doc.spx").unwrap()];
    let program = &programs[0];
    let copies = programs.clone();
    let index = index_authored(&programs).unwrap();
    let maximum = dependency_identity_max(program, &index, &programs).unwrap();
    for imports in [false, true] {
        let (old, before) = discounts(program, &index, &copies, imports).unwrap();
        let (new, after) = discounts(program, &index, &programs, imports).unwrap();
        assert_eq!((before, after), (0, 0));
        // number_end alone has 18 additional Block/If results and 18
        // subsequent reads of head, integer and fraction. Keep the body root.
        assert!(new >= old + 54);
        eprintln!(
            "OPT3281 doc imports={imports} extra_slots={} forecast_bytes_removed={}",
            new - old,
            (new - old) * maximum * HIR_IDENTITY_COPY_FACTOR
        );
    }
}
