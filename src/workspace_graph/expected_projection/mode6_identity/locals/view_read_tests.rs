use super::super::super::{
    borrowed_leaf, dependency_identity_max, shared_local_callees::modular_pair::selected_estimates,
};
use super::super::{discounts, view_call_tests::SOURCE};
use super::before_view_reads;
use crate::ast::{Expr, ExprKind, Program, UnaryOp};
use crate::bounded_output::{reserve_active_required, set_active_floor, with_limit_usage_refusal};
use crate::cleanup::CleanupStorageOrigin;
use crate::cleanup_plan::StorageId;
use crate::hir::{self, OwnershipMode, ResolvedExprKind, ResolvedStatement, ResolvedType};
use crate::test_allocation_observer::measure;
use crate::workspace_graph::{index_authored, synthetic_program, HIR_IDENTITY_COPY_FACTOR};

fn prior<T>(f: impl FnOnce() -> T) -> T {
    let _reset = before_view_reads();
    f()
}

fn extra(programs: &[Program], expected: usize) {
    let index = index_authored(programs).unwrap();
    let program = programs.last().unwrap();
    for imports in [false, true] {
        let run = || discounts(program, &index, programs, imports).unwrap();
        let (old, text) = prior(run);
        assert_eq!(run(), (old + expected, text));
    }
}

#[test]
fn view_local_reads_retain_place_ids_loans_and_both_forecasts() {
    // All four #3274 calls are already credited. The additional four
    // occurrences are slice, text, encoded and view, each used once.
    let programs = [crate::check(SOURCE, "views.spx").unwrap()];
    extra(&programs, 4);
    let program = &programs[0];
    let index = index_authored(&programs).unwrap();
    let maximum = dependency_identity_max(program, &index, &programs).unwrap();
    let estimates = || {
        let (full, retained) =
            selected_estimates(program, &index, &programs, Some(maximum), 6, true, None).unwrap();
        [full, retained]
    };
    for (old, new) in prior(estimates).into_iter().zip(estimates()) {
        let delta = 4 * maximum * HIR_IDENTITY_COPY_FACTOR;
        assert_eq!(old.synthetic_ast, new.synthetic_ast);
        assert_eq!(old.runtime, new.runtime);
        assert_eq!(old.transient_import_clone, new.transient_import_clone);
        assert_eq!(old.retained_hir, new.retained_hir + delta);
        assert_eq!(old.raw_clone_and_hir, new.raw_clone_and_hir + delta);
        assert_eq!(
            old.retained_clone_and_hir,
            new.retained_clone_and_hir + delta
        );
    }
    let owned = synthetic_program(program, &index, &programs).unwrap();
    let leaf = borrowed_leaf::construct(program).unwrap();
    let resolved = hir::resolve_source(&leaf, None).unwrap().0;
    hir::validate(&resolved).unwrap();
    assert_eq!(hir::resolve(&owned).unwrap(), resolved);
    let function = &resolved.functions[0];
    assert!(!function.loan_plan.loans.is_empty());
    let ResolvedExprKind::Block { statements, .. } = &function.body.kind else {
        panic!("missing main block")
    };
    let roots = [1, 5, 6, 3].map(|i| {
        let ResolvedStatement::Let { binding, .. } = &statements[i] else {
            panic!("missing view binding")
        };
        &binding.id
    });
    let mut reads = [0; 4];
    hir::function_value::walk(function, |expr| {
        // str_as_bytes(text) retains the root in its BorrowPlace rather
        // than a separate child. Both forms retain the expression ID.
        let place = match &expr.kind {
            ResolvedExprKind::Place(place) | ResolvedExprKind::BorrowPlace { place, .. } => place,
            _ => return,
        };
        let Some(i) = roots.iter().position(|root| *root == &place.root) else {
            return;
        };
        reads[i] += 1;
        assert!(!expr.id.as_str().is_empty() && place.projections.is_empty());
        assert_eq!(expr.ty, ResolvedType::SliceU8);
        assert_eq!(expr.ownership, OwnershipMode::Borrow);
        assert!(function.cleanup.slots.iter().all(|slot| !matches!(
            &slot.origin, CleanupStorageOrigin::Temporary { expression } if expression == &expr.id
        )));
        assert!(function.cleanup_plan.slots.iter().all(|slot| !matches!(
            &slot.storage, StorageId::Temporary(id) if id == &expr.id
        )));
    });
    assert_eq!(reads, [1; 4]);

    let invalid = SOURCE.replace("bytes_as_slice(buffer)", "bytes_as_slice(raw)");
    let programs = [crate::parse(&invalid, "invalid.spx").unwrap()];
    let index = index_authored(&programs).unwrap();
    let owned = synthetic_program(&programs[0], &index, &programs).unwrap();
    let leaf = borrowed_leaf::construct(&programs[0]).unwrap();
    let errors = hir::resolve(&owned).unwrap_err();
    assert!(!errors.is_empty());
    assert_eq!(hir::resolve_source(&leaf, None).err().unwrap(), errors);
}

