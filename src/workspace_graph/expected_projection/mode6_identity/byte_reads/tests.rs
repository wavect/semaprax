use super::super::super::{
    ast_program_cost, dependency_identity_max,
    shared_local_callees::modular_pair::selected_estimates, StructuralCost,
};
use super::super::with_roots;
use super::{previous, STEP};
use crate::ast::{ExprKind, Program};
use crate::bounded_output::{reserve_active_required, set_active_floor, with_limit_usage_refusal};
use crate::hir;
use crate::test_allocation_observer::measure;
use crate::workspace_graph::{index_authored, synthetic_program, HIR_IDENTITY_COPY_FACTOR};

pub(in crate::workspace_graph::expected_projection::mode6_identity) fn prior_source() -> String {
    use sha2::{Digest, Sha256};
    let hash = |text: &str| {
        format!(
            "{:x}",
            crate::digest_hex::LowerHex(Sha256::digest(text.as_bytes()))
        )
    };
    let original_module = super::super::parameter_reads::tests::prior_source();
    let (a, change) = original_module
        .split_once("                            // BEGIN static byte callee\n")
        .unwrap();
    let b = change
        .split_once("                            // END static byte callee\n")
        .unwrap()
        .1;
    let body = b.strip_suffix("#[cfg(test)]\nmod byte_callee_tests;\nmod byte_reads;\n#[cfg(test)]\nmod header_tests;\n").unwrap();
    let prior =
        format!("{a}{body}#[cfg(test)]\nmod header_tests;\n#[cfg(test)]\nmod byte_callee_tests;\n");
    assert_eq!(
        hash(&prior),
        "2e672ce73d8ba05ab11d5070561b863ff76d9df82156b574bf69e5a4acf66d02"
    );
    let original = include_str!("../byte_callee_tests.rs")
        .replace("    let _before = super::byte_reads::previous();\n", "");
    assert_eq!(
        hash(&original),
        "6422a92e3d27998a8b5403bc01e97a224d26c13a49f7919148d3b40a914c1af6"
    );
    let header = super::super::parameter_reads::tests::prior_header().replace(
        "    let prior = super::byte_reads::tests::prior_source();\n    let current = prior\n",
        "    let current = include_str!(\"mod.rs\")\n",
    );
    assert_eq!(
        hash(&header),
        "63b2e0b3870a19eb4f702266b604e3e5f8e87360ef77e8a40d8d2fa632717a2b"
    );
    prior
}

const DOC: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/std/data-json-doc/src/doc.spx"
));

#[test]
fn byte_callees_reconcile_document_slots_scratch_and_real_hir() {
    let _storage = super::super::parameter_reads::previous();
    let programs = [crate::parse(DOC, "doc.spx").unwrap()];
    let p = &programs[0];
    let index = index_authored(&programs).unwrap();
    let width = dependency_identity_max(p, &index, &programs).unwrap();
    let source = synthetic_program(p, &index, &programs).unwrap();
    let resolved = hir::resolve(&source).unwrap();
    hir::validate(&resolved).unwrap();
    let mut counts = [0usize; 2];
    for f in &resolved.functions {
        hir::function_value::walk(f, |expr| {
            if let hir::ResolvedExprKind::Call { callee, .. } = &expr.kind {
                match callee.as_str() {
                    crate::byte_ops::LEN_ID => counts[0] += 1,
                    crate::byte_ops::GET_ID => counts[1] += 1,
                    _ => return,
                }
                assert!(callee.is_compiler_static());
                assert_eq!(callee.owned_allocation_bytes(), 0);
            }
        });
    }
    assert_eq!(counts, [23, 5]);
    // skip_space and string_end use local indices, not parameters.
    let attempts: usize = counts.iter().sum();
    let slots = attempts - 2;
    let estimate = |old: bool| {
        let _guard = old.then(previous);
        let ((pair, heap), refused, paid, first) = with_limit_usage_refusal(usize::MAX, || {
            measure(|| {
                let (full, retained) =
                    selected_estimates(p, &index, &programs, Some(width), 6, true, None).unwrap();
                [full, retained]
            })
        });
        assert!(
            !refused
                && first.is_none()
                && !heap.invalid
                && heap.live == 0
                && heap.allocated == heap.freed
        );
        (pair, paid, heap)
    };
    let _ = estimate(true);
    let (before, old_paid, old_heap) = estimate(true);
    let (after, paid, heap) = estimate(false);
    assert_eq!(heap, old_heap);
    let gross = slots * width * HIR_IDENTITY_COPY_FACTOR;
    let packet = 18 * std::mem::size_of::<usize>() + 16 + 3 * std::mem::size_of::<Option<usize>>();
    assert_eq!(STEP, packet);
    let both = 2 * attempts * packet;
    assert_eq!(paid, old_paid + both);
    assert!(gross > both);
    for (prior, exact) in [(true, old_paid), (false, paid)] {
        let _guard = prior.then(previous);
        for limit in [exact, exact - 1] {
            let ((ok, metrics), failed, used, first) = with_limit_usage_refusal(limit, || {
                measure(|| {
                    match selected_estimates(p, &index, &programs, Some(width), 6, true, None) {
                        Ok((full, retained)) => {
                            let pair = if prior { &before } else { &after };
                            assert_eq!(full.raw_clone_and_hir, pair[0].raw_clone_and_hir);
                            assert_eq!(retained.raw_clone_and_hir, pair[1].raw_clone_and_hir);
                            true
                        }
                        Err(errors) => {
                            assert_eq!(errors[0].code, "SPX-G171");
                            assert!(!reserve_active_required(0));
                            false
                        }
                    }
                })
            });
            assert_eq!(ok, limit == exact);
            assert_eq!(failed, !ok);
            assert_eq!(first.is_some(), !ok);
            assert!(!metrics.invalid && metrics.live == 0 && metrics.allocated == metrics.freed);
            if ok {
                assert_eq!(used, exact);
            }
        }
    }
    for (old, new) in before.into_iter().zip(after) {
        assert_eq!(old.retained_hir, new.retained_hir + gross);
        assert_eq!(old.raw_clone_and_hir, new.raw_clone_and_hir + gross);
        assert_eq!(
            old.retained_clone_and_hir,
            new.retained_clone_and_hir + gross
        );
        assert_eq!(old.runtime, new.runtime);
        assert_eq!(old.synthetic_ast, new.synthetic_ast);
        assert_eq!(old.transient_import_clone, new.transient_import_clone);
        assert_eq!(old.retained_scratch, new.retained_scratch);
    }
    eprintln!("OPT3353 doc slots={slots} width={width} removed_per_arm={gross} pair_scratch={both} heap={heap:?}");
}

