//! Exercise the selected full and retained estimators, including type imports.
use crate::ast::Program;
use crate::bounded_output::{reserve_active_required, with_limit_usage_refusal};
use crate::test_allocation_observer::measure;
use crate::workspace_graph::expected_projection::{
    dependency_identity_max, field_unique, mode6_identity,
    shared_local_callees::modular_pair::selected_estimates, sort_keys, SyntheticBuilderCosts,
};
use crate::workspace_graph::{index_authored, synthetic_program};

const RECORD: &str = r#"@id("rows.r") record R {
    @id("rows.key") key: i64,
    @id("rows.text") text: string,
}"#;
const CALLS: &str = r#"@id("app.main") fn main() -> i64 {
    let v = vec_with_capacity<R>(1usize);
    let ok = vec_unique_by<R>(v, "key");
    let w = vec_sort_by<R>(v, "key:desc");
    let x = vec_update_field<R>(w, 0usize, 1, "key");
    if ok { 1 } else { 0 }
}"#;

fn sources(imported: bool, calls: &str) -> Vec<Program> {
    let mut programs = Vec::new();
    let declaration = if imported {
        let provider = format!(
            r#"module rows; {RECORD}
@id("rows.anchor") fn anchor() -> i64 {{ 0 }}"#
        );
        programs.push(crate::parse(&provider, "rows.spx").unwrap());
        r#"use type @id("rows.r") from rows as R;"#
    } else {
        RECORD
    };
    programs.push(crate::parse(&format!("module app; {declaration} {calls}"), "app.spx").unwrap());
    programs
}

fn estimate(programs: &[Program]) -> [SyntheticBuilderCosts; 2] {
    let p = programs.last().unwrap();
    let index = index_authored(programs).unwrap();
    let maximum = dependency_identity_max(p, &index, programs).unwrap();
    let (a, b) = selected_estimates(p, &index, programs, Some(maximum), 6, true, None).unwrap();
    [a, b]
}

#[test]
fn three_descriptors_reduce_only_hir_strings_for_local_and_imported_rows() {
    let _prior = previous();
    // All lengths, expressions, operands and call identities in the raw
    // invoice match. The malformed policy on each site requires full backing.
    let malformed = CALLS.replace("key", "bad");
    for imported in [false, true] {
        let programs = sources(imported, CALLS);
        let invalid = sources(imported, &malformed);
        let program = programs.last().unwrap();
        let authored = index_authored(&programs).unwrap();
        let original = synthetic_program(program, &authored, &programs).unwrap();
        let resolve = || {
            crate::vec_ops::with_authenticated_linked_source(|| crate::hir::resolve(&original))
                .unwrap()
        };
        let before = resolve();
        sort_keys::verify(program, &before, &authored).unwrap();
        field_unique::verify(program, &before, &authored).unwrap();
        let rejected = invalid.last().unwrap();
        let invalid_index = index_authored(&invalid).unwrap();
        for errors in [
            sort_keys::verify(rejected, &before, &invalid_index).unwrap_err(),
            field_unique::verify(rejected, &before, &invalid_index).unwrap_err(),
        ] {
            assert_eq!(errors[0].code, "SPX-G173");
        }
        let bytes = 3 * 8 * (16_384 - 4_096);
        for imports in [true, false] {
            let slots = mode6_identity::discount(program, &authored, imports).unwrap();
            assert_eq!(
                mode6_identity::discounts(program, &authored, &programs, imports).unwrap(),
                (slots, bytes)
            );
            assert_eq!(
                mode6_identity::discounts(rejected, &invalid_index, &invalid, imports).unwrap(),
                (slots, 0)
            );
        }
        let tight = estimate(&programs);
        let fallback = estimate(&invalid);
        for (old, new) in fallback.into_iter().zip(tight) {
            assert_eq!(old.synthetic_ast, new.synthetic_ast);
            assert_eq!(old.runtime, new.runtime);
            assert_eq!(old.transient_import_clone, new.transient_import_clone);
            assert_eq!(old.retained_hir - new.retained_hir, 64 * bytes);
            assert_eq!(
                old.retained_clone_and_hir - new.retained_clone_and_hir,
                64 * bytes
            );
            assert_eq!(old.raw_clone_and_hir - new.raw_clone_and_hir, 64 * bytes);
            eprintln!(
                "descriptor imported={imported} fallback={} covered={}",
                old.retained_hir, new.retained_hir
            );
        }
        let after = resolve();
        assert_eq!(before, after);
    }
}