#[test]
fn view_local_reads_require_direct_unambiguous_scoped_initializers() {
    let parse = |function: &str| {
        crate::parse(
            &format!("module v; @id(\"v.f\") fn {function}"),
            "views.spx",
        )
        .unwrap()
    };
    let direct =
        "f(s:borrow string)->i64 {let t=string_as_str(s); str_len_bytes(t)+str_len_bytes(t)}";
    extra(&[parse(direct)], 2);
    // Reading the initial view earns one slot. Its alias is no new proof.
    extra(
        &[parse(
            "f(s:borrow string)->i64 {let t=string_as_str(s); let u=t; str_len_bytes(u)}",
        )],
        1,
    );
    for function in [
        "f(s:borrow string)->i64 {let mut t=string_as_str(s); str_len_bytes(t)}",
        "f(s:borrow string)->i64 {let t=string_as_str(s); str_len_bytes(t)+other.method()}",
        "f(s:borrow string)->i64 {let t={string_as_str(s)}; str_len_bytes(t)}",
        "f(s:borrow string)->i64 {let t=if true {string_as_str(s)} else {string_as_str(s)}; str_len_bytes(t)}",
        "f(s:borrow string)->i64 {let t=string_as_str(s); let t=string_as_str(s); str_len_bytes(t)}",
        "f(s:borrow string)->i64 {let t=string_as_str(s); let string_as_str=1; str_len_bytes(t)}",
        "f(s:borrow string)->i64 {let t=string_as_str(s); let f=fn()->i64{1}; str_len_bytes(t)}",
        "f<T>(s:borrow string,x:T)->i64 {let t=string_as_str(s); str_len_bytes(t)}",
        "f(s:borrow string)->i64 {let n=str_len_bytes(t); let t=string_as_str(s); n}",
        "f(s:borrow string)->i64 {let n={let t=string_as_str(s); 0}; str_len_bytes(t)}",
        "f(s:borrow string)->i64 {let t=string_as_str(missing); str_len_bytes(t)}",
        "f(s:borrow string)->i64 {let t=string_as_str(s,s); str_len_bytes(t)}",
    ] {
        extra(&[parse(function)], 0);
    }
    let provider = crate::parse("module p; @id(\"p.f\") fn g()->i64{0}", "p.spx").unwrap();
    let consumer = format!(
        "module v; use function @id(\"p.f\") from p as string_as_str; @id(\"v.f\") fn {direct}"
    );
    extra(&[provider, crate::parse(&consumer, "v.spx").unwrap()], 0);
    let programs = [parse(direct)];
    let index = index_authored(&programs).unwrap();
    let foreign = programs.clone();
    let run = || discounts(&programs[0], &index, &foreign, true).unwrap();
    assert_eq!(prior(run), run());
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
    extra(&[deep], 0);
}

#[test]
fn view_local_reads_preserve_exact_short_floor_sticky_and_drop() {
    let programs = [crate::parse(SOURCE, "views.spx").unwrap()];
    let index = index_authored(&programs).unwrap();
    for imports in [false, true] {
        let run = |limit, floor| {
            with_limit_usage_refusal(limit, || {
                assert!(set_active_floor(floor));
                measure(|| {
                    let result = discounts(&programs[0], &index, &programs, imports)
                        .map_err(|errors| errors[0].code);
                    if result.is_err() {
                        assert!(!reserve_active_required(0));
                    }
                    result
                })
            })
        };
        let ((slots, _), failed, paid, _) = prior(|| run(usize::MAX, 0));
        assert!(!failed && paid > 0);
        let (slots, text) = slots.unwrap();
        for (limit, floor) in [(paid, 0), (paid - 1, 0), (0, 0), (paid, 1), (paid + 1, 1)] {
            let before = prior(|| run(limit, floor));
            let ((result, heap), refused, used, first) = run(limit, floor);
            assert_eq!(before.0 .1, heap);
            assert_eq!((before.1, before.2, before.3), (refused, used, first));
            assert!(!heap.invalid && heap.live == 0);
            assert_eq!(heap.allocated, heap.freed);
            if limit - floor >= paid {
                assert_eq!(result, Ok((slots + 4, text)));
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
fn view_local_reads_cover_normalizer_and_shiftsim_call_sites() {
    for (source, minimum) in [
        (
            include_str!("../../../../../examples/catalog-normalizer-project/src/tests.spx"),
            7,
        ),
        (
            include_str!(
                "../../../../../examples/shiftsim-typed-record-successor/src/schedule.spx"
            ),
            2,
        ),
    ] {
        let programs = [crate::parse(source, "source.spx").unwrap()];
        let index = index_authored(&programs).unwrap();
        for imports in [false, true] {
            let run = || discounts(&programs[0], &index, &programs, imports).unwrap();
            let (old, text) = prior(run);
            let (new, after) = run();
            assert_eq!(text, after);
            assert!(new >= old + minimum);
            eprintln!(
                "OPT3292 {} imports={imports} extra_slots={}",
                programs[0].module,
                new - old
            );
        }
    }
}
