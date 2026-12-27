//! Compare complete CFGs and invoices against the immediate root-vector builder.
use super::*;
use crate::bounded_output::cfg_reservation::CfgReservation;
use crate::bounded_output::with_limit_usage_refusal;
use crate::hir::{DeclarationId, FunctionExecutionId};
use std::mem::size_of;

#[test]
fn root_cursor_prior_builder_is_the_complete_predecessor() {
    use sha2::{Digest, Sha256};
    let current = include_str!("../paid_cfg.rs");
    let prior = include_str!("vector_before.rs");
    let start = "pub(super) fn build<'a>(";
    let prefix = current.split_once(start).unwrap().0;
    let builder = prior
        .split_once(start)
        .unwrap()
        .1
        .split_once("const ROOTMAP_ALLOCATION_STAGE:")
        .unwrap()
        .0;
    let tail = current
        .split_once("// Option uses Vec")
        .unwrap()
        .1
        .split_once("\n#[cfg(test)]\nmod root_cursor_tests;")
        .unwrap()
        .0;
    let tail = tail.replace(
        "const ROOTMAP_ALLOCATION_STAGE: u8 = 3;",
        "const ROOTMAP_ALLOCATION_STAGE: u8 = 2;",
    );
    let restored = format!("{prefix}{start}{builder}// Option uses Vec{tail}");
    assert_eq!(
        format!(
            "{:x}",
            crate::digest_hex::LowerHex(Sha256::digest(restored.as_bytes()))
        ),
        "f5f3162e880328f5fb0b114fcda1a8afa8480e7dd7bda2b7f28a3fab4bb51966"
    );
}

// Every replacement is paid in full. Replay the independent, unfunded HIR
// traversal to count actual pending slots and verify each contiguous subtree.
fn removed_backing(function: &ResolvedFunction, cfg: &Cfg<'_>) -> usize {
    fn slots(len: usize) -> usize {
        let (mut capacity, mut total) = (0usize, 0usize);
        while capacity < len {
            capacity = (capacity * 2).max(4);
            total += capacity;
        }
        total
    }
    let mut later = function.requires.len() + 1 + function.ensures.len();
    let mut peak = later;
    let mut actual = cfg.expressions.iter();
    for root in function
        .requires
        .iter()
        .chain([&function.body])
        .chain(&function.ensures)
    {
        later -= 1;
        let mut subtree = vec![root];
        while let Some(expr) = subtree.pop() {
            assert!(std::ptr::eq(expr, *actual.next().unwrap()));
            push_children(expr, &mut subtree);
            peak = peak.max(subtree.len() + later);
        }
    }
    assert!(actual.next().is_none());
    slots(cfg.expressions.len()) * size_of::<&ResolvedExpr>()
        + slots(peak) * (size_of::<(&ResolvedExpr, &ResolvedExpr)>() - size_of::<&ResolvedExpr>())
}

pub(in crate::loan_plan) fn root_cursor_saving(
    function: &ResolvedFunction,
    current: &Cfg<'_>,
    used: usize,
    debit: usize,
) -> (usize, usize) {
    let ((), refused, previous, first) = with_limit_usage_refusal(usize::MAX, || {
        let owner = CfgReservation::acquire().unwrap();
        let mut work = WorkCounter::new(MAX_LOAN_PLAN_WORK_V1);
        work.allocation = Some(&owner);
        let prior = vector_before::build(function, &mut work).unwrap();
        rootmap_tests::same_cfg(current, &prior);
        assert_eq!(used, work.used);
        assert_eq!(owner.first(), None);
    });
    assert!(!refused && first.is_none());
    let controls = 4 * size_of::<usize>() + size_of::<Option<&&ResolvedExpr>>() + size_of::<bool>();
    let saving = removed_backing(function, current) + size_of::<Vec<&ResolvedExpr>>() - controls;
    assert_eq!(previous - debit, saving);
    (previous, saving)
}

fn mixed() -> ResolvedFunction {
    let source = r#"module app.exits;
@id("app.main") fn main()->i64 {
    let mut index=0;
    while index<4 { index=index+1; if index==2 { return index; }; 0 }
    return 8;
}"#;
    let mut function = crate::hir::resolve(&crate::check(source, "roots.spx").unwrap())
        .unwrap()
        .functions
        .remove(0);
    // Defensive HIR only. Residual operators in contract roots exercise
    // targeting without granting source admission to these synthetic shapes.
    let id = FunctionExecutionId::Monomorphic(function.id.clone());
    let expr = |path: &str, kind| ResolvedExpr {
        id: ExpressionId::new(&id, path),
        ty: ResolvedType::Bool,
        ownership: OwnershipMode::Value,
        kind,
        span: Span::default(),
    };
    let residual = |prefix: &str| {
        let leaf = expr(&format!("{prefix}.leaf"), ResolvedExprKind::Bool(true));
        let inner = expr(
            &format!("{prefix}.option"),
            ResolvedExprKind::TryOption {
                operand: Box::new(leaf),
                option: DeclarationId::new("opt"),
                some_case: DeclarationId::new("opt.some"),
                some_field: DeclarationId::new("opt.some.value"),
                none_case: DeclarationId::new("opt.none"),
                residual_type: crate::hir::resolved_residual_type!(ResolvedType::Bool).unwrap(),
            },
        );
        let outer = expr(
            &format!("{prefix}.result"),
            ResolvedExprKind::Try {
                operand: Box::new(inner),
                result: DeclarationId::new("res"),
                ok_case: DeclarationId::new("res.ok"),
                ok_field: DeclarationId::new("res.ok.value"),
                err_case: DeclarationId::new("res.err"),
                err_field: DeclarationId::new("res.err.value"),
                residual_type: crate::hir::resolved_residual_type!(ResolvedType::Bool).unwrap(),
            },
        );
        expr(
            prefix,
            ResolvedExprKind::Unary {
                op: crate::ast::UnaryOp::Not,
                value: Box::new(outer),
            },
        )
    };
    function.requires.extend([residual("z"), residual("y")]);
    function.ensures.extend([residual("b"), residual("a")]);
    function
}

