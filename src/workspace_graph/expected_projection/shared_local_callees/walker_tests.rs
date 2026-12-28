//! Exercise the full preceding walkers against both independent live owners.
use super::*;
use crate::bounded_output::{reserve_active_required, with_limit_usage_refusal};
use crate::test_allocation_observer::measure;
use crate::workspace_graph::expected_projection::{dependency_identity_max, shared_local_callees};
use sha2::{Digest, Sha256};
use std::cell::Cell;

thread_local! {
    static PRIOR: Cell<bool> = const { Cell::new(false) };
}
pub(in super::super) struct Before(bool);
impl Before {
    pub(in super::super) fn hold() -> Self {
        Self(PRIOR.replace(true))
    }
}
impl Drop for Before {
    fn drop(&mut self) {
        PRIOR.set(self.0);
    }
}
pub(super) fn previous() -> bool {
    PRIOR.get()
}

const BANK: usize = size_of::<[Option<(&Expr, usize)>; 129]>();

fn compare(programs: &[Program], modular: bool, old_banks: usize, imports: bool) -> usize {
    let authored = crate::workspace_graph::index_authored(programs).unwrap();
    let ctx = Context {
        program: &programs[0],
        authored: &authored,
        programs,
    };
    let run = |before: bool| {
        let _prior = before.then(Before::hold);
        let (result, refused, paid, first) = with_limit_usage_refusal(usize::MAX, || {
            measure(|| {
                if modular {
                    modular_census::count(ctx, imports).unwrap()
                } else {
                    count(ctx, imports).unwrap()
                }
            })
        });
        assert!(!refused && first.is_none());
        let ((proof, costs), heap) = result;
        assert_eq!(paid, costs.bytes);
        assert!(!heap.invalid && heap.live == 0);
        assert_eq!(heap.allocated, heap.freed);
        (
            proof.bytes,
            (
                proof.roots,
                proof.retained,
                proof.current_retained,
                proof.retention_closed,
                costs.slots,
                costs.bytes,
                heap,
            ),
        )
    };
    let old = run(true);
    let new = run(false);
    assert_eq!(old.1, new.1);
    assert_eq!(old.0 + BANK, new.0 + old_banks * BANK);
    eprintln!(
        "WALKER module={} modular={modular} imports={imports} banks={old_banks}->1 old={} new={} metadata={:?}",
        ctx.program.module, old.0, new.0, new.1
    );
    new.1 .0
}

fn forecast(programs: &[Program], old_banks: usize) {
    let index = crate::workspace_graph::index_authored(programs).unwrap();
    let program = &programs[0];
    let maximum = dependency_identity_max(program, &index, programs).unwrap();
    let run = |before: bool| {
        let _prior = before.then(Before::hold);
        let ((pair, heap), refused, paid, first) = with_limit_usage_refusal(usize::MAX, || {
            measure(|| {
                shared_local_callees::modular_pair::selected_estimates(
                    program,
                    &index,
                    programs,
                    Some(maximum),
                    6,
                    true,
                    None,
                )
                .unwrap()
            })
        });
        assert!(!refused && first.is_none());
        assert!(!heap.invalid && heap.live == 0);
        assert_eq!(heap.allocated, heap.freed);
        (pair, heap, paid)
    };
    let (old, old_heap, old_payment) = run(true);
    let (new, heap, payment) = run(false);
    assert_eq!((old_heap, old_payment), (heap, payment));
    for (a, b) in [(old.0, new.0), (old.1, new.1)] {
        assert_eq!(a.retained_hir + BANK, b.retained_hir + old_banks * BANK);
        assert_eq!(
            a.retained_clone_and_hir + BANK,
            b.retained_clone_and_hir + old_banks * BANK
        );
        assert_eq!(a.retained_scratch, b.retained_scratch);
        assert_eq!(a.synthetic_ast, b.synthetic_ast);
        assert_eq!(a.transient_import_clone, b.transient_import_clone);
        assert_eq!(a.runtime, b.runtime);
        eprintln!(
            "WALKER_FORECAST module={} retained_hir={} -> {} active_payment={payment} heap={heap:?}",
            program.module, a.retained_hir, b.retained_hir
        );
    }
}

