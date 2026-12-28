//! Run both real visitors with only the former classifier condition restored.
use super::*;
use crate::bounded_output::with_limit_usage_refusal;
use crate::test_allocation_observer::measure;
use std::cell::Cell;

thread_local! {
    static BEFORE: Cell<bool> = const { Cell::new(false) };
}

pub(super) fn before() -> bool {
    // Historical census implementations call the shared visitor too.
    // Charge their original classifier even when our own switch is off.
    BEFORE.with(Cell::get)
        || super::super::before_scratch_selected()
        || super::super::closed_roots::before_selected()
        || super::super::tests::before_names_selected()
        || super::EAGER_NAMES.with(Cell::get)
}

fn predecessor<T>(run: impl FnOnce() -> T) -> T {
    struct Reset(bool);
    impl Drop for Reset {
        fn drop(&mut self) {
            BEFORE.with(|flag| flag.set(self.0));
        }
    }
    let _reset = Reset(BEFORE.with(|flag| flag.replace(true)));
    run()
}

#[test]
fn failed_classifier_suffix_preserves_both_censuses_and_prices_live_bodies() {
    // Every call in the sum is free, even when the first local observation
    // must roll back. Depth stays below the separate scalar retention limit.
    let sum = std::iter::repeat_n("helper()", 16)
        .collect::<Vec<_>>()
        .join("+");
    let tail_nodes = 16 + 15;
    for modular in [false, true] {
        let import = if modular {
            r#"use function @id("remote") from census.provider as remote;"#
        } else {
            ""
        };
        // A contract root can invalidate retention without being a body.
        // The record constructor fails both proofs before its field and sum.
        for (case, contract, prefix, guards, skipped, slots, retained) in [
            ("covered", "true", "", 0, 0, 16, 2),
            ("body", "true", r#"let s="ok";"#, tail_nodes, 0, 16, 1),
            ("contract", r#""a"=="a""#, "", 1 + tail_nodes, 0, 16, 1),
            (
                "rollback",
                "true",
                "let prior=helper(); let row=Row { n: 1 };",
                1 + tail_nodes,
                1 + tail_nodes,
                0,
                1,
            ),
        ] {
            let source = format!(
                r#"module census.app;
{import}
@id("row") record Row {{ @id("row.n") n:i64, }}
@id("helper") fn helper()->i64{{1}}
@id("main") fn main()->i64 requires {contract} {{ {prefix} {sum} }}"#
            );
            let mut programs = vec![crate::parse(&source, "app.spx").unwrap()];
            if modular {
                programs.push(
                    crate::parse(
                        r#"module census.provider; @id("remote") fn remote()->i64{0}"#,
                        "provider.spx",
                    )
                    .unwrap(),
                );
            }
            let authored = crate::workspace_graph::index_authored(&programs).unwrap();
            let context = Context {
                program: &programs[0],
                authored: &authored,
                programs: &programs,
            };
            let run = || {
                let (result, refused, charged, first) =
                    with_limit_usage_refusal(usize::MAX, || {
                        measure(|| {
                            if modular {
                                modular_census::count(context, true).unwrap()
                            } else {
                                count(context, true).unwrap()
                            }
                        })
                    });
                assert!(!refused && first.is_none());
                let ((_, local), metrics) = &result;
                assert_eq!(charged, local.bytes);
                assert!(!metrics.invalid);
                assert_eq!(metrics.allocated, metrics.freed);
                result
            };
            let ((old, old_local), old_heap) = predecessor(run);
            let ((new, local), heap) = run();
            assert_eq!(heap, old_heap);
            assert_eq!(heap.live, 0);
            assert_eq!(new.roots, old.roots);
            assert_eq!(new.roots, 16);
            assert_eq!(new.retained, old.retained);
            assert_eq!(new.retained.functions, retained);
            assert_eq!(new.current_retained, old.current_retained);
            assert_eq!(new.retention_closed, old.retention_closed);
            assert_eq!(
                (local.slots, local.bytes),
                (old_local.slots, old_local.bytes)
            );
            assert_eq!(local.slots, slots);
            assert!(local.bytes > 0);
            // Each skipped leaf/binary classifier charged two expression
            // loans, charge's two references and two boolean results.
            let removed = skipped * (4 * size_of::<usize>() + 2 * size_of::<bool>());
            let added = guards * 3 * size_of::<bool>();
            eprintln!(
                "classifier modular={modular} case={case} old={} new={} local={} added={added} removed={removed}",
                old.bytes, new.bytes, local.bytes
            );
            assert_eq!(new.bytes + removed, old.bytes + added);
        }
    }
}
