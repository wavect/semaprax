//! Direct non-reentrant function roots in the final uncached projection.
use super::super::{
    ast_program_cost, borrowed_leaf, cost, dependency_identity_max,
    shared_local_callees::modular_pair::selected_estimates, StructuralCost,
};
use super::{prior_roots, with_roots, ROOT_STEP};
use crate::ast::{Expr, ExprKind, Program, UnaryOp};
use crate::bounded_output::{reserve_active_required, set_active_floor, with_limit_usage_refusal};
use crate::hir;
use crate::workspace_graph::{index_authored, synthetic_program};
use std::mem::size_of;

const SOURCE: &str = r#"module roots;
@id("roots.copy") fn copy(x:i64)->i64
    requires x >= 0
    ensures result == x
{ let y = x; y }
@id("roots.main") fn main()->i64 { copy(7) }
"#;

// Do not derive the oracle from the producer's discount constant.
fn carriers() -> usize {
    size_of::<hir::ResolvedBinding>()
        + size_of::<hir::ResolvedStatement>()
        + size_of::<hir::ResolvedFieldInitializer>()
        + size_of::<hir::ResolvedMatchArm>()
        + size_of::<hir::ResolvedMatchPatternField>()
        + size_of::<hir::ResolvedRecordMatchPatternField>()
}

#[test]
fn direct_roots_keep_complete_hir_and_both_module_estimates() {
    let _prior = super::header_tests::previous();
    let checked = crate::check(SOURCE, "roots.spx").unwrap();
    let programs = std::slice::from_ref(&checked);
    let index = index_authored(programs).unwrap();
    let owned = synthetic_program(&checked, &index, programs).unwrap();
    let borrowed = borrowed_leaf::construct(&checked).unwrap();
    let resolved = hir::resolve_source(&borrowed, None).unwrap().0;
    hir::validate(&resolved).unwrap();
    assert_eq!(resolved, hir::resolve(&owned).unwrap());
    assert_eq!(resolved.functions.len(), 2);
    let copy = &resolved.functions[0];
    assert_eq!((copy.requires.len(), copy.ensures.len()), (1, 1));
    let hir::ResolvedExprKind::Block { statements, .. } = &copy.body.kind else {
        panic!("lost authored body")
    };
    assert!(matches!(
        statements.as_slice(),
        [hir::ResolvedStatement::Let { .. }]
    ));
    for function in &resolved.functions {
        for root in function
            .requires
            .iter()
            .chain([&function.body])
            .chain(&function.ensures)
        {
            assert!(!root.id.as_str().is_empty());
        }
    }
    // A provider's own body and contracts never enter the consumer census.
    for imported in [false, true] {
        let mut modules = vec![checked.clone()];
        if imported {
            let text = SOURCE
                .replace(
                    "module roots;",
                    r#"module roots; use function @id("p.id") from provider as remote;"#,
                )
                .replace("copy(7)", "remote(7)");
            modules[0] = crate::parse(&text, "roots.spx").unwrap();
            modules.push(
                crate::parse(
                    r#"module provider; @id("p.id") fn id(x:i64)->i64 ensures result == x {x}"#,
                    "p.spx",
                )
                .unwrap(),
            );
        }
        let p = &modules[0];
        let index = index_authored(&modules).unwrap();
        let max = dependency_identity_max(p, &index, &modules).unwrap();
        let estimate = || {
            let (full, kept) =
                selected_estimates(p, &index, &modules, Some(max), 6, true, None).unwrap();
            [full, kept]
        };
        let (old, failed, paid, _) = with_limit_usage_refusal(usize::MAX, || prior_roots(estimate));
        assert!(!failed);
        let (new, failed, now, _) = with_limit_usage_refusal(usize::MAX, estimate);
        assert!(!failed);
        assert_eq!(now, paid + 2 * (1 + 2 + 4) * ROOT_STEP);
        for (old, new) in old.into_iter().zip(new) {
            let delta = 4 * carriers();
            assert_eq!(old.retained_hir, new.retained_hir + delta);
            assert_eq!(
                old.retained_clone_and_hir,
                new.retained_clone_and_hir + delta
            );
            assert_eq!(old.raw_clone_and_hir, new.raw_clone_and_hir + delta);
            assert_eq!(old.synthetic_ast, new.synthetic_ast);
            assert_eq!(old.runtime, new.runtime);
            assert_eq!(old.transient_import_clone, new.transient_import_clone);
            assert_eq!(old.retained_scratch, new.retained_scratch);
        }
    }
}