#[test]
fn root_cursor_mixed_return_and_residual_edges_keep_every_work_frontier() {
    let function = mixed();
    let ((), refused, _, first) = with_limit_usage_refusal(usize::MAX, || {
        let owner = CfgReservation::acquire().unwrap();
        let mut work = WorkCounter::new(MAX_LOAN_PLAN_WORK_V1);
        work.allocation = Some(&owner);
        let cfg = build(&function, &mut work).unwrap();
        let after = |expr: &ResolvedExpr| cfg.node(expr, LoanPointPhase::After).unwrap();
        for root in function.requires.iter().chain(&function.ensures) {
            let ResolvedExprKind::Unary { value, .. } = &root.kind else {
                panic!()
            };
            let ResolvedExprKind::Try { operand, .. } = &value.kind else {
                panic!()
            };
            let ResolvedExprKind::TryOption { operand: leaf, .. } = &operand.kind else {
                panic!()
            };
            for from in [after(operand), after(leaf)] {
                assert!(cfg.edges.contains(&(from, after(root))));
                assert!(!cfg.edges.contains(&(from, after(&function.body))));
            }
        }
        let mut returns = 0;
        for expr in &cfg.expressions {
            if matches!(
                expr.kind,
                ResolvedExprKind::LexicalExit {
                    kind: crate::ast::LexicalExitKind::Return,
                    ..
                }
            ) {
                assert!(cfg.edges.contains(&(after(expr), after(&function.body))));
                returns += 1;
            }
        }
        assert!(returns > 0);
        for limit in 0..=work.used {
            let mut a = WorkCounter::new(limit);
            let mut b = WorkCounter::new(limit);
            a.allocation = Some(&owner);
            b.allocation = Some(&owner);
            match (
                build(&function, &mut a),
                vector_before::build(&function, &mut b),
            ) {
                (Ok(x), Ok(y)) => rootmap_tests::same_cfg(&x, &y),
                (Err(x), Err(y)) => assert_eq!(x, y),
                _ => panic!("CFG changed at work {limit}"),
            }
            assert_eq!(a.used, b.used);
        }
    });
    assert!(!refused && first.is_none());
}

#[test]
fn root_cursor_exact_short_sticky_and_complete_drop() {
    for function in [mixed(), {
        let (program, index) = boundary_tests::fixture_with_uses(127, true);
        program.functions[index].clone()
    }] {
        let observe = |prior, cap| {
            if prior {
                vector_before::rootmap_tests::observe(&function, false, cap)
            } else {
                rootmap_tests::observe(&function, false, cap)
            }
        };
        let funded = |prior| {
            let ((ok, metrics), refused, paid, first) = observe(prior, usize::MAX);
            assert!(ok && !refused && first.is_none());
            assert!(!metrics.invalid && metrics.live == 0 && metrics.allocated <= paid);
            assert_eq!(metrics.allocated, metrics.freed);
            let ((ok, exact), refused, debit, first) = observe(prior, paid);
            assert!(ok && !refused && first.is_none());
            assert_eq!((exact, debit), (metrics, paid));
            for cap in [0, paid - 1] {
                let ((ok, short), refused, debit, first) = observe(prior, cap);
                assert!(!ok && refused && first.is_some() && debit <= cap);
                assert!(!short.invalid && short.live == 0 && short.allocated <= debit);
                assert_eq!(short.allocated, short.freed);
            }
            (metrics, paid)
        };
        let (old, previous) = funded(true);
        let (new, paid) = funded(false);
        let ((cfg, work), refused, debit, first) = with_limit_usage_refusal(usize::MAX, || {
            let owner = CfgReservation::acquire().unwrap();
            let mut work = WorkCounter::new(MAX_LOAN_PLAN_WORK_V1);
            work.allocation = Some(&owner);
            (build(&function, &mut work).unwrap(), work.used)
        });
        assert!(!refused && first.is_none());
        assert_eq!(debit, paid);
        let removed = removed_backing(&function, &cfg);
        assert_eq!(old.allocated - new.allocated, removed);
        assert_eq!(
            root_cursor_saving(&function, &cfg, work, paid),
            (previous, previous - paid)
        );
        eprintln!("root cursor expressions={} paid={previous}->{paid} allocated={}->{} peak={}->{} allocations={}->{}",
            cfg.expressions.len(), old.allocated, new.allocated, old.highwater, new.highwater, old.allocations, new.allocations);
    }
}
