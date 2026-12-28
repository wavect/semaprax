use super::super::super::{
    ast_program_cost, dependency_identity_max,
    shared_local_callees::modular_pair::selected_estimates,
};
use super::{account, Scratch, StructuralCost};
use crate::ast::{Expr, ExprKind, LetSyntax, Program, Statement};
use crate::bounded_output::{reserve_active_required, set_active_floor, with_limit_usage_refusal};
use crate::hir::{self, ResolvedBinding, ResolvedExprKind, ResolvedStatement};
use crate::test_allocation_observer::{current_metrics, measure};
use crate::workspace_graph::{index_authored, synthetic_program};
use std::mem::size_of;

thread_local! {
    pub(super) static PRIOR: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub(in crate::workspace_graph::expected_projection::mode6_identity) fn previous() -> impl Drop {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            PRIOR.set(self.0);
        }
    }
    Restore(PRIOR.replace(true))
}

pub(in crate::workspace_graph::expected_projection::mode6_identity) fn prior_source() -> String {
    use sha2::{Digest, Sha256};
    let hash = |source: &str| {
        format!(
            "{:x}",
            crate::digest_hex::LowerHex(Sha256::digest(source.as_bytes()))
        )
    };
    let module = include_str!("../mod.rs")
        .strip_suffix("mod statement_headers;\n")
        .unwrap()
        .replace(
            "                        statement_headers::account(scratch, cost, function)?;\n",
            "",
        );
    assert_eq!(
        hash(&module),
        "8c173dd862a3de8eef037a63409ca28ebbb9f996de7093c4ebc4d490d84b7f72"
    );
    let tests = include_str!("../entry_headers/tests.rs")
        .replace(
            "    let module = super::super::statement_headers::tests::prior_source()",
            "    let module = include_str!(\"../mod.rs\")",
        )
        .replace(
            "    let _statements = super::super::statement_headers::tests::previous();\n",
            "",
        );
    assert_eq!(
        hash(&tests),
        "21668f2a5edd6af2fc1565b6196e311fcedebf63920f5eec6fd14bc1d17d13f4"
    );
    let entry = include_str!("../entry_headers.rs")
        .replace("    pub(super) static PRIOR:", "    static PRIOR:");
    assert_eq!(
        hash(&entry),
        "02bb239b3b0cce1accfa123606f24b7a2fe6c480d610fbefd9bd37481967b2c6"
    );
    module
}

fn unit() -> usize {
    let source = size_of::<Statement>() - size_of::<Expr>();
    let extra = size_of::<ResolvedBinding>() * 2 + size_of::<String>();
    (source * 16).saturating_sub(size_of::<ResolvedStatement>() + extra)
}

