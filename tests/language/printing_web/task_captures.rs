//! Borrow and whole-owner checks at source task boundaries (#4146).
use semaprax::{format, graph, hir, parse};
use serde_json::Value;
const SOURCE: &str = include_str!("../../../examples/task-captures.spx");

#[test]
fn checked_captures_preserve_order_and_borrow_end() {
    let ast = parse(SOURCE, "capture.spx").unwrap();
    let canonical = format::canonical(&ast);
    let parsed = parse(&canonical, "capture.spx").unwrap();
    assert_eq!(format::canonical(&parsed), canonical);
    let g: Value = serde_json::from_str(&graph::to_json(&parsed).unwrap()).unwrap();
    let opts = graph::AgentContextV2Options::new(
        0,
        16384,
        1,
        [graph::AgentContextFilter::Effects],
        graph::AgentContextDirection::Forward,
    )
    .unwrap();
    for (id, mode) in [
        ("task_captures.split_sum", "borrow"),
        ("task_captures.owned_sizes", "own"),
    ] {
        let f = g["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["id"] == id)
            .unwrap();
        let scope = &f["task_scopes"][0];
        let context: Value = serde_json::from_str(
            &graph::agent_context_v2_json(&parsed, id, &opts)
                .unwrap()
                .unwrap(),
        )
        .unwrap();
        assert_eq!(context["facts"][0]["task_scopes"][0], *scope);
        let tasks = scope["tasks"].as_array().unwrap();
        assert_eq!(tasks.len(), 3);
        assert!(tasks[2].get("capture").is_none());
        for task in &tasks[..2] {
            let capture = &task["capture"];
            assert_eq!(capture["mode"], mode);
            assert!(capture["source"].is_string());
            if mode == "own" {
                assert_eq!(capture["commit"]["call"], task["call"]);
                assert_eq!(capture["cleanup_order"]["function"], task["callee"]);
            } else {
                assert_eq!(capture["borrow_end"]["expression"], task["call"]);
                assert_eq!(capture["borrow_end"]["phase"], "after");
            }
        }
        assert_ne!(tasks[0]["capture"]["source"], tasks[1]["capture"]["source"]);
    }
    super::default_prints(&canonical, 42, "");
    let shared = SOURCE.replace("sum(right)", "sum(left)");
    assert_ne!(shared, SOURCE);
    super::default_prints(&shared, 42, "");
}

#[test]
fn conflicting_transfers_highlight_both_sites() {
    for changed in [
        SOURCE.replace("let b = size(second);", "\nlet b = size(first);"),
        SOURCE
            .replace(
                "let a = size(first); let b = size(second);",
                "let a = size(first);\nlet b = sum(view);",
            )
            .replace(
                "tasks { let a = size(first);",
                "let view = bytes_as_slice(second); tasks { let a = size(first);",
            ),
        SOURCE
            .replace(
                "let a = size(first); let b = size(second);",
                "let a = sum(view);\nlet b = size(second);",
            )
            .replace(
                "tasks { let a = sum(view);",
                "let view = bytes_as_slice(first); tasks { let a = sum(view);",
            ),
    ] {
        let errors = hir::resolve(&parse(&changed, "capture.spx").unwrap()).unwrap_err();
        assert!(
            errors
                .iter()
                .any(|e| e.code == "SPX-T399" && e.related.is_some()),
            "{errors:?}"
        );
    }
}

#[test]
fn consumed_owner_cannot_be_reused_after_join() {
    let changed = SOURCE
        .replace(
            "tasks { let a = size(first);",
            "let answer = tasks { let a = size(first);",
        )
        .replace(
            "size(second); let c = add(a, b); join c }",
            "size(second); let c = add(a, b); join c }; answer + size(first)",
        );
    let errors = hir::resolve(&parse(&changed, "escape.spx").unwrap()).unwrap_err();
    assert!(
        errors
            .iter()
            .any(|e| e.code.starts_with("SPX-O") || e.message.contains("moved")),
        "{errors:?}"
    );
}

#[test]
fn forged_duplicate_owner_is_refused_before_execution() {
    use hir::{ResolvedExprKind as E, ResolvedStatement as S};
    let mut program = hir::resolve(&parse(SOURCE, "capture.spx").unwrap()).unwrap();
    let f = program
        .functions
        .iter_mut()
        .find(|f| f.id.as_str() == "task_captures.owned_sizes")
        .unwrap();
    let E::Block { tail, .. } = &mut f.body.kind else {
        panic!()
    };
    let E::Block { statements, .. } = &mut tail.kind else {
        panic!()
    };
    let S::Let { value, .. } = &mut statements[1] else {
        panic!()
    };
    let E::Call { args, .. } = &mut value.kind else {
        panic!()
    };
    let E::Place(place) = &mut args[0].kind else {
        panic!()
    };
    place.root = f.params[0].id.clone();
    assert_eq!(hir::validate(&program).unwrap_err().code, "SPX-H006");
}