const READ: &str = r#"@id("one") fn one(input:borrow Slice<u8>)->usize {byte_len(input)}"#;
fn parse(text: &str) -> Program {
    crate::parse(&format!("module reads; {text}"), "reads.spx").unwrap()
}

fn compare(p: &Program, owners: &[Program], slots: usize, attempts: usize) {
    let index = index_authored(owners).unwrap();
    for imports in [false, true] {
        let run = |old: bool, limit, floor| {
            let _guard = old.then(previous);
            let mut raw = StructuralCost::raw_ast(true).with_inline_values(true);
            ast_program_cost(p, &mut raw, imports).unwrap();
            with_limit_usage_refusal(limit, || {
                assert!(set_active_floor(floor));
                let result =
                    with_roots(p, &index, std::slice::from_ref(p), imports, Some(&mut raw))
                        .map_err(|e| e[0].code);
                if result.is_err() {
                    assert!(!reserve_active_required(0));
                }
                result
            })
        };
        let (old, failed, before, _) = run(true, usize::MAX, 0);
        assert!(!failed);
        let (previous_count, text) = old.unwrap();
        let expected = Ok((previous_count + slots, text));
        let paid = before + attempts * STEP;
        assert!(paid > 0);
        for (limit, floor) in [(0, 0), (paid - 1, 0), (paid, 1), (paid, 0), (paid + 1, 1)] {
            let (actual, failed, used, first) = run(false, limit, floor);
            if limit - floor >= paid {
                assert_eq!(actual, expected);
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

#[test]
fn byte_callees_authenticate_binding_owner_shape_and_refusal_frontier() {
    let _storage = super::super::parameter_reads::previous();
    let probe = |p: &Program, slots, attempts| compare(p, std::slice::from_ref(p), slots, attempts);
    let p = parse(READ);
    probe(&p, 1, 1);
    compare(&p, std::slice::from_ref(&p), 0, 0);
    for (body, attempts) in [
        ("let byte_len=1; byte_len(input)", 0),
        ("let input=0; byte_len(input)", 1),
        ("let x=other.method(); byte_len(input)", 0),
        ("let f=fn()->usize{byte_len(input)}; f()", 0),
        ("byte_len(input,0usize)", 1),
        ("byte_get(input)", 1),
        ("byte_get(input,true)", 1),
        ("byte_len(other)", 1),
    ] {
        probe(&parse(&READ.replace("byte_len(input)", body)), 0, attempts);
    }
    probe(&parse(&READ.replace("one(", "one<T>(")), 0, 0);
    probe(
        &parse(&READ.replace("one(input", "one(byte_len:i64,input")),
        0,
        0,
    );
    let mut hidden = parse(READ);
    hidden.functions[0].name = "byte_len".into();
    probe(&hidden, 0, 1);
    let alias = parse(&format!(
        r#"use function @id("p") from provider as byte_len; {READ}"#
    ));
    probe(&alias, 0, 1);
    let mut synthetic = parse(READ);
    synthetic.functions[0].name_span = synthetic.functions[0].span;
    probe(&synthetic, 0, 0);
    let mut rewritten = parse(READ);
    let ExprKind::Block { tail, .. } = &mut rewritten.functions[0].body.kind else {
        panic!("body")
    };
    let ExprKind::Call { args, .. } = &mut tail.kind else {
        panic!("call")
    };
    tail.span.start = args[0].span.start;
    probe(&rewritten, 0, 1);
    let mut typed = parse(READ);
    let ExprKind::Block { tail, .. } = &mut typed.functions[0].body.kind else {
        panic!("body")
    };
    let ExprKind::Call { type_arguments, .. } = &mut tail.kind else {
        panic!("call")
    };
    type_arguments.push(crate::ast::Type::I64);
    probe(&typed, 0, 0);
}