#[test]
fn shared_walkers_price_cold_closed_doc_and_imported_forecasts_through_drop() {
    let doc = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/std/data-json-doc/src/doc.spx"
    ));
    let p = [crate::parse(doc, "doc.spx").unwrap()];
    assert_eq!(p[0].functions.len(), 19);
    assert!(p[0].module_uses.is_empty());
    // Each body is open. skip_space has one additional open ensures root.
    compare(&p, false, 20, true);
    compare(&p, true, 19, true);
    forecast(&p, 20);

    for n in [0, 1, 64] {
        let mut text = String::from("module cold;");
        for i in 0..n.max(1) {
            text.push_str(&format!("@id(\"f{i}\") fn f{i}()->i64{{{i}}} "));
        }
        let mut cold = crate::parse(&text, "cold.spx").unwrap();
        cold.functions.truncate(n);
        let p = [cold];
        for modular in [false, true] {
            compare(&p, modular, 0, true);
        }
        forecast(&p, 0);
    }
    let p = shared_local_callees::modular_session::tests::programs();
    for imports in [true, false] {
        compare(&p, true, 1, imports);
    }
    forecast(&p, 1);
}

#[test]
fn shared_walkers_reset_after_overflow_shadowing_generic_and_contract_roots() {
    let mut source = String::from(
        r#"module walks;
@id("helper") fn helper(x:i64)->i64 {x}
@id("generic") fn generic<T>(x:T)->T {let y=x;y}
@id("overflow") fn overflow()->i64 {let mut helper=0;"#,
    );
    // Repeated assignment targets fill the bounded name table. The first
    // walk stops at a block, with live ancestor frames still in the stack.
    source.push('{');
    source.push_str(&"helper=helper+1;".repeat(129));
    source.push_str(
        r#"helper}}
@id("later") fn later(x:i64)->i64 requires x>=0 ensures result>=0 {helper(x)+1}"#,
    );
    let mut p = [crate::parse(&source, "walks.spx").unwrap()];
    for _ in 0..2 {
        assert_eq!(compare(&p, false, 4, true), 1);
        assert_eq!(compare(&p, true, 2, true), 1);
        p[0].functions.reverse();
    }

    // Exceed the first walk's depth cap before the next unshadowed call.
    let mut deep = Expr {
        kind: ExprKind::Int(0),
        span: Default::default(),
    };
    for _ in 0..129 {
        deep = Expr {
            kind: ExprKind::Unary {
                op: crate::ast::UnaryOp::Neg,
                value: Box::new(deep),
            },
            span: Default::default(),
        };
    }
    p[0].functions[2].body = deep;
    assert_eq!(compare(&p, false, 4, true), 1);
    assert_eq!(compare(&p, true, 2, true), 1);
}

#[test]
fn shared_walkers_keep_affine_exact_short_sticky_and_complete_release() {
    let p = shared_local_callees::modular_session::tests::programs();
    let index = crate::workspace_graph::index_authored(&p).unwrap();
    let ctx = shared_local_callees::modular_session::tests::context(&p, &index);
    for before in [true, false] {
        let _prior = before.then(Before::hold);
        let run = |limit| {
            with_limit_usage_refusal(limit, || {
                measure(|| {
                    let result = modular_census::count(ctx, false);
                    let ok = result.is_ok();
                    drop(result);
                    if !ok {
                        assert!(!reserve_active_required(0));
                    }
                    ok
                })
            })
        };
        let ((ok, _), refused, paid, first) = run(usize::MAX);
        assert!(ok && !refused && first.is_none() && paid > 0);
        for (limit, success) in [(paid, true), (paid - 1, false), (0, false)] {
            let ((ok, heap), refused, _, first) = run(limit);
            assert_eq!(ok, success);
            assert_eq!(refused, !success);
            assert_eq!(first.is_some(), !success);
            assert!(!heap.invalid && heap.live == 0);
            assert_eq!(heap.allocated, heap.freed);
        }
    }
}

#[path = "../../identity_resolution/base/cache_billing/main7f8_reader.rs"]
mod reader;

const INVERSE: &str = include_str!("walker_inverse.json");
fn digest(text: &str) -> String {
    format!(
        "{:x}",
        crate::digest_hex::LowerHex(Sha256::digest(text.as_bytes()))
    )
}

// Authenticate the live source and each splice before older inverse offsets
// are used. The old file lengths and digests stay in their original gates.
pub(in super::super) fn prior_source(path: &str) -> Option<String> {
    let packet: serde_json::Value = serde_json::from_str(INVERSE).unwrap();
    let row = packet.get(path)?;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let compiled = match path {
        "src/workspace_graph/expected_projection/call_carriers_joint.rs" => {
            include_str!("../call_carriers_joint.rs")
        }
        "src/workspace_graph/expected_projection/shared_local_callees/modular_census.rs" => {
            include_str!("modular_census.rs")
        }
        "src/workspace_graph/expected_projection/call_carriers_tests.rs" => {
            include_str!("../call_carriers_tests.rs")
        }
        "src/workspace_graph/expected_projection/call_carriers/closed_roots_tests.rs" => {
            include_str!("../call_carriers/closed_roots_tests.rs")
        }
        "docs/WORKSPACE-SEMANTIC-GRAPH-V1.md" => include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/docs/WORKSPACE-SEMANTIC-GRAPH-V1.md"
        )),
        _ => unreachable!("only the two census and three historical source changes"),
    };
    let physical =
        reader::read(&root.join(path), compiled.len(), &digest(compiled), 2 << 20).unwrap();
    assert_eq!(physical, compiled);
    let expected = row["sha256"].as_str().unwrap();
    let mut text =
        crate::source_reflows::declared_history_inputs::expected_value(path, expected, compiled)
            .unwrap_or(physical);
    assert_eq!(text.len() as u64, row["length"]);
    assert_eq!(digest(&text), expected);
    let mut end = text.len();
    for edit in row["edits"].as_array().unwrap().iter().rev() {
        let start = usize::try_from(edit[0].as_u64().unwrap()).unwrap();
        let limit = usize::try_from(edit[1].as_u64().unwrap()).unwrap();
        assert!(limit <= end);
        assert_eq!(&text[start..limit], edit[2].as_str().unwrap());
        text.replace_range(start..limit, edit[3].as_str().unwrap());
        end = start;
    }
    assert_eq!(digest(&text), row["before"]);
    Some(text)
}

#[test]
fn shared_walkers_bind_both_immediate_executable_receivers_and_physical_inverse() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src/workspace_graph/expected_projection/shared_local_callees");
    let physical = |name: &str, text: &str| {
        assert_eq!(
            reader::read(&root.join(name), text.len(), &digest(text), 2 << 20).unwrap(),
            text
        );
    };
    physical("walker_inverse.json", INVERSE);
    for (path, name, before) in [
        (
            "src/workspace_graph/expected_projection/call_carriers_joint.rs",
            "joint_stack_before.rs",
            include_str!("joint_stack_before.rs"),
        ),
        (
            "src/workspace_graph/expected_projection/shared_local_callees/modular_census.rs",
            "modular_stack_before.rs",
            include_str!("modular_stack_before.rs"),
        ),
    ] {
        physical(name, before);
        let old = prior_source(path).unwrap();
        let original = before.replacen("fn count_before_stack<", "fn count_with_lookup<", 1);
        assert_eq!(old.matches(&original).count(), 1);
    }
}
