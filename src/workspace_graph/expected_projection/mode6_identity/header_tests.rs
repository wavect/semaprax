//! Only the authored header changes. Run the entire previous pair, including
//! its source census, projection, import processing and every lender invoice.
use super::super::{
    ast_program_cost, dependency_identity_max,
    shared_local_callees::modular_pair::selected_estimates, StructuralCost,
};
use super::with_roots;
use crate::ast::{Expr, Function, Program, Type};
use crate::bounded_output::{reserve_active_required, set_active_floor, with_limit_usage_refusal};
use crate::hir;
use crate::test_allocation_observer::{current_metrics, measure};
use crate::workspace_graph::{index_authored, synthetic_program};
use std::mem::size_of;

thread_local! {
    static PRIOR: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub(super) fn previous_selected() -> bool {
    PRIOR.get()
}

pub(super) struct Restore(bool);
impl Drop for Restore {
    fn drop(&mut self) {
        PRIOR.set(self.0);
    }
}
pub(super) fn previous() -> Restore {
    Restore(PRIOR.replace(true))
}

#[test]
fn function_header_recovers_complete_predecessor_and_root_invoice() {
    use sha2::{Digest, Sha256};
    let digest = |text: &str| {
        format!(
            "{:x}",
            crate::digest_hex::LowerHex(Sha256::digest(text.as_bytes()))
        )
    };
    let prior = super::byte_reads::tests::prior_source();
    let current = prior
        .split_once("\n// ast_program_cost calls function_signature")
        .unwrap()
        .0;
    let (a, change) = current
        .split_once("            // BEGIN exact function header\n")
        .unwrap();
    let b = change
        .split_once("            // END exact function header\n")
        .unwrap()
        .1;
    assert_eq!(
        digest(&format!("{a}{b}")),
        "7789ed1155f1e993500d0aa84b9d6cabd9808211cdcceb5d0c26ac21d138ca95"
    );
    let test = include_str!("root_tests.rs")
        .replace("    let _prior = super::header_tests::previous();\n", "");
    assert_eq!(
        digest(&test),
        "777a0e5e8b13f99d28bb8c2aaca0069bdcd075f57164260365754d4a3d178077"
    );
}

// Independent reconstruction. The declaration, queue, template and instance
// allowance stays present even for one non-generic function.
fn saving() -> usize {
    let old = 16 * (size_of::<Function>() - size_of::<Expr>() - size_of::<Type>());
    let kept = size_of::<hir::ResolvedFunction>()
        + size_of::<hir::ResolvedFunctionTemplate>()
        + size_of::<hir::ResolvedFunctionInstance>()
        + size_of::<crate::cleanup::CleanupInventory>()
        + size_of::<crate::cleanup_plan::CleanupPlan>()
        + crate::loan_plan::REACHABILITY_FIXED_BYTES
        + size_of::<hir::Declaration>();
    old.saturating_sub(kept)
}

const SOURCE: &str = r#"module headers;
@id("headers.step") fn step(x:i64)->i64 requires x >= 0 ensures result > x { x+1 }
@id("headers.main") fn main()->i64 {step(4)}
"#;

#[test]
fn function_header_full_and_retained_price_authored_only_through_drop() {
    let _storage = super::parameter_reads::previous();
    for imported in [false, true] {
        let mut programs = vec![crate::parse(SOURCE, "headers.spx").unwrap()];
        if imported {
            let consumer = SOURCE
                .replace(
                    "module headers;",
                    r#"module headers; use function @id("provider.inc") from provider as inc;"#,
                )
                .replace("step(4)", "step(inc(3))");
            programs[0] = crate::parse(&consumer, "headers.spx").unwrap();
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
        assert_eq!(resolved.functions.len(), 2 + usize::from(imported));
        drop(resolved);
        // Observe the actual full synthetic HIR with its input already held.
        // The first resolution above warms the process prelude. Keep imports
        // live through validation, so compare only with the full arm.
        let (live, construction) = measure(|| {
            let hir = hir::resolve(&synthetic).unwrap();
            let live = current_metrics().live;
            hir::validate(&hir).unwrap();
            drop(hir);
            live
        });
        assert!(live > 0 && !construction.invalid);
        assert_eq!(construction.live, 0);
        assert_eq!(construction.allocated, construction.freed);
        let run = |prior: bool| {
            let _guard = prior.then(previous);
            with_limit_usage_refusal(usize::MAX, || {
                measure(|| {
                    let (full, retained) =
                        selected_estimates(p, &index, &programs, Some(maximum), 6, true, None)
                            .unwrap();
                    [full, retained]
                })
            })
        };
        // Initialize process-local tables before collecting either observation.
        let _ = run(true);
        let ((before, old_heap), failed, old_paid, first) = run(true);
        assert!(!failed && first.is_none());
        let ((after, heap), failed, paid, first) = run(false);
        assert!(!failed && first.is_none());
        assert_eq!(heap, old_heap);
        assert!(!heap.invalid && heap.live == 0 && heap.allocated == heap.freed);
        assert!(construction.highwater <= after[0].retained_hir);
        eprintln!(
            "OPT3339 imported={imported} synthetic_hir_live={live} through_drop={construction:?}"
        );
        let delta = 2 * saving();
        #[cfg(target_pointer_width = "64")]
        assert!(delta > 0);
        assert_eq!(
            paid,
            old_paid
                + if delta == 0 {
                    0
                } else {
                    4 * super::HEADER_STEP
                }
        );
        for (old, new) in before.into_iter().zip(after) {
            assert_eq!(old.retained_hir, new.retained_hir + delta);
            assert_eq!(old.raw_clone_and_hir, new.raw_clone_and_hir + delta);
            assert_eq!(
                old.retained_clone_and_hir,
                new.retained_clone_and_hir + delta
            );
            assert_eq!(old.synthetic_ast, new.synthetic_ast);
            assert_eq!(old.transient_import_clone, new.transient_import_clone);
            assert_eq!(old.runtime, new.runtime);
            assert_eq!(old.retained_scratch, new.retained_scratch);
            eprintln!("OPT3339 imported={imported} before={} after={} pair_payment={old_paid}->{paid} heap={heap:?}",old.retained_hir,new.retained_hir);
        }
    }
}

#[test]
fn function_header_keeps_empty_generic_foreign_and_malformed_owners_full() {
    let _entries = super::entry_headers::previous();
    let check = |program: &Program, owners: &[Program]| {
        let index = index_authored(owners).unwrap();
        let run = |prior: bool| {
            let _guard = prior.then(previous);
            let mut raw = StructuralCost::raw_ast(true).with_inline_values(true);
            ast_program_cost(program, &mut raw, true).unwrap();
            let terms = with_roots(
                program,
                &index,
                std::slice::from_ref(program),
                true,
                Some(&mut raw),
            )
            .unwrap();
            (terms, raw.total, raw.exact_fixed_discount)
        };
        assert_eq!(run(true), run(false));
    };
    for body in [
        "fn main()->i64 { 0 }",
        r#"@id("r") fn read<T>(x:T)->T {x}"#,
        r#"@id("r") fn read()->i64 { let f=fn()->i64{2}; f() }"#,
        r#"@id("r") fn read()->i64 { other.method() }"#,
        r#"@id("row") record Row { @id("key") key:i64, } requires key>=0
        @id("r") fn read()->i64 {0}"#,
    ] {
        let p = crate::parse(&format!("module headers; {body}"), "h.spx").unwrap();
        check(&p, std::slice::from_ref(&p));
    }
    let mut p = crate::parse(SOURCE, "h.spx").unwrap();
    check(&p, &[p.clone()]);
    for f in &mut p.functions {
        f.name_span = f.span;
    }
    check(&p, std::slice::from_ref(&p));
    p.functions.clear();
    check(&p, std::slice::from_ref(&p));
}

#[test]
fn function_header_active_scratch_exact_short_floor_and_sticky_refusal() {
    let programs = [crate::parse(SOURCE, "headers.spx").unwrap()];
    let p = &programs[0];
    let index = index_authored(&programs).unwrap();
    for imports in [false, true] {
        for prior in [true, false] {
            let _guard = prior.then(previous);
            let run = |limit, floor| {
                let mut raw = StructuralCost::raw_ast(true).with_inline_values(true);
                ast_program_cost(p, &mut raw, imports).unwrap();
                with_limit_usage_refusal(limit, || {
                    assert!(set_active_floor(floor));
                    let result = with_roots(p, &index, &programs, imports, Some(&mut raw))
                        .map_err(|errors| errors[0].code);
                    if result.is_err() {
                        assert!(!reserve_active_required(0));
                        assert!(!reserve_active_required(1));
                    }
                    result
                })
            };
            let (expected, failed, paid, _) = run(usize::MAX, 0);
            assert!(expected.is_ok() && !failed && paid > 0);
            for (limit, floor) in [(0, 0), (paid - 1, 0), (paid, 0), (paid, 1), (paid + 1, 1)] {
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
}
