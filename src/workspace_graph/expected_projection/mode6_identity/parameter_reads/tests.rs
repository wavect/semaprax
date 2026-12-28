use super::super::super::{
    ast_program_cost, borrowed_leaf, dependency_identity_max,
    shared_local_callees::modular_pair::selected_estimates, StructuralCost,
};
use super::super::with_roots;
use super::previous;
use crate::ast::{ExprKind, Program};
use crate::bounded_output::{reserve_active_required, set_active_floor, with_limit_usage_refusal};
use crate::hir;
use crate::test_allocation_observer::{current_metrics, measure};
use crate::workspace_graph::{index_authored, synthetic_program};
use std::mem::size_of;

fn digest(text: &str) -> String {
    use sha2::{Digest, Sha256};
    format!(
        "{:x}",
        crate::digest_hex::LowerHex(Sha256::digest(text.as_bytes()))
    )
}

pub(in crate::workspace_graph::expected_projection::mode6_identity) fn prior_header() -> String {
    let header = super::super::entry_headers::tests::prior_header();
    let source = header.replace(
        "    let _storage = super::parameter_reads::previous();\n",
        "",
    );
    assert_eq!(
        digest(&source),
        "2b6726b81fa897133eda86387697dbe42a7eb61552919776c31aab7fe65806cb"
    );
    source
}

pub(in crate::workspace_graph::expected_projection::mode6_identity) fn prior_source() -> String {
    let bridge = include_str!("../byte_reads/tests.rs")
        .replace("    let _storage = super::super::parameter_reads::previous();\n", "")
        .replace(
            "    let original_module = super::super::parameter_reads::tests::prior_source();\n    let (a, change) = original_module\n",
            "    let (a, change) = include_str!(\"../mod.rs\")\n",
        )
        .replace("super::super::parameter_reads::tests::prior_header()", "include_str!(\"../header_tests.rs\")");
    assert_eq!(
        digest(&bridge),
        "cb372aceba4d5aa5b07b3cb2c8af792d268d910b125240cdb3264006a6bf9d29"
    );
    let original_module = super::super::entry_headers::tests::prior_source();
    let (prefix, changed) = original_module
        .strip_suffix("mod parameter_reads;\n")
        .unwrap()
        .split_once("                        // BEGIN parameter storage\n")
        .unwrap();
    let suffix = changed
        .split_once("                        // END parameter storage\n")
        .unwrap()
        .1;
    let original = r#"                        if view == Some(name.as_str()) || scalar_parameters.contains(name.as_str())
                        {
                            let Some(next) = count.checked_add(1) else {
                                refused = true;
                                return false;
                            };
                            count = next;
                        }
"#;
    let source = format!("{prefix}{original}{suffix}");
    assert_eq!(
        digest(&source),
        "2c6a309f57b3e547f385099eba737ed5510b392b245e9d943b55eff8a9b0a3c7"
    );
    source
}

#[test]
fn parameter_storage_reconstructs_each_complete_predecessor() {
    assert!(!super::super::byte_reads::tests::prior_source().is_empty());
}

// Reconstruct the four footprints from the actual inventory and plan types.
fn storage() -> usize {
    size_of::<crate::cleanup::CleanupStorageSlot>()
        + size_of::<crate::cleanup::CleanupFlag>()
        + size_of::<crate::cleanup::CleanupPlace>()
        + size_of::<crate::cleanup_plan::CleanupSlot>()
}

fn sample(body: &str) -> Program {
    let text = format!(
        "module param; @id(\"param.read\") fn read(x:i64)->i64 {body}\n@id(\"param.main\") fn main()->i64 {{read(7)}}"
    );
    crate::parse(&text, "param.spx").unwrap()
}