fn extra(p: &Program, owners: &[Program]) -> usize {
    let mut raw = StructuralCost::raw_ast(true).with_inline_values(true);
    ast_program_cost(p, &mut raw, true).unwrap();
    let before = cost::exact_absent_storage(&raw).unwrap();
    let index = index_authored(owners).unwrap();
    with_roots(p, &index, std::slice::from_ref(p), true, Some(&mut raw)).unwrap();
    cost::exact_absent_storage(&raw).unwrap() - before
}

#[test]
fn direct_roots_exclude_children_synthetic_and_incomplete_owners() {
    let parse = |s: &str| crate::parse(&format!("module roots; {s}"), "roots.spx").unwrap();
    let amount = |p: &Program| extra(p, std::slice::from_ref(p));
    // The one outer block qualifies. Neither the Let value nor the call
    // contract root nor the arguments gain direct root credit.
    let mut p = parse(r#"@id("read") fn read(x:i64)->i64 requires check(x) {let v=x+1; v}"#);
    assert_eq!(amount(&p), carriers());
    assert_eq!(extra(&p, &[p.clone()]), 0);
    let owner = &mut p.functions[0];
    owner.name_span = owner.span;
    assert_eq!(amount(&p), 0);
    for declaration in [
        "fn main()->i64 {0}",
        r#"@id("r") fn read<T>(x:T)->T {x}"#,
        r#"@id("r") fn read()->i64 {other.method()}"#,
        r#"@id("row") record Row { @id("key") key:i64, } requires key >= 0
            @id("r") fn read()->i64 {0}"#,
        r#"@id("r") fn read()->i64 {let f=fn()->i64{2}; f()}"#,
    ] {
        assert_eq!(amount(&parse(declaration)), 0, "{declaration}");
    }
    let mut p = parse(r#"@id("r") fn read()->i64 {0}"#);
    let mut raw = StructuralCost::raw_ast(true).with_inline_values(true);
    ast_program_cost(&p, &mut raw, true).unwrap();
    let before = cost::exact_absent_storage(&raw).unwrap();
    let f = &mut p.functions[0];
    let span = f.body.span;
    let mut nested = Expr {
        kind: ExprKind::Bool(true),
        span,
    };
    for _ in 0..129 {
        nested = Expr {
            kind: ExprKind::Unary {
                op: UnaryOp::Not,
                value: Box::new(nested),
            },
            span,
        };
    }
    // Inject after pricing the shallow source. The incomplete bounded walk
    // must not mark even the previously priced body as carrier-free.
    f.ensures.push(nested);
    let programs = std::slice::from_ref(&p);
    let index = index_authored(programs).unwrap();
    with_roots(&p, &index, programs, true, Some(&mut raw)).unwrap();
    assert_eq!(cost::exact_absent_storage(&raw).unwrap(), before);
}

#[test]
fn direct_roots_prepay_scratch_exact_short_floor_and_sticky_refusal() {
    let programs = [crate::parse(SOURCE, "roots.spx").unwrap()];
    let p = &programs[0];
    let index = index_authored(&programs).unwrap();
    for imports in [false, true] {
        let run = |limit, floor| {
            let mut raw = StructuralCost::raw_ast(true).with_inline_values(true);
            ast_program_cost(p, &mut raw, imports).unwrap();
            with_limit_usage_refusal(limit, || {
                assert!(set_active_floor(floor));
                let result = with_roots(p, &index, &programs, imports, Some(&mut raw))
                    .map_err(|errors| errors[0].code);
                if result.is_err() {
                    assert!(!reserve_active_required(0));
                }
                result
            })
        };
        let (expected, failed, paid, _) = run(usize::MAX, 0);
        assert!(expected.is_ok() && !failed && paid >= 7 * ROOT_STEP);
        for (limit, floor) in [(paid, 0), (paid - 1, 0), (0, 0), (paid, 1), (paid + 1, 1)] {
            let (result, failed, used, first) = run(limit, floor);
            if limit - floor >= paid {
                assert_eq!(result, expected);
                assert_eq!(used, paid);
                assert!(!failed && first.is_none());
            } else {
                assert_eq!(result, Err("SPX-G171"));
                assert!(failed);
                assert_eq!(first.unwrap().floor, floor);
            }
        }
    }
}
