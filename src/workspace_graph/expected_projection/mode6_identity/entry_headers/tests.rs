use super::super::super::{
    ast_program_cost, dependency_identity_max,
    shared_local_callees::modular_pair::selected_estimates,
};
use super::{account, previous, Scratch, StructuralCost};
use crate::bounded_output::{reserve_active_required, set_active_floor, with_limit_usage_refusal};
use crate::hir;
use crate::test_allocation_observer::{current_metrics, measure};
use crate::workspace_graph::{index_authored, synthetic_program};
use std::mem::size_of;

pub(in crate::workspace_graph::expected_projection::mode6_identity) fn prior_source() -> String {
    use sha2::{Digest, Sha256};
    let hash = |source: &str| {
        format!(
            "{:x}",
            crate::digest_hex::LowerHex(Sha256::digest(source.as_bytes()))
        )
    };
    let module = super::super::statement_headers::tests::prior_source()
        .replace("mod entry_headers;\n", "")
        .replace(
            "    if let Some(cost) = raw.as_deref_mut() {\n        entry_headers::account(declared.scratch, cost)?;\n    }\n",
            "",
        );
    assert_eq!(
        hash(&module),
        "7c91498e8bced5c0fc0a0554ff3884f0f81658ba78dca6682798269efe27b468"
    );
    let tests = include_str!("../parameter_reads/tests.rs")
        .replace(
            "    let header = super::super::entry_headers::tests::prior_header();\n    let source = header.replace(",
            "    let source = include_str!(\"../header_tests.rs\").replace(",
        )
        .replace("    let _entries = super::super::entry_headers::previous();\n", "")
        .replace(
            "    let original_module = super::super::entry_headers::tests::prior_source();\n    let (prefix, changed) = original_module\n",
            "    let (prefix, changed) = include_str!(\"../mod.rs\")\n",
        );
    assert_eq!(
        hash(&tests),
        "baea2b42655501f96a262ebc42bc322fae7014d6e2ac777856e87b2e9220ea5f"
    );
    let parameter = include_str!("../parameter_reads.rs")
        .replace("    pub(super) static PRIOR:", "    static PRIOR:");
    assert_eq!(
        hash(&parameter),
        "8339d0c50b0574d46b5688c8ec49471293e8309adce690a44a3bf27862dcc486"
    );
    module
}

pub(in crate::workspace_graph::expected_projection::mode6_identity) fn prior_header() -> String {
    use sha2::{Digest, Sha256};
    let header = include_str!("../header_tests.rs").replace(
        "    let _entries = super::entry_headers::previous();\n    let check = |program:",
        "    let check = |program:",
    );
    assert_eq!(
        format!(
            "{:x}",
            crate::digest_hex::LowerHex(Sha256::digest(header.as_bytes()))
        ),
        "5d809c12b7c2c64b264590f189b9f401db29f7c548fe84fb40073d1f00d09bd2"
    );
    header
}

// Recompute all four header widths from the actual entry fields, independent
// of the expression and function accounting constants.
fn headers() -> usize {
    size_of::<Vec<crate::cleanup::CleanupStorageId>>()
        + size_of::<Vec<crate::cleanup::ConditionalVariantEntry>>()
        + size_of::<Vec<crate::cleanup_plan::CleanupPlace>>()
        + size_of::<Vec<crate::cleanup_plan::ConditionalVariantEntry>>()
}

fn step() -> usize {
    16 * size_of::<usize>() + 6 * size_of::<Option<usize>>() + 8
}

#[test]
fn entry_headers_pay_empty_misses_overflow_and_sticky_limits() {
    let empty = || StructuralCost::raw_ast(true).with_inline_values(true);
    for (limit, floor) in [
        (0, 0),
        (step() - 1, 0),
        (step(), 1),
        (step(), 0),
        (step() + 1, 1),
    ] {
        let mut raw = empty();
        let ((ok, heap), refused, paid, first) = with_limit_usage_refusal(limit, || {
            assert!(set_active_floor(floor));
            measure(|| {
                let ok = account(&Scratch::new(usize::MAX), &mut raw).is_some();
                if !ok {
                    assert!(!reserve_active_required(0));
                }
                ok
            })
        });
        assert_eq!(ok, limit - floor >= step());
        assert_eq!(refused, !ok);
        assert_eq!(
            first.map(|r| (r.requested, r.floor)),
            (!ok).then_some((step(), floor))
        );
        assert_eq!(paid, if ok { step() } else { 0 });
        assert_eq!(raw.exact_fixed_discount, 0);
        assert!(!heap.invalid && heap.allocated == 0 && heap.live == 0);
    }
    for (count, bytes, strings, discount) in [
        (usize::MAX, usize::MAX, 0, 0),
        (1, size_of::<crate::ast::Expr>(), 1, 0),
        (0, 0, 1, 0),
        (1, size_of::<crate::ast::Expr>(), 0, usize::MAX),
    ] {
        let mut raw = empty();
        raw.exact_expressions = count;
        raw.total = bytes;
        raw.string_bytes = strings;
        raw.exact_fixed_discount = discount;
        let (result, failed, used, first) =
            with_limit_usage_refusal(step(), || account(&Scratch::new(usize::MAX), &mut raw));
        assert!(result.is_none() && !failed && first.is_none());
        assert_eq!(used, step());
        assert_eq!(raw.exact_fixed_discount, discount);
    }
    assert!(account(&Scratch::new(step() - 1), &mut empty()).is_none());
    assert!(account(&Scratch::new(step()), &mut empty()).is_some());
}