#[test]
fn descriptor_attempts_keep_active_short_refusals_sticky_and_release_scratch() {
    let _prior = previous();
    for calls in [CALLS.to_owned(), CALLS.replace("key", "bad")] {
        let programs = sources(true, &calls);
        let program = programs.last().unwrap();
        let index = index_authored(&programs).unwrap();
        let (_, overflow, old, _) = with_limit_usage_refusal(usize::MAX, || {
            mode6_identity::discount(program, &index, true).unwrap()
        });
        assert!(!overflow);
        let exact = old + 3 * 8192;
        for limit in [exact, exact - 1, 0] {
            let ((ok, heap), refused, used, first) = with_limit_usage_refusal(limit, || {
                measure(|| {
                    let result = mode6_identity::discounts(program, &index, &programs, true);
                    if let Err(errors) = &result {
                        assert_eq!(errors[0].code, "SPX-G171");
                        assert!(!reserve_active_required(0));
                    }
                    result.is_ok()
                })
            });
            assert!(!heap.invalid && heap.live == 0);
            assert_eq!(heap.allocated, heap.freed);
            assert_eq!(ok, limit == exact);
            assert_eq!(refused, !ok);
            assert_eq!(first.is_some(), !ok);
            if ok {
                assert_eq!(used, exact);
            }
        }
    }
}

#[test]
fn ambiguous_alias_foreign_index_and_ninth_site_keep_maximum_backing() {
    {
        let _prior = previous();
        ambiguity_and_site_limit(4096);
    }
    ambiguity_and_site_limit(1024);
}

fn ambiguity_and_site_limit(width: usize) {
    let foreign = sources(true, CALLS);
    let mut programs = sources(true, CALLS);
    let index = index_authored(&foreign).unwrap();
    let discount = |programs: &[Program]| {
        let local = index_authored(programs).unwrap();
        mode6_identity::discounts(programs.last().unwrap(), &local, programs, true)
            .unwrap()
            .1
    };
    assert_eq!(
        mode6_identity::discounts(&programs[1], &index, &programs, true)
            .unwrap()
            .1,
        0
    );
    let duplicate = programs[1].module_uses[0].clone();
    programs[1].module_uses.push(duplicate);
    assert_eq!(discount(&programs), 0);

    for n in [8, 9] {
        let statements: String = (0..n)
            .map(|i| format!("let u{i} = vec_unique_by<R>(v, \"key\"); "))
            .collect();
        let calls = format!(
            r#"@id("app.main") fn main() -> i64 {{
            let v = vec_with_capacity<R>(1usize); {statements} 0
        }}"#
        );
        let batch = sources(false, &calls);
        assert_eq!(
            discount(&batch),
            if n == 8 { 8 * 8 * (16_384 - width) } else { 0 }
        );
    }
}

thread_local! {
    static PRIOR: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub(super) fn previous_selected() -> bool {
    PRIOR.get()
}

struct Restore(bool);
impl Drop for Restore {
    fn drop(&mut self) {
        PRIOR.set(self.0);
    }
}
fn previous() -> Restore {
    Restore(PRIOR.replace(true))
}

#[test]
fn compact_descriptor_recovers_both_original_sources() {
    use sha2::{Digest, Sha256};
    let recover = |text: &str| {
        let (start, rest) = text
            .split_once("// Compact descriptor tier (#3357)")
            .unwrap();
        let (_, end) = rest
            .split_once("// End compact descriptor tier.\n\n")
            .unwrap();
        let before = format!("{start}{end}")
            .replace("descriptor_bound::selected_buffer(", "descriptor_bound::buffer(")
            .replace("        if compact_enabled() {\n            declared.scratch.reserve(COMPACT_SCRATCH)?;\n        }\n", "");
        format!(
            "{:x}",
            crate::digest_hex::LowerHex(Sha256::digest(before.as_bytes()))
        )
    };
    // Undo only the explicit test imports before replaying the compact tier.
    let bound = include_str!("../descriptor_bound.rs");
    let imports = r#"    use super::{
        buffer, field_unique, field_update, sort_keys, FieldDeclaration, Type, TypeDeclaration,
        TypeDeclarationKind, BUFFER, ELEMENT, FIELDS, FIELD_TAIL, LAYOUT, SORT,
    };
"#;
    assert_eq!(bound.matches(imports).count(), 1);
    assert_eq!(
        recover(&bound.replacen(imports, "    use super::*;\n", 1)),
        "d58e9112fb7d169b660727e5c90381c523cbe345428cfbc63ed2c4ef3472180f"
    );
    assert_eq!(
        recover(include_str!("../descriptor_discount.rs")),
        "67f269dc970f8079f9d2a242f530494943a5ef317aff43d24e14a43e91855f94"
    );
}