fn sample(body: &str) -> Program {
    let text = format!(r#"module local; @id("local.main") fn main()->i64 {{ {body} }}"#);
    crate::parse(&text, "local.spx").unwrap()
}

const BODY: &str = "let mut x = 1; let y = x + 1; x = y * 2; x";

#[test]
fn statement_headers_full_retained_and_hir_through_drop() {
    assert!(!prior_source().is_empty());
    let modules = [sample(BODY)];
    let p = &modules[0];
    let index = index_authored(&modules).unwrap();
    let width = dependency_identity_max(p, &index, &modules).unwrap();
    let owned = synthetic_program(p, &index, &modules).unwrap();
    let reference = hir::resolve(&owned).unwrap();
    hir::validate(&reference).unwrap();
    let ResolvedExprKind::Block { statements, .. } = &reference.functions[0].body.kind else {
        panic!("lost authored block")
    };
    let [ResolvedStatement::Let {
        binding: first,
        mutable: true,
        ..
    }, ResolvedStatement::Let {
        binding: second,
        mutable: false,
        ..
    }, ResolvedStatement::Assign {
        binding: target,
        field: None,
        ..
    }] = statements.as_slice()
    else {
        panic!("lost direct statement carriers")
    };
    assert_eq!(first.id, target.id);
    assert_ne!(first.id, second.id);
    let run = |prior: bool, limit| {
        let _guard = prior.then(previous);
        with_limit_usage_refusal(limit, || {
            measure(
                || match selected_estimates(p, &index, &modules, Some(width), 6, true, None) {
                    Ok((full, kept)) => Some([full, kept]),
                    Err(errors) => {
                        assert_eq!(errors[0].code, "SPX-G171");
                        assert!(!reserve_active_required(0));
                        None
                    }
                },
            )
        })
    };
    let _ = run(true, usize::MAX);
    let ((old, old_heap), refused, before, first) = run(true, usize::MAX);
    assert!(!refused && first.is_none());
    let ((new, heap), refused, paid, first) = run(false, usize::MAX);
    assert!(!refused && first.is_none());
    assert_eq!(heap, old_heap);
    assert!(!heap.invalid && heap.live == 0 && heap.allocated == heap.freed);
    let owner = 24 * size_of::<usize>() + 4 * size_of::<Option<usize>>() + 16;
    let step = 48 * size_of::<usize>() + 6 * size_of::<Option<usize>>() + 32;
    assert_eq!(paid, before + 2 * (owner + 3 * step));
    let delta = 3 * unit();
    if cfg!(target_pointer_width = "64") {
        assert!(delta > owner + 3 * step);
    }
    let new = new.unwrap();
    for (old, current) in old.unwrap().into_iter().zip(&new) {
        assert_eq!(old.retained_hir, current.retained_hir + delta);
        assert_eq!(old.raw_clone_and_hir, current.raw_clone_and_hir + delta);
        assert_eq!(
            old.retained_clone_and_hir,
            current.retained_clone_and_hir + delta
        );
        assert_eq!(old.synthetic_ast, current.synthetic_ast);
        assert_eq!(old.runtime, current.runtime);
        assert_eq!(old.transient_import_clone, current.transient_import_clone);
        assert_eq!(old.retained_scratch, current.retained_scratch);
    }
    for (prior, exact) in [(true, before), (false, paid)] {
        for limit in [exact, exact - 1] {
            let ((result, metrics), failed, used, first) = run(prior, limit);
            assert_eq!(result.is_some(), limit == exact);
            assert_eq!(failed, limit != exact);
            assert_eq!(first.is_some(), failed);
            if !failed {
                assert_eq!(used, exact);
            }
            assert!(!metrics.invalid && metrics.live == 0 && metrics.allocated == metrics.freed);
        }
    }
    let (live, construction) = measure(|| {
        let actual = hir::resolve(&owned).unwrap();
        let live = current_metrics().live;
        hir::validate(&actual).unwrap();
        assert_eq!(actual, reference);
        drop(actual);
        live
    });
    assert!(new.iter().all(|arm| live <= arm.retained_hir));
    assert!(!construction.invalid && construction.live == 0);
    assert_eq!(construction.allocated, construction.freed);
    eprintln!("OPT3428 per_arm={delta} pair_payment={before}->{paid} live={live} through_drop={construction:?}");
}

#[test]
fn statement_headers_require_direct_distinct_authored_locals() {
    let check = |p: &Program, owners: &[Program], eligible: usize| {
        let index = index_authored(owners).unwrap();
        let run = |prior: bool| {
            let _guard = prior.then(previous);
            let mut raw = StructuralCost::raw_ast(true).with_inline_values(true);
            ast_program_cost(p, &mut raw, true).unwrap();
            let terms = super::super::with_roots(p, &index, owners, true, Some(&mut raw)).unwrap();
            (terms, raw.total, raw.string_bytes, raw.exact_fixed_discount)
        };
        let (terms, bytes, strings, discount) = run(true);
        assert_eq!(
            run(false),
            (terms, bytes, strings, discount + eligible * unit())
        );
    };
    for (body, expected) in [
        ("0", 0),
        ("let n: i64 = 1; n", 0),
        ("let mut n: i64 = 1; n = 2; n", 0),
        ("let n = 1; let n = 2; n", 0),
        ("let n = 1; n = 2; n", 0),
        ("let n=1; n", 0),
        ("let mut n = 1; n.field = 2; n", 1),
        ("let mut n = 1; n += 2; n", 1),
        ("let n = 1; let f = fn()->i64{2}; f()", 0),
        ("let n = 1; other.method()", 0),
        ("let n = if true { let x = 1; x } else { 0 }; n", 1),
    ] {
        let p = sample(body);
        check(&p, std::slice::from_ref(&p), expected);
    }
    let dense = (0..33)
        .map(|i| format!("let saved{i} = {i}; "))
        .collect::<String>();
    for p in [
        sample(&format!("{dense}0")),
        crate::parse("module local; fn main()->i64 { let n = 1; n }", "l.spx").unwrap(),
        crate::parse(
            r#"module local; @id("read") fn read<T>(x:T)->T {let y = x;y}"#,
            "l.spx",
        )
        .unwrap(),
        crate::parse(
            r#"module local; @id("read") fn read(n:i64)->i64 {let n = 1;n}"#,
            "l.spx",
        )
        .unwrap(),
    ] {
        check(&p, std::slice::from_ref(&p), 0);
    }
    let p = sample(BODY);
    let separate_owner = p.clone();
    check(&p, &[separate_owner], 0);
    for generated in [true, false] {
        let mut p = sample(BODY);
        let ExprKind::Block { statements, .. } = &mut p.functions[0].body.kind else {
            panic!()
        };
        let Statement::Let {
            syntax,
            name_span,
            span,
            ..
        } = &mut statements[0]
        else {
            panic!()
        };
        if generated {
            *syntax = LetSyntax::RangeFor;
        } else {
            *name_span = *span;
        }
        check(&p, std::slice::from_ref(&p), 0);
    }
}

#[test]
fn statement_headers_prepay_hits_misses_floor_and_sticky_refusals() {
    let owner = super::OWNER;
    let probe = super::PROBE;
    for (body, visited, hits) in [("0", 0, 0), ("let n: i64 = 0; n", 1, 0), (BODY, 3, 3)] {
        let p = sample(body);
        let fresh = || {
            let mut raw = StructuralCost::raw_ast(true).with_inline_values(true);
            ast_program_cost(&p, &mut raw, true).unwrap();
            raw
        };
        let base = fresh();
        let exact = owner + visited * probe;
        let mut limits = vec![
            (0, 0),
            (owner - 1, 0),
            (exact, 1),
            (exact, 0),
            (exact + 1, 1),
        ];
        for turn in 1..=visited {
            limits.push((owner + turn * probe - 1, 0));
        }
        for (limit, floor) in limits {
            let mut raw = fresh();
            let ((ok, heap), refused, paid, first) = with_limit_usage_refusal(limit, || {
                assert!(set_active_floor(floor));
                measure(|| {
                    let ok =
                        account(&Scratch::new(usize::MAX), &mut raw, &p.functions[0]).is_some();
                    if !ok {
                        assert!(!reserve_active_required(0));
                        assert!(!reserve_active_required(1));
                    }
                    ok
                })
            });
            assert_eq!(ok, limit - floor >= exact);
            assert_eq!(refused, !ok);
            assert!(!heap.invalid && heap.allocated == 0 && heap.live == 0);
            if ok {
                assert_eq!(paid, exact);
                assert!(first.is_none());
            } else {
                let refused = first.unwrap();
                assert_eq!(refused.floor, floor);
                assert_eq!(
                    refused.requested,
                    if limit - floor < owner { owner } else { probe }
                );
            }
            assert_eq!(
                raw.exact_fixed_discount,
                base.exact_fixed_discount + if ok { hits * unit() } else { 0 }
            );
        }
        let mut raw = fresh();
        assert!(account(&Scratch::new(exact - 1), &mut raw, &p.functions[0]).is_none());
        assert_eq!(raw.exact_fixed_discount, base.exact_fixed_discount);
        assert!(account(&Scratch::new(exact), &mut raw, &p.functions[0]).is_some());
        if hits > 0 && unit() > 0 {
            raw.exact_fixed_discount = usize::MAX;
            assert!(account(&Scratch::new(exact), &mut raw, &p.functions[0]).is_none());
            assert_eq!(raw.exact_fixed_discount, usize::MAX);
        }
    }
}