#[test]
fn parameter_storage_cold_mixed_and_dense_prices_through_drop() {
    let _entries = super::super::entry_headers::previous();
    let dense = format!(
        "{{ {} x }}",
        (0..64)
            .map(|i| format!("let saved{i} = x; "))
            .collect::<String>()
    );
    for (body, expected) in [
        ("{ 0 }", 0usize),
        (
            "requires x >= 0 ensures result == x { let saved = x; saved }",
            3,
        ),
        (dense.as_str(), 65),
    ] {
        let modules = [sample(body)];
        let p = &modules[0];
        let index = index_authored(&modules).unwrap();
        let width = dependency_identity_max(p, &index, &modules).unwrap();
        let owned = synthetic_program(p, &index, &modules).unwrap();
        let view = borrowed_leaf::construct(p).unwrap();
        let hir = hir::resolve(&owned).unwrap();
        hir::validate(&hir).unwrap();
        assert_eq!(hir, hir::resolve_source(&view, None).unwrap().0);
        let mut places = 0;
        for f in &hir.functions {
            assert!(f.cleanup.slots.is_empty() && f.cleanup.flags.is_empty());
            assert!(f.cleanup_plan.slots.is_empty());
            hir::function_value::walk(f, |expr| {
                if let hir::ResolvedExprKind::Place(place) = &expr.kind {
                    if f.params.iter().any(|p| p.id == place.root) {
                        assert!(place.projections.is_empty());
                        assert_eq!(expr.ownership, hir::OwnershipMode::Value);
                        assert_eq!(expr.ty, hir::ResolvedType::I64);
                        places += 1;
                    }
                }
            });
        }
        assert_eq!(places, expected);
        drop(hir);
        let (live, construction) = measure(|| {
            let hir = hir::resolve(&owned).unwrap();
            let live = current_metrics().live;
            hir::validate(&hir).unwrap();
            drop(hir);
            live
        });
        assert!(!construction.invalid && construction.live == 0);
        assert_eq!(construction.allocated, construction.freed);
        let run = |prior: bool| {
            let _guard = prior.then(previous);
            with_limit_usage_refusal(usize::MAX, || {
                measure(|| {
                    let (full, kept) =
                        selected_estimates(p, &index, &modules, Some(width), 6, true, None)
                            .unwrap();
                    [full, kept]
                })
            })
        };
        let _ = run(true);
        let ((before, old_heap), failed, old_paid, first) = run(true);
        assert!(!failed && first.is_none());
        let ((after, heap), failed, paid, first) = run(false);
        assert!(!failed && first.is_none());
        assert_eq!(heap, old_heap);
        assert!(!heap.invalid && heap.live == 0 && heap.allocated == heap.freed);
        assert!(construction.highwater <= after[0].retained_hir);
        assert!(live <= after[1].retained_hir);
        let step = 14 * size_of::<usize>() + 2 * size_of::<Option<usize>>() + 16;
        assert_eq!(paid, old_paid + 2 * expected * step);
        for (old, new) in before.into_iter().zip(after) {
            let saving = expected * storage();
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
            eprintln!("OPT3386 reads={places} fixed_saving={saving} pair_payment={old_paid}->{paid} before={} after={} heap={heap:?} hir_live={live} through_drop={construction:?}",old.retained_hir,new.retained_hir);
        }
    }
}

fn compare(p: &Program, owners: &[Program], eligible: usize, attempts: usize) {
    let index = index_authored(owners).unwrap();
    for imports in [false, true] {
        let run = |prior: bool, limit, floor| {
            let _guard = prior.then(previous);
            let mut raw = StructuralCost::raw_ast(true).with_inline_values(true);
            ast_program_cost(p, &mut raw, imports).unwrap();
            with_limit_usage_refusal(limit, || {
                assert!(set_active_floor(floor));
                let result =
                    with_roots(p, &index, std::slice::from_ref(p), imports, Some(&mut raw))
                        .map(|terms| (terms, raw.total, raw.string_bytes, raw.exact_fixed_discount))
                        .map_err(|e| e[0].code);
                if result.is_err() {
                    assert!(!reserve_active_required(0));
                }
                result
            })
        };
        let (old, failed, before, _) = run(true, usize::MAX, 0);
        assert!(!failed);
        let (terms, total, bytes, prior) = old.unwrap();
        let step = 14 * size_of::<usize>() + 2 * size_of::<Option<usize>>() + 16;
        for previous in [true, false] {
            let paid = if previous {
                before
            } else {
                before + attempts * step
            };
            let discount = if previous {
                prior
            } else {
                prior + eligible * storage()
            };
            for (limit, floor) in [(0, 0), (paid - 1, 0), (paid, 1), (paid, 0), (paid + 1, 1)] {
                let (actual, failed, used, first) = run(previous, limit, floor);
                if limit - floor >= paid {
                    assert_eq!(actual, Ok((terms, total, bytes, discount)));
                    assert_eq!(used, paid);
                    assert!(!failed && first.is_none());
                } else {
                    assert!(failed);
                    assert_eq!(actual, Err("SPX-G171"));
                    assert_eq!(first.unwrap().floor, floor);
                }
            }
        }
    }
}

#[test]
fn parameter_storage_authenticates_reads_and_preserves_refusal_frontiers() {
    let _entries = super::super::entry_headers::previous();
    let check = |p: &Program, hits, attempts| compare(p, std::slice::from_ref(p), hits, attempts);
    let mut p = sample("{ x }");
    check(&p, 1, 1);
    compare(&p, &[p.clone()], 0, 0);
    let ExprKind::Block { tail, .. } = &mut p.functions[0].body.kind else {
        panic!()
    };
    tail.span.end = tail.span.start;
    check(&p, 0, 1);
    let mut duplicate = sample("{ x }");
    let params = &mut duplicate.functions[0].params;
    params.push(params[0].clone());
    check(&duplicate, 0, 0);
    for body in [
        "{ let x = 0; x }",
        "{ match true {x=>x,} }",
        "{ for x in items {0} x }",
        "{ x.method() }",
        "{ let f=fn()->i64{x}; f() }",
        "{ missing }",
    ] {
        check(&sample(body), 0, 0);
    }
    for signature in [
        "read<T>(x:T)->T",
        "read(x:own Bytes)->Bytes",
        "read(x:borrow str)->i64",
    ] {
        let text = format!("module param; @id(\"param.read\") fn {signature} {{ x }}");
        check(&crate::parse(&text, "param.spx").unwrap(), 0, 0);
    }
    let modules = [sample("{ missing }")];
    let index = index_authored(&modules).unwrap();
    let owned = synthetic_program(&modules[0], &index, &modules).unwrap();
    let leaf = borrowed_leaf::construct(&modules[0]).unwrap();
    let errors = hir::resolve(&owned).unwrap_err();
    assert!(!errors.is_empty());
    assert_eq!(hir::resolve_source(&leaf, None).err().unwrap(), errors);
}

