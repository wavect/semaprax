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
            if n == 8 { 8 * 8 * (16_384 - 4_096) } else { 0 }
        );
    }
}
