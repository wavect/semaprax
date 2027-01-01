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

const NESTED: &str = include_str!("../../../scripts/verification_audit/ownership/flat_helper.spx");

/// The nested owner example with `settle` and `main` replaced, so that tasks
/// move the leaves. `combine` keeps the two results in order.
fn projected(settle: &str, main: &str) -> String {
    let (shared, _) = NESTED.split_once("@id(\"audit.settle\")").unwrap();
    format!(
        r#"{shared}@id("audit.combine")
fn combine(a: i64, b: i64) -> i64
{{
    a * 10 + b
}}

@id("audit.settle")
fn settle({settle}
}}

@id("app.main")
fn main() -> i64
{{
    {main}
}}
"#
    )
}

/// `settle` on one packet, whose body is `body`.
fn settling(body: &str) -> String {
    projected(
        &format!("packet: own Envelope) -> i64\n{{\n    {body}"),
        "settle(make()) + discard(make())",
    )
}

/// The `capture` facts of the two moving tasks in `settle`.
fn projected_facts(source: &str) -> [Value; 2] {
    let ast = parse(source, "projected.spx").unwrap();
    let g: Value = serde_json::from_str(&graph::to_json(&ast).unwrap()).unwrap();
    let f = g["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["id"] == "audit.settle")
        .unwrap();
    let opts = graph::AgentContextV2Options::new(
        0,
        16384,
        1,
        [graph::AgentContextFilter::Effects],
        graph::AgentContextDirection::Forward,
    )
    .unwrap();
    let context: Value = serde_json::from_str(
        &graph::agent_context_v2_json(&ast, "audit.settle", &opts)
            .unwrap()
            .unwrap(),
    )
    .unwrap();
    assert_eq!(context["facts"][0]["task_scopes"], f["task_scopes"]);
    let tasks = f["task_scopes"][0]["tasks"].as_array().unwrap();
    assert_eq!(tasks.len(), 3);
    assert!(tasks[2].get("capture").is_none());
    [0, 1].map(|index| {
        let capture = &tasks[index]["capture"];
        assert_eq!(capture["mode"], "own");
        assert!(capture["source"].is_string());
        assert_eq!(capture["commit"]["call"], tasks[index]["call"]);
        assert_eq!(capture["cleanup_order"]["function"], "audit.consume");
        capture.clone()
    })
}

#[test]
fn projected_capture_paths_keep_one_root_and_stable_fields() {
    let source = settling(
        "tasks { let a = consume(packet.left.payload); let b = consume(packet.right.payload); let c = combine(a, b); join c }",
    );
    let canonical = format::canonical(&parse(&source, "projected.spx").unwrap());
    let parsed = parse(&canonical, "projected.spx").unwrap();
    assert_eq!(format::canonical(&parsed), canonical);
    let [left, right] = projected_facts(&canonical);
    assert_eq!(left["source"], right["source"]);
    assert_eq!(
        left["projections"],
        serde_json::json!(["audit.envelope.left", "audit.leaf.payload"])
    );
    assert_eq!(
        right["projections"],
        serde_json::json!(["audit.envelope.right", "audit.leaf.payload"])
    );
    // The untouched `trailing` leaf stays with the parent and is cleaned there.
    super::default_prints(&canonical, 75, "");
}

#[test]
fn projected_capture_of_equal_paths_in_two_roots_is_admitted() {
    let source = projected(
        "first: own Envelope, second: own Envelope) -> i64\n{\n    tasks { let a = consume(first.left.payload); let b = consume(second.left.payload); let c = combine(a, b); join c }",
        "settle(make(), make())",
    );
    let [first, second] = projected_facts(&source);
    assert_ne!(first["source"], second["source"]);
    assert_eq!(first["projections"], second["projections"]);
    super::default_prints(&source, 77, "");
}

#[test]
fn projected_capture_duplicates_mixed_modes_and_reuse_are_refused() {
    for (body, conflict) in [
        (
            "tasks { let a = consume(packet.left.payload); let b = consume(packet.left.payload); let c = combine(a, b); join c }",
            "packet.left.payload",
        ),
        // A disjoint move between the two does not hide the conflict.
        (
            "tasks { let a = consume(packet.left.payload); let b = consume(packet.right.payload); let d = consume(packet.left.payload); let c = combine(a, d); join c }",
            "packet.left.payload",
        ),
        // A disjoint leaf still cannot mix a view with a move.
        (
            "let view = bytes_as_slice(packet.right.payload); tasks { let a = peek(view); let b = consume(packet.left.payload); let c = combine(a, b); join c }",
            "packet.left.payload",
        ),
    ] {
        let mut source = settling(&body.replace("; let ", ";\nlet "));
        if body.contains("peek(view)") {
            source.push_str(r#"
@id("audit.peek")
fn peek(view: borrow Slice<u8>) -> i64 { i64_from_usize(byte_len(view)) }
"#);
        }
        let errors = hir::resolve(&parse(&source, "projected.spx").unwrap()).unwrap_err();
        let error = errors
            .iter()
            .find(|e| e.code == "SPX-T399")
            .unwrap_or_else(|| panic!("{errors:?}\n{source}"));
        let earlier = error.shown_related().next().expect("prior capture");
        let first = if body.contains("peek(view)") {
            source.find("peek(view)").unwrap() + "peek(".len()
        } else {
            source.find(conflict).unwrap()
        };
        assert_eq!(earlier.span.start, first, "{error:?}");
        let span = error.span.unwrap();
        assert_eq!(span.start, source.rfind(conflict).unwrap(), "{error:?}");
    }
    // The scope has one move of the leaf, so the ordinary move rule refuses
    // the later read.
    let reused = settling(
        "let answer = tasks { let a = consume(packet.left.payload); let b = consume(packet.right.payload); let c = combine(a, b); join c }; answer + consume(packet.left.payload)",
    );
    let errors = hir::resolve(&parse(&reused, "projected.spx").unwrap()).unwrap_err();
    assert!(
        errors
            .iter()
            .any(|e| e.code.starts_with("SPX-O") || e.message.contains("moved")),
        "{errors:?}"
    );
    assert!(errors.iter().all(|e| e.code != "SPX-T399"), "{errors:?}");
}

#[test]
fn projected_capture_rejects_forward_dependencies_and_computed_paths() {
    for argument in ["later.left", "a.left", "packet.left()", "packet.left + 1"] {
        let body = format!("tasks {{ let a = consume({argument}); let later = consume(packet.right.payload); join a }}");
        let error = parse(&settling(&body), "task-path.spx").unwrap_err();
        assert_eq!(error.code, "SPX-P199", "{argument}: {error:?}");
    }
    let path = "packet".to_owned() + &".left".repeat(300);
    let source = settling(&format!("tasks {{ let a = consume({path}); join a }}"));
    assert_eq!(parse(&source, "depth.spx").unwrap_err().code, "SPX-P207");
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