const OWNED: &str = r#"
@id("choose") fn choose(left:own Bytes,right:own Bytes,gate:bool)->Bytes {
    if gate {left}else{right}
}
@id("propagate") fn propagate(value:own Result<Bytes,i64>)->Result<Bytes,i64> {
    let payload=value?;
    Result<Bytes,i64>::Ok {value:payload}
}
"#;

#[test]
fn entry_headers_full_retained_dense_owned_and_conditional_through_drop() {
    let _statements = super::super::statement_headers::tests::previous();
    let mut dense = (0..64)
        .map(|i| format!("let saved{i} = {i}; "))
        .collect::<String>();
    dense.push('0');
    for (declarations, body, imported) in [
        ("", "0", false),
        ("", dense.as_str(), false),
        (OWNED, "0", false),
        (OWNED, "remote(7)", true),
    ] {
        let import = if imported {
            r#"use function @id("p.id") from provider as remote;"#
        } else {
            ""
        };
        let text = format!(
            r#"module entries; {import}
{declarations}
@id("entries.main") fn main()->i64 {{ {body} }}
"#
        );
        let mut modules = vec![crate::parse(&text, "entries.spx").unwrap()];
        if imported {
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
        let width = dependency_identity_max(p, &index, &modules).unwrap();
        let owned = synthetic_program(p, &index, &modules).unwrap();
        let reference = hir::resolve(&owned).unwrap();
        hir::validate(&reference).unwrap();
        if !declarations.is_empty() {
            let choose = reference
                .functions
                .iter()
                .find(|f| f.id.as_str() == "choose")
                .unwrap();
            assert_eq!(choose.cleanup.entry_state.live_owned_parameters.len(), 2);
            assert_eq!(
                choose.cleanup_plan.entry_state.live_owned_parameters.len(),
                2
            );
            let f = reference
                .functions
                .iter()
                .find(|f| f.id.as_str() == "propagate")
                .unwrap();
            let inventory = &f.cleanup.entry_state.conditional_owned_parameters;
            let plan = &f.cleanup_plan.entry_state.conditional_owned_parameters;
            assert_eq!((inventory.len(), plan.len()), (1, 1));
            assert_eq!((inventory[0].cases.len(), plan[0].cases.len()), (2, 2));
            for (i, leaves) in [1, 0].into_iter().enumerate() {
                let a = &inventory[0].cases[i];
                let b = &plan[0].cases[i];
                assert_eq!(a.case, b.case);
                assert_eq!(a.live_flags.len(), leaves);
                assert_eq!(b.live_places.len(), leaves);
            }
        }
        let mut count = 0;
        for root in p.functions.iter().flat_map(super::super::roots) {
            assert!(super::super::walk(root, &mut |_| {
                count += 1;
                true
            }));
        }
        for imports in [false, true] {
            let mut raw = StructuralCost::raw_ast(true).with_inline_values(true);
            ast_program_cost(p, &mut raw, imports).unwrap();
            assert_eq!(raw.exact_expressions, count);
        }
        let run = |prior: bool, limit| {
            let _guard = prior.then(previous);
            with_limit_usage_refusal(limit, || {
                measure(|| {
                    match selected_estimates(p, &index, &modules, Some(width), 6, true, None) {
                        Ok((full, kept)) => Some([full, kept]),
                        Err(errors) => {
                            assert_eq!(errors[0].code, "SPX-G171");
                            assert!(!reserve_active_required(0));
                            None
                        }
                    }
                })
            })
        };
        let _ = run(true, usize::MAX);
        let ((old, old_heap), refused, before, first) = run(true, usize::MAX);
        assert!(!refused && first.is_none());
        let ((new, heap), refused, paid, first) = run(false, usize::MAX);
        assert!(!refused && first.is_none());
        assert_eq!(paid, before + 2 * step());
        assert_eq!(heap, old_heap);
        assert!(!heap.invalid && heap.live == 0 && heap.allocated == heap.freed);
        let saving = count * headers();
        let new = new.unwrap();
        for (old, new) in old.unwrap().into_iter().zip(&new) {
            assert_eq!(old.retained_hir, new.retained_hir + saving);
            assert_eq!(old.raw_clone_and_hir, new.raw_clone_and_hir + saving);
            assert_eq!(
                old.retained_clone_and_hir,
                new.retained_clone_and_hir + saving
            );
            assert_eq!(old.synthetic_ast, new.synthetic_ast);
            assert_eq!(old.transient_import_clone, new.transient_import_clone);
            assert_eq!(old.runtime, new.runtime);
            assert_eq!(old.retained_scratch, new.retained_scratch);
            eprintln!("OPT3398 imported={imported} expressions={count} saving={saving} pair_payment={before}->{paid} before={} after={} heap={heap:?}", old.retained_hir, new.retained_hir);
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
                assert!(
                    !metrics.invalid && metrics.live == 0 && metrics.allocated == metrics.freed
                );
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
        assert!(!construction.invalid && construction.live == 0);
        assert_eq!(construction.allocated, construction.freed);
        assert!(live <= new[0].retained_hir);
        if !imported {
            assert!(live <= new[1].retained_hir);
        }
        eprintln!("OPT3398 live={live} through_drop={construction:?}");
    }
}