#[test]
fn compact_descriptor_pair_preserves_all_other_terms_and_pays_each_attempt() {
    for imported in [false, true] {
        let mut wide = sources(imported, CALLS);
        let crate::ast::TypeDeclarationKind::Record { fields } = &mut wide[0].types[0].kind else {
            unreachable!()
        };
        fields[1].stable_id = "w".repeat(29);
        for (programs, width) in [
            (sources(imported, CALLS), 1024usize),
            (wide, 4096),
            (sources(imported, &CALLS.replace("key", "bad")), 16_384),
        ] {
            let p = programs.last().unwrap();
            let index = index_authored(&programs).unwrap();
            let maximum = dependency_identity_max(p, &index, &programs).unwrap();
            let run = |prior: bool| {
                let _guard = prior.then(previous);
                let ((pair, heap), refused, used, first) =
                    with_limit_usage_refusal(usize::MAX, || {
                        measure(|| {
                            let (full, retained) = selected_estimates(
                                p,
                                &index,
                                &programs,
                                Some(maximum),
                                6,
                                true,
                                None,
                            )
                            .unwrap();
                            [full, retained]
                        })
                    });
                assert!(!refused && first.is_none());
                assert!(!heap.invalid && heap.live == 0 && heap.allocated == heap.freed);
                (pair, used, heap)
            };
            let _ = run(true);
            let (before, prior_paid, old_heap) = run(true);
            let (after, paid, heap) = run(false);
            assert_eq!(heap, old_heap);
            assert_eq!(paid, prior_paid + 2 * 3 * super::COMPACT_SCRATCH);
            let delta = 3 * 8 * 4096usize.saturating_sub(width) * 64;
            for (old, new) in before.into_iter().zip(after) {
                assert_eq!(old.retained_hir, new.retained_hir + delta);
                assert_eq!(old.raw_clone_and_hir, new.raw_clone_and_hir + delta);
                assert_eq!(
                    old.retained_clone_and_hir,
                    new.retained_clone_and_hir + delta
                );
                assert_eq!(old.synthetic_ast, new.synthetic_ast);
                assert_eq!(old.runtime, new.runtime);
                assert_eq!(old.transient_import_clone, new.transient_import_clone);
                assert_eq!(old.retained_scratch, new.retained_scratch);
                eprintln!("OPT3357 imported={imported} width={width} hir={}=>{} pair_paid={prior_paid}=>{paid} through_drop={heap:?}", old.retained_hir,new.retained_hir);
            }
            for imports in [true, false] {
                let (_, overflow, old, _) = with_limit_usage_refusal(usize::MAX, || {
                    mode6_identity::discount(p, &index, imports).unwrap()
                });
                assert!(!overflow);
                let exact = old + 3 * (8192 + super::COMPACT_SCRATCH);
                for limit in [exact, exact - 1, old + 8192, 0] {
                    let ((ok, heap), refused, used, first) =
                        with_limit_usage_refusal(limit, || {
                            measure(|| {
                                match mode6_identity::discounts(p, &index, &programs, imports) {
                                    Ok((_, bytes)) => {
                                        assert_eq!(bytes, 3 * 8 * (16_384 - width));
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
                    assert!(!heap.invalid && heap.live == 0 && heap.allocated == heap.freed);
                    assert_eq!(ok, limit == exact);
                    assert_eq!(refused, !ok);
                    assert_eq!(first.is_some(), !ok);
                    if ok {
                        assert_eq!(used, exact);
                    }
                }
            }
        }
    }
}