#[test]
fn parameter_storage_and_byte_get_reconcile_paired_and_imported_prices() {
    let _entries = super::super::entry_headers::previous();
    use super::super::byte_reads;
    use crate::cleanup::CleanupStorageOrigin;
    use crate::cleanup_plan::StorageId;
    use crate::workspace_graph::HIR_IDENTITY_COPY_FACTOR;

    for imported in [false, true] {
        let (dependency, body) = if imported {
            (
                r#"use function @id("provider.inc") from provider as inc;"#,
                "inc(3)",
            )
        } else {
            ("", "3")
        };
        let source = format!(
            r#"module reads;
{dependency}
@id("reads.zero") fn zero(input:borrow Slice<u8>, index:usize)->bool {{
    match byte_get(input, index) {{
        Option::Some {{ value: byte }} => byte == 0u8,
        Option::None {{}} => false,
    }}
}}
@id("reads.main") fn main()->i64 {{ {body} }}"#
        );
        let mut programs = vec![crate::parse(&source, "reads.spx").unwrap()];
        if imported {
            programs.push(
                crate::parse(
                    r#"module provider; @id("provider.inc") fn inc(x:i64)->i64 {x+1}"#,
                    "provider.spx",
                )
                .unwrap(),
            );
        }
        let p = &programs[0];
        assert_eq!(p.module_uses.len(), usize::from(imported));
        let index = index_authored(&programs).unwrap();
        let width = dependency_identity_max(p, &index, &programs).unwrap();
        let owned = synthetic_program(p, &index, &programs).unwrap();
        let resolved = hir::resolve(&owned).unwrap();
        hir::validate(&resolved).unwrap();
        let mut sites = 0;
        for f in &resolved.functions {
            hir::function_value::walk(f, |expr| {
                let hir::ResolvedExprKind::Call { callee, args, .. } = &expr.kind else {
                    return;
                };
                if callee.as_str() != crate::byte_ops::GET_ID {
                    return;
                }
                sites += 1;
                assert!(callee.is_compiler_static());
                assert_eq!(callee.owned_allocation_bytes(), 0);
                let read = &args[1];
                let hir::ResolvedExprKind::Place(place) = &read.kind else {
                    panic!("expected a direct index read")
                };
                assert_eq!(place.root, f.params[1].id);
                assert!(place.projections.is_empty());
                assert_eq!(read.ty, hir::ResolvedType::Usize);
                assert_eq!(read.ownership, hir::OwnershipMode::Value);
                assert!(f.cleanup.slots.iter().all(|slot| !matches!(
                    &slot.origin, CleanupStorageOrigin::Temporary { expression } if expression == &read.id
                )));
                assert!(f.cleanup_plan.slots.iter().all(|slot| !matches!(
                    &slot.storage, StorageId::Temporary(id) if id == &read.id
                )));
            });
        }
        assert_eq!(sites, 1);

        // Three consecutive producers. The import closes the static callee
        // witness in both arms, but its attempted proof remains payable.
        let run = || {
            let (pair, failed, paid, first) = with_limit_usage_refusal(usize::MAX, || {
                let (full, kept) =
                    selected_estimates(p, &index, &programs, Some(width), 6, true, None).unwrap();
                [full, kept]
            });
            assert!(!failed && first.is_none());
            (pair, paid)
        };
        let (original, initial) = {
            let _guard = byte_reads::previous();
            run()
        };
        let (byte_only, prior) = {
            let _guard = previous();
            run()
        };
        let (both, current) = run();
        let byte_step = 18 * size_of::<usize>() + 16 + 3 * size_of::<Option<usize>>();
        let read_step = 14 * size_of::<usize>() + 16 + 2 * size_of::<Option<usize>>();
        assert_eq!(prior, initial + 2 * byte_step);
        assert_eq!(current, prior + 2 * read_step);
        let callee = usize::from(!imported) * width * HIR_IDENTITY_COPY_FACTOR;
        for (old, new, delta) in [
            (&original, &byte_only, callee),
            (&byte_only, &both, storage()),
        ] {
            for (a, b) in old.iter().zip(new) {
                assert_eq!(a.retained_hir, b.retained_hir + delta);
                assert_eq!(a.raw_clone_and_hir, b.raw_clone_and_hir + delta);
                assert_eq!(a.retained_clone_and_hir, b.retained_clone_and_hir + delta);
                assert_eq!(a.synthetic_ast, b.synthetic_ast);
                assert_eq!(a.transient_import_clone, b.transient_import_clone);
                assert_eq!(a.runtime, b.runtime);
                assert_eq!(a.retained_scratch, b.retained_scratch);
            }
        }
    }
}
