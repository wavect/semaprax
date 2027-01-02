//! Borrow and owner checks at source task boundaries (#4146).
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

fn mixed(reader_first: bool) -> String {
    let calls = if reader_first {
        "let view = bytes_as_slice(first); tasks { let a = sum(view);\nlet b = size(second);"
    } else {
        "let view = bytes_as_slice(second); tasks { let a = size(first);\nlet b = sum(view);"
    };
    SOURCE
        .replace("tasks { let a = size(first); let b = size(second);", calls)
        .replace(
            "    total\n}",
            "    total + i64_from_usize(byte_len(view))\n}",
        )
        .replace("if total == 42 && count == 42 { 42 } else { 0 }", "count")
}

fn ranged(source: &str) -> String {
    let (prefix, body) = source.split_once("fn owned_sizes").unwrap();
    let body = body
        .replace(
            "let view = bytes_as_slice(",
            "let original = bytes_as_slice(",
        )
        .replace(
            "; tasks {",
            "; let alias = original; let view = byte_range(alias, 1usize, 3usize); tasks {",
        );
    format!("{prefix}fn owned_sizes{body}")
}

fn conflict(source: &str) {
    let errors = hir::resolve(&parse(source, "capture.spx").unwrap()).unwrap_err();
    let error = errors
        .iter()
        .find(|e| e.code == "SPX-T399")
        .unwrap_or_else(|| panic!("{errors:?}\n{source}"));
    let argument = |binding: &str| {
        let start = source.rfind(binding).unwrap();
        start + source[start..].find('(').unwrap() + 1
    };
    assert_eq!(
        error.shown_related().next().unwrap().span.start,
        argument("let a = ")
    );
    assert_eq!(error.span.unwrap().start, argument("let b = "));
}

#[test]
fn conflicting_transfers_highlight_both_sites() {
    conflict(&SOURCE.replace("let b = size(second);", "\nlet b = size(first);"));
    for reader_first in [true, false] {
        let source = mixed(reader_first);
        let ast = parse(&source, "capture.spx").unwrap();
        hir::resolve(&ast).unwrap();
        let (read, moved) = if reader_first {
            ("first", "second")
        } else {
            ("second", "first")
        };
        let view = format!("let view = bytes_as_slice({read}); ");
        let same = source.replace(&view, &format!("let view = bytes_as_slice({moved}); "));
        conflict(&same);
        conflict(&ranged(&same));
        let unknown = source
            .replace(&view, "")
            .replace(
                "second: own Bytes)",
                "second: own Bytes, view: borrow Slice<u8>)",
            )
            .replace(
                "owned_sizes(first, second)",
                "owned_sizes(first, second, view)",
            );
        conflict(&unknown);
    }
}

#[test]
fn mixed_captures_round_trip_and_settle_in_order() {
    for reader_first in [true, false] {
        let source = mixed(reader_first);
        let canonical = format::canonical(&parse(&source, "mixed.spx").unwrap());
        let ast = parse(&canonical, "mixed.spx").unwrap();
        assert_eq!(format::canonical(&ast), canonical);
        let id = "task_captures.owned_sizes";
        let g: Value = serde_json::from_str(&graph::to_json(&ast).unwrap()).unwrap();
        let f = g["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["id"] == id)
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
            &graph::agent_context_v2_json(&ast, id, &opts)
                .unwrap()
                .unwrap(),
        )
        .unwrap();
        assert_eq!(context["facts"][0]["task_scopes"], f["task_scopes"]);
        let tasks = &f["task_scopes"][0]["tasks"];
        let reader = &tasks[usize::from(!reader_first)];
        let owner = &tasks[usize::from(reader_first)];
        assert_eq!(reader["capture"]["mode"], "borrow");
        assert_eq!(
            reader["capture"]["borrow_end"]["expression"],
            reader["call"]
        );
        assert_eq!(owner["capture"]["mode"], "own");
        assert_eq!(owner["capture"]["commit"]["call"], owner["call"]);
        assert_eq!(
            owner["capture"]["cleanup_order"]["function"],
            "task_captures.size"
        );
        // Only the mixed reader sees zeroes. The array reader in main succeeds.
        super::default_prints(&canonical, 42, "");
        let failure = source.replace("total = total + value", "total = total / value");
        super::default_fails(&failure, super::ARITHMETIC, "semaprax.arithmetic.v1 4");
    }
}

#[test]
fn mixed_tasks_stay_on_the_caller() {
    // Replace the other, worker-eligible scope with ordinary calls.
    for reader_first in [true, false] {
        // Keep the worker-eligible fold intact. The pure reader scope
        // dispatches once, and removing it leaves no dispatch at all.
        let both = mixed(reader_first).replace("total + i64_from_usize(byte_len(view))", "total");
        let emit =
            |source: &str| semaprax::codegen::emit_c(&parse(source, "mixed.spx").unwrap()).unwrap();
        let dispatch = "spx_status = spx_task_dispatch(";
        assert_eq!(emit(&both).matches(dispatch).count(), 1);
        let source = both.replace(
            "tasks { let a = sum(left); let b = sum(right); let c = add(a, b); join c }",
            "let a = sum(left); let b = sum(right); add(a, b)",
        );
        assert_eq!(source.matches("tasks {").count(), 1);
        assert!(!emit(&source).contains(dispatch));
    }
}

#[test]
fn mixed_scope_does_not_restore_a_transferred_owner() {
    let source = mixed(true)
        .replace("; tasks {", "; let answer = tasks {")
        .replace(
            "size(second); let c = add(a, b); join c }",
            "size(second); let c = add(a, b); join c }; answer + size(second)",
        );
    let errors = hir::resolve(&parse(&source, "mixed.spx").unwrap()).unwrap_err();
    assert!(
        errors
            .iter()
            .any(|e| e.code.starts_with("SPX-O") || e.message.contains("moved")),
        "{errors:?}"
    );
    assert!(errors.iter().all(|e| e.code != "SPX-T399"), "{errors:?}");
}

#[test]
fn forged_root_behind_a_range_alias_is_refused() {
    use hir::{ResolvedExprKind as E, ResolvedStatement as S};
    let source = ranged(&mixed(true));
    let mut program = hir::resolve(&parse(&source, "mixed.spx").unwrap()).unwrap();
    hir::validate(&program).unwrap();
    let f = program
        .functions
        .iter_mut()
        .find(|f| f.id.as_str() == "task_captures.owned_sizes")
        .unwrap();
    let E::Block { statements, .. } = &mut f.body.kind else {
        panic!()
    };
    let S::Let { value, .. } = &mut statements[0] else {
        panic!()
    };
    let E::BorrowPlace { place, .. } = &mut value.kind else {
        panic!()
    };
    place.root = f.params[1].id.clone();
    let error = hir::validate(&program).unwrap_err();
    assert_eq!(error.code, "SPX-H006");
    assert_eq!(error.message, "invalid lexical task scope");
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

/// The `capture` facts of the first two tasks in `settle`.
fn projected_facts(source: &str, modes: [&str; 2]) -> [Value; 2] {
    capture_facts(source, modes, "audit.consume")
}

fn capture_facts(source: &str, modes: [&str; 2], consuming: &str) -> [Value; 2] {
    let ast = parse(source, "projected.spx").unwrap();
    let document = graph::to_json(&ast).unwrap();
    let g: Value = serde_json::from_str(&document).unwrap();
    if modes.contains(&"borrow") {
        let schema = if consuming == "audit.score" {
            "semaprax.graph.v91"
        } else {
            "semaprax.graph.v89"
        };
        assert_eq!(g["schema"], schema);
        graph::verify_json(&ast, &document).unwrap();
        assert_eq!(graph::to_legacy_json(&ast).unwrap_err()[0].code, "SPX-G410");
        assert!(graph::reject_evidence_schema(schema).is_err());
        let forged = document.replacen(schema, "semaprax.graph.v27", 1);
        assert_eq!(
            graph::verify_json(&ast, &forged).unwrap_err()[0].code,
            "SPX-G411"
        );
    }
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
        assert_eq!(capture["mode"], modes[index]);
        assert!(capture["source"].is_string());
        if modes[index] == "own" {
            assert_eq!(capture["commit"]["call"], tasks[index]["call"]);
            assert_eq!(capture["cleanup_order"]["function"], consuming);
        } else {
            assert_eq!(capture["borrow_end"]["expression"], tasks[index]["call"]);
            assert_eq!(capture["borrow_end"]["phase"], "after");
        }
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
    let [left, right] = projected_facts(&canonical, ["own"; 2]);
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
    let [first, second] = projected_facts(&source, ["own"; 2]);
    assert_ne!(first["source"], second["source"]);
    assert_eq!(first["projections"], second["projections"]);
    super::default_prints(&source, 77, "");
}

fn mixed_fields(reader_first: bool, ranged: bool) -> String {
    let binding = if ranged {
        "let original = bytes_as_slice(packet.right.payload); let alias = original; let view = byte_range(alias, 1usize, 2usize);"
    } else {
        "let view = bytes_as_slice(packet.right.payload);"
    };
    let calls = if reader_first {
        "let a = peek(view);\nlet b = consume(packet.left.payload);"
    } else {
        "let a = consume(packet.left.payload);\nlet b = peek(view);"
    };
    let mut source = settling(&format!(
        "{binding}\ntasks {{ {calls} let c = combine(a, b); join c }}"
    ));
    source.push_str(
        r#"
@id("audit.peek")
fn peek(view: borrow Slice<u8>) -> i64 { i64_from_usize(byte_len(view)) }
"#,
    );
    source
}

#[test]
fn projected_capture_mixes_sibling_fields_in_either_order() {
    for (reader_first, ranged, expected) in [
        (true, false, 27),
        (false, false, 72),
        (true, true, 17),
        (false, true, 71),
    ] {
        let source = mixed_fields(reader_first, ranged);
        let canonical = format::canonical(&parse(&source, "projected.spx").unwrap());
        assert_eq!(
            format::canonical(&parse(&canonical, "projected.spx").unwrap()),
            canonical
        );
        let modes = if reader_first {
            ["borrow", "own"]
        } else {
            ["own", "borrow"]
        };
        let facts = projected_facts(&canonical, modes);
        let moved = &facts[usize::from(reader_first)];
        assert_eq!(
            moved["projections"],
            serde_json::json!(["audit.envelope.left", "audit.leaf.payload"])
        );
        super::default_prints(&canonical, expected, "");
    }
}

#[test]
fn projected_capture_overlap_is_refused_even_at_last_read() {
    for reader_first in [true, false] {
        for ranged in [true, false] {
            let source = mixed_fields(reader_first, ranged);
            // The reader's last use cannot release the field for a sibling task.
            conflict(&source.replace(
                "consume(packet.left.payload)",
                "consume(packet.right.payload)",
            ));
        }
    }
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
    ] {
        let source = settling(&body.replace("; let ", ";\nlet "));
        let errors = hir::resolve(&parse(&source, "projected.spx").unwrap()).unwrap_err();
        let error = errors
            .iter()
            .find(|e| e.code == "SPX-T399")
            .unwrap_or_else(|| panic!("{errors:?}\n{source}"));
        let earlier = error.shown_related().next().expect("prior capture");
        let first = source.find(conflict).unwrap();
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
        let body = format!(
            "tasks {{ let a = consume({argument}); let later = consume(packet.right.payload); join a }}"
        );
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

#[test]
fn forged_sibling_view_cannot_alias_the_moved_field() {
    use hir::{ResolvedExprKind as E, ResolvedStatement as S};
    for reader_first in [true, false] {
        let source = mixed_fields(reader_first, true);
        let mut program = hir::resolve(&parse(&source, "fields.spx").unwrap()).unwrap();
        hir::validate(&program).unwrap();
        let f = program
            .functions
            .iter_mut()
            .find(|f| f.id.as_str() == "audit.settle")
            .unwrap();
        let E::Block { statements, tail } = &mut f.body.kind else {
            panic!()
        };
        let S::Let { value, .. } = &mut statements[0] else {
            panic!()
        };
        let E::BorrowPlace {
            place: borrowed, ..
        } = &mut value.kind
        else {
            panic!()
        };
        let E::Block {
            statements: rows, ..
        } = &tail.kind
        else {
            panic!()
        };
        let S::Let { value, .. } = &rows[usize::from(reader_first)] else {
            panic!()
        };
        let E::Call { args, .. } = &value.kind else {
            panic!()
        };
        let E::Place(moved) = &args[0].kind else {
            panic!()
        };
        assert_eq!(borrowed.root, moved.root);
        assert_ne!(borrowed.projections, moved.projections);
        // Keep the type and root identical but redirect the original view,
        // two aliases before the task, onto the leaf consumed by its sibling.
        borrowed.projections.clone_from(&moved.projections);
        let error = hir::validate(&program).unwrap_err();
        assert_eq!(error.code, "SPX-H006");
        // A transfer before the read also violates the ordinary loan
        // rule. A last read before transfer needs the scope entry check.
        let expected = if reader_first {
            "invalid lexical task scope"
        } else {
            "move, mutation, or transfer overlaps an active shared loan"
        };
        assert_eq!(error.message, expected, "reader_first={reader_first}");
    }
}

#[test]
fn mixed_fields_leave_only_the_untouched_owners_with_the_parent() {
    let source = mixed_fields(true, false)
        .replace("tasks {", "let answer = tasks {")
        .replace("join c }", "join c }; answer + consume(packet.trailing)");
    let parsed = parse(&source, "after-join.spx").unwrap();
    hir::resolve(&parsed).unwrap();
    let reused = source.replace("consume(packet.trailing)", "consume(packet.left.payload)");
    let errors = hir::resolve(&parse(&reused, "moved.spx").unwrap()).unwrap_err();
    assert!(
        errors
            .iter()
            .any(|e| e.code.starts_with("SPX-O") || e.message.contains("moved")),
        "{errors:?}"
    );
    assert!(errors.iter().all(|e| e.code != "SPX-T399"), "{errors:?}");
}

// The fixture includes a separate direct byte reader. Check the additive Graph v91
// route when the consuming row takes a sibling subtree instead of a leaf.
#[test]
fn record_capture_paths_and_commits_survive_graph_and_context_replay() {
    let source = projected(
        "first: own Envelope, second: own Envelope) -> i64\n{\n    tasks { let a = discard(first); let b = discard(second); let c = combine(a, b); join c }",
        "settle(make(), make())",
    );
    let [first, second] = capture_facts(&source, ["own"; 2], "audit.discard");
    assert_ne!(first["source"], second["source"]);
    for fact in [first, second] {
        assert!(fact.get("projections").is_none());
    }
    for reader_first in [true, false] {
        let mut source = mixed_fields(reader_first, true)
            .replace("consume(packet.left.payload)", "score(packet.left)");
        source
            .push_str("\n@id(\"audit.score\") fn score(value: own Leaf) -> i64 { value.marker }\n");
        let modes = if reader_first {
            ["borrow", "own"]
        } else {
            ["own", "borrow"]
        };
        let facts = capture_facts(&source, modes, "audit.score");
        let moved = &facts[usize::from(reader_first)];
        assert_eq!(
            moved["projections"],
            serde_json::json!(["audit.envelope.left"])
        );
        let parsed = parse(&source, "projected.spx").unwrap();
        let document = graph::to_json(&parsed).unwrap();
        let actual = r#""projections":["audit.envelope.left"]"#;
        let row = document.find("\"capture\":{\"mode\":\"own\"").unwrap();
        let (before, after) = document.split_at(row);
        let altered = after.replacen(actual, r#""projections":["audit.envelope.right"]"#, 1);
        assert_ne!(after, altered);
        assert!(graph::verify_json(&parsed, &format!("{before}{altered}")).is_err());
    }
}

#[test]
fn forged_subtree_capture_cannot_cover_a_reader_at_last_use() {
    use hir::{ResolvedExprKind as E, ResolvedStatement as S};
    let mut source =
        mixed_fields(true, true).replace("consume(packet.left.payload)", "score(packet.left)");
    source.push_str("\n@id(\"audit.score\") fn score(value: own Leaf) -> i64 { value.marker }\n");
    let mut program = hir::resolve(&parse(&source, "subtree.spx").unwrap()).unwrap();
    hir::validate(&program).unwrap();
    let f = program
        .functions
        .iter_mut()
        .find(|f| f.id.as_str() == "audit.settle")
        .unwrap();
    let E::Block { statements, tail } = &mut f.body.kind else {
        panic!()
    };
    let E::BorrowPlace {
        place: borrowed, ..
    } = &statements[0].value().kind
    else {
        panic!()
    };
    let E::Block {
        statements: rows, ..
    } = &mut tail.kind
    else {
        panic!()
    };
    let S::Let { value, .. } = &mut rows[1] else {
        panic!()
    };
    let E::Call { args, .. } = &mut value.kind else {
        panic!()
    };
    let E::Place(moved) = &mut args[0].kind else {
        panic!()
    };
    assert_eq!(borrowed.root, moved.root);
    assert_eq!(moved.projections.len(), 1);
    assert_eq!(borrowed.projections.len(), 2);
    moved.projections[0] = borrowed.projections[0].clone();
    let error = hir::validate(&program).unwrap_err();
    assert_eq!(error.code, "SPX-H006");
    assert_eq!(error.message, "invalid lexical task scope");
}

#[test]
fn forged_concrete_generic_record_capture_is_rejected() {
    use hir::{OwnershipMode, ResolvedExprKind as E, ResolvedStatement as S, ResolvedType};
    let source = r#"module generic_task_capture;
@id("generic_task.pair")
record Pair<T, U> {
    @id("generic_task.pair.left") left: T,
    @id("generic_task.pair.right") right: U,
}
@id("generic_task.score")
fn score(pair: own Pair<Bytes, bool>) -> i64 {
    match own pair {
        Pair { left: payload, right: present } => if present { byte_len(bytes_as_slice(payload)) as i64 } else { 0 },
    }
}
@id("generic_task.add") fn add(a: i64, b: i64) -> i64 { a + b }
@id("generic_task.run")
fn run(first: own Pair<Bytes, bool>, second: own Pair<Bytes, bool>) -> i64 {
    tasks { let a = score(first); let b = score(second); let result = add(a, b); join result }
}
@id("generic_task.main") fn main() -> i64 {
    let first = Pair<Bytes, bool> { left: bytes_zeroed(2usize), right: true };
    let second = Pair<Bytes, bool> { left: bytes_zeroed(3usize), right: true };
    run(first, second)
}
"#;
    let parsed = parse(source, "generic-task-capture.spx").unwrap();
    let valid = hir::resolve(&parsed).unwrap();
    hir::validate(&valid).unwrap();

    for forge_type in [false, true] {
        let mut hostile = valid.clone();
        let function = hostile
            .functions
            .iter_mut()
            .find(|f| f.id.as_str() == "generic_task.run")
            .unwrap();
        let E::Block { tail, .. } = &mut function.body.kind else {
            panic!()
        };
        let E::Block { statements, .. } = &mut tail.kind else {
            panic!()
        };
        let S::Let { value, .. } = &mut statements[0] else {
            panic!()
        };
        let E::Call { args, .. } = &mut value.kind else {
            panic!()
        };
        assert_eq!(args[0].ownership, OwnershipMode::Own);
        if forge_type {
            let ResolvedType::Nominal { arguments, .. } = &mut args[0].ty else {
                panic!()
            };
            assert_eq!(arguments[1], ResolvedType::Bool);
            arguments[1] = ResolvedType::I64;
        } else {
            args[0].ownership = OwnershipMode::Borrow;
        }
        assert_eq!(
            hir::validate(&hostile).unwrap_err().code,
            "SPX-H006",
            "forge_type={forge_type}"
        );
    }
}

// A single owner or view can appear alongside scalar arguments at either end.
fn scalar_capture(capture_first: bool) -> String {
    let (view_params, owner_params, view_args, owner_args) = if capture_first {
        (
            "view: borrow Slice<u8>, n: i64, extra: i64",
            "input: own Bytes, n: i64, extra: i64",
            "view, seed, 1",
            "body, seed, 1",
        )
    } else {
        (
            "n: i64, extra: i64, view: borrow Slice<u8>",
            "n: i64, extra: i64, input: own Bytes",
            "seed, 1, view",
            "seed, 1, body",
        )
    };
    format!(
        r#"module scalar_capture;
@id("scalar_capture.add") fn add(a: i64, b: i64) -> i64 {{ a + b }}
@id("scalar_capture.read") fn read({view_params}) -> i64 {{ i64_from_usize(byte_len(view)) + n + extra }}
@id("scalar_capture.consume") fn consume({owner_params}) -> i64 {{ i64_from_usize(byte_len(bytes_as_slice(input))) + n + extra }}
@id("scalar_capture.run") fn run(data: own Bytes, body: own Bytes, base: i64) -> i64 {{
    let view = bytes_as_slice(data);
    tasks {{ let seed = add(base, 1); let a = read({view_args}); let b = consume({owner_args}); let answer = add(a, b); join answer }}
}}
@id("scalar_capture.main") fn main() -> i64 {{
    let data = bytes_zeroed(4usize);
    let body = bytes_zeroed(20usize);
    run(data, body, 2)
}}
"#
    )
}

#[test]
fn scalar_arguments_keep_capture_and_dependency_facts() {
    for first in [true, false] {
        let source = scalar_capture(first);
        let ast = parse(&source, "scalar-capture.spx").unwrap();
        let canonical = format::canonical(&ast);
        let ast = parse(&canonical, "scalar-capture.spx").unwrap();
        assert_eq!(format::canonical(&ast), canonical);
        hir::validate(&hir::resolve(&ast).unwrap()).unwrap();
        let document = graph::to_json(&ast).unwrap();
        graph::verify_json(&ast, &document).unwrap();
        let g: Value = serde_json::from_str(&document).unwrap();
        let f = g["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["id"] == "scalar_capture.run")
            .unwrap();
        let tasks = f["task_scopes"][0]["tasks"].as_array().unwrap();
        for (index, mode) in [(1, "borrow"), (2, "own")] {
            let task = &tasks[index];
            assert_eq!(task["capture"]["mode"], mode);
            assert_eq!(task["capture"]["argument"], if first { 0 } else { 2 });
            assert_eq!(task["dependencies"][0]["task"], tasks[0]["id"]);
            assert_eq!(
                task["dependencies"][0]["argument"],
                if first { 1 } else { 0 }
            );
            if mode == "own" {
                assert_eq!(task["capture"]["commit"]["call"], task["call"]);
                assert_eq!(
                    task["capture"]["commit"]["parameter_index"],
                    task["capture"]["argument"]
                );
                assert_eq!(task["capture"]["cleanup_order"]["function"], task["callee"]);
            } else {
                assert_eq!(task["capture"]["borrow_end"]["expression"], task["call"]);
            }
        }
        super::default_prints(&canonical, 32, "");
    }
}

#[test]
fn scalar_capture_preserves_source_order_failure() {
    for first in [true, false] {
        let source = scalar_capture(first)
            .replace(
                "i64_from_usize(byte_len(view)) + n + extra",
                "n / (extra - 1)",
            )
            .replace(
                "i64_from_usize(byte_len(bytes_as_slice(input))) + n + extra",
                "9223372036854775807 + n",
            );
        super::default_fails(&source, super::ARITHMETIC, "semaprax.arithmetic.v1 4");
    }
}

#[test]
fn scalar_arguments_do_not_admit_multiple_captures_or_hidden_calls() {
    let source = scalar_capture(true);
    let two = source
        .replace(
            "fn consume(input: own Bytes, n: i64, extra: i64)",
            "fn consume(input: own Bytes, other: borrow Slice<u8>, extra: i64)",
        )
        .replace(
            "+ n + extra }\n@id(\"scalar_capture.run\")",
            "+ i64_from_usize(byte_len(other)) + extra }\n@id(\"scalar_capture.run\")",
        )
        .replace("consume(body, seed, 1)", "consume(body, view, 1)");
    let errors = hir::resolve(&parse(&two, "two-captures.spx").unwrap()).unwrap_err();
    assert!(errors.iter().any(|e| e.code == "SPX-T398"), "{errors:?}");
    let hidden = source.replace("read(view, seed, 1)", "read(view, add(seed, 1), 1)");
    assert_eq!(
        parse(&hidden, "nested-call.spx").unwrap_err().code,
        "SPX-P199"
    );
    let wrong = source.replace("read(view, seed, 1)", "read(view, true, 1)");
    assert!(hir::resolve(&parse(&wrong, "bad-scalar.spx").unwrap()).is_err());
}

#[test]
fn scalar_arguments_keep_projected_owner_paths_and_conflicts() {
    for first in [true, false] {
        let (params, args) = if first {
            ("value: own Bytes, n: i64", "packet.left.payload, seed")
        } else {
            ("n: i64, value: own Bytes", "seed, packet.left.payload")
        };
        let mut source = settling(&format!(
            "let seed = 2; tasks {{ let a = consume_extra({args}); let b = consume(packet.right.payload); let c = combine(a, b); join c }}"
        ));
        source.push_str(&format!("\n@id(\"audit.consume_extra\") fn consume_extra({params}) -> i64 {{ consume(value) + n }}\n"));
        let ast = parse(&source, "projected-scalars.spx").unwrap();
        let canonical = format::canonical(&ast);
        let ast = parse(&canonical, "projected-scalars.spx").unwrap();
        assert_eq!(format::canonical(&ast), canonical);
        let doc = graph::to_json(&ast).unwrap();
        graph::verify_json(&ast, &doc).unwrap();
        let graph: Value = serde_json::from_str(&doc).unwrap();
        let f = graph["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["id"] == "audit.settle")
            .unwrap();
        let capture = &f["task_scopes"][0]["tasks"][0]["capture"];
        assert_eq!(capture["argument"], if first { 0 } else { 1 });
        assert_eq!(
            capture["projections"],
            serde_json::json!(["audit.envelope.left", "audit.leaf.payload"])
        );
        super::default_prints(&canonical, 95, "");
        // Exercise the multiline form as well as compact CLI and editor cases.
        let overlap = source.replace("; let ", ";\nlet ").replace(
            "consume(packet.right.payload)",
            "consume(packet.left.payload)",
        );
        let errors = hir::resolve(&parse(&overlap, "overlap.spx").unwrap()).unwrap_err();
        let error = errors
            .iter()
            .find(|e| e.code == "SPX-T399")
            .unwrap_or_else(|| panic!("{errors:?}"));
        assert_eq!(
            error.shown_related().next().unwrap().span.start,
            overlap.find("packet.left.payload").unwrap()
        );
        assert_eq!(
            error.span.unwrap().start,
            overlap.rfind("packet.left.payload").unwrap()
        );
    }
}

#[test]
fn scalar_capture_projects_nonzero_view_and_transfer_slots() {
    let source = mixed_fields(true, true)
        .replace("fn peek(view:", "fn peek(delta: i64, view:")
        .replace("{ i64_from_usize(byte_len(view)) }", "{ delta + i64_from_usize(byte_len(view)) }")
        .replace("peek(view);", "peek(2, view);")
        .replace("consume(packet.left.payload);", "adjust(a, packet.left.payload);")
        + "\n@id(\"audit.adjust\") fn adjust(n: i64, value: own Bytes) -> i64 { consume(value) + n }\n";
    let ast = parse(&source, "positioned-loan.spx").unwrap();
    let document = graph::to_json(&ast).unwrap();
    graph::verify_json(&ast, &document).unwrap();
    let g: Value = serde_json::from_str(&document).unwrap();
    assert_eq!(g["schema"], "semaprax.graph.v92");
    let f = g["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["id"] == "audit.settle")
        .unwrap();
    let tasks = &f["task_scopes"][0]["tasks"];
    assert_eq!(tasks[0]["capture"]["argument"], 1);
    assert_eq!(tasks[1]["capture"]["commit"]["parameter_index"], 1);
    assert_eq!(tasks[1]["dependencies"][0]["argument"], 0);
    assert_eq!(graph::to_legacy_json(&ast).unwrap_err()[0].code, "SPX-G410");
    assert!(graph::reject_evidence_schema("semaprax.graph.v92").is_err());
    let forged = document.replacen("semaprax.graph.v92", "semaprax.graph.v91", 1);
    assert!(graph::verify_json(&ast, &forged).is_err());
    super::default_prints(&source, 40, "");
}

#[test]
fn scalar_capture_middle_slot_and_forged_generic_arguments() {
    use hir::{OwnershipMode, ResolvedExprKind as E, ResolvedStatement as S};
    let source = r#"module indexed;
@id("indexed.pair")
record Pair<T> { @id("indexed.payload") payload: T, }
@id("indexed.score")
fn score(n: i64, item: own Pair<Bytes>, extra: i64) -> i64 {
    match own item {
        Pair { payload: data } => n + (byte_len(bytes_as_slice(data)) as i64) + extra,
    }
}
@id("indexed.run")
fn run(first: own Pair<Bytes>, second: own Pair<Bytes>) -> i64 {
    tasks { let a = score(1, first, 2); let b = score(a, second, 3); join b }
}
@id("indexed.main") fn main() -> i64 {
    let first = Pair<Bytes> { payload: bytes_zeroed(2usize) };
    let second = Pair<Bytes> { payload: bytes_zeroed(3usize) };
    run(first, second)
}
"#;
    let ast = parse(source, "indexed.spx").unwrap();
    let valid = hir::resolve(&ast).unwrap();
    hir::validate(&valid).unwrap();
    let document = graph::to_json(&ast).unwrap();
    graph::verify_json(&ast, &document).unwrap();
    super::default_prints(source, 11, "");
    for slot in 0..3 {
        let mut hostile = valid.clone();
        let f = hostile
            .functions
            .iter_mut()
            .find(|f| f.id.as_str() == "indexed.run")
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
        if slot == 1 {
            args[slot].ownership = OwnershipMode::Borrow;
        } else {
            args[slot] = args[1].clone();
        }
        assert_eq!(hir::validate(&hostile).unwrap_err().code, "SPX-H006");
    }
}

/// The same checked fold with its initial accumulator in either position.
fn seeded_reader(seed_first: bool, dependency: bool) -> String {
    let (params, left, right) = if seed_first {
        (
            "seed: i64, view: borrow Slice<u8>",
            "sum(seed, left)",
            "sum(seed, right)",
        )
    } else {
        (
            "view: borrow Slice<u8>, seed: i64",
            "sum(left, seed)",
            "sum(right, seed)",
        )
    };
    let seed = if dependency {
        "let seed = add(1, 2); "
    } else {
        ""
    };
    let setup = if dependency {
        ""
    } else {
        "let seed = 3;\n    "
    };
    SOURCE
        .replace(
            "view: borrow Slice<u8>) -> i64\n{\n    let mut index",
            &format!("{params}) -> i64\n{{\n    let mut index"),
        )
        .replace("let mut total = 0;", "let mut total = seed;")
        .replace(
            "tasks { let a = sum(left); let b = sum(right);",
            &format!("{setup}tasks {{ {seed}let a = {left}; let b = {right};"),
        )
        .replace("if total == 42 && count == 42 { 42 } else { 0 }", "total")
}

fn seeded_dispatches(source: &str) -> usize {
    let program = parse(source, "seeded-reader.spx").unwrap();
    semaprax::codegen::emit_c(&program)
        .unwrap()
        .matches("spx_status = spx_task_dispatch(")
        .count()
}

#[test]
fn seeded_byte_readers_match_across_backends_in_either_position() {
    for seed_first in [false, true] {
        for dependency in [false, true] {
            let source = seeded_reader(seed_first, dependency);
            assert!(source.contains("let mut total = seed;"));
            assert_eq!(seeded_dispatches(&source), 1);
            super::default_prints(&source, 48, "");
        }
    }
}

#[test]
fn seeded_reader_unchecked_shapes_remain_serial() {
    for seed_first in [false, true] {
        let source = seeded_reader(seed_first, false);
        let computed = source.replace("let mut total = seed;", "let mut total = seed + 0;");
        assert_ne!(computed, source);
        assert_eq!(seeded_dispatches(&computed), 0);
        super::default_prints(&computed, 48, "");

        let stride = source.replace("index = index + 1usize", "index = index + 2usize");
        assert_ne!(stride, source);
        assert_eq!(seeded_dispatches(&stride), 0);
        super::default_prints(&stride, 26, "");

        let extra = source
            .replace("fn sum(", "fn sum(extra: i64, ")
            .replace("sum(seed, left)", "sum(0, seed, left)")
            .replace("sum(seed, right)", "sum(0, seed, right)")
            .replace("sum(left, seed)", "sum(0, left, seed)")
            .replace("sum(right, seed)", "sum(0, right, seed)");
        assert_ne!(extra, source);
        assert_eq!(seeded_dispatches(&extra), 0);
        super::default_prints(&extra, 48, "");
    }
}

fn multiple_views() -> String {
    r#"module multi_view;
@id("multi.add") fn add(a: i64, b: i64) -> i64 { a + b }
@id("multi.read") fn read(left: borrow Slice<u8>, bias: i64, right: borrow Slice<u8>) -> i64 {
    i64_from_usize(byte_len(left)) + i64_from_usize(byte_len(right)) + bias
}
@id("multi.size") fn size(value: own Bytes) -> i64 { i64_from_usize(byte_len(bytes_as_slice(value))) }
@id("multi.run") fn run(first: own Bytes, second: own Bytes, other: own Bytes) -> i64 {
    let left = bytes_as_slice(second);
    let whole = bytes_as_slice(first);
    let right = byte_range(whole, 1usize, 4usize);
    tasks { let seed = add(1, 2); let a = read(left, seed, right); let b = size(other); let result = add(a, b); join result }
}
@id("multi.main") fn main() -> i64 { run(bytes_zeroed(4usize), bytes_zeroed(2usize), bytes_zeroed(1usize)) }
"#.to_owned()
}

#[test]
fn multiple_task_views_round_trip_and_replay_all_captures() {
    for (source, expected) in [
        (multiple_views(), 9),
        (
            multiple_views().replace("read(left, seed, right)", "read(right, seed, right)"),
            10,
        ),
        (
            multiple_views().replace("read(left, seed, right)", "read(whole, seed, right)"),
            11,
        ),
    ] {
        let ast = parse(&source, "multi-view.spx").unwrap();
        let canonical = format::canonical(&ast);
        let ast = parse(&canonical, "multi-view.spx").unwrap();
        assert_eq!(format::canonical(&ast), canonical);
        hir::validate(&hir::resolve(&ast).unwrap()).unwrap();
        let document = graph::to_json(&ast).unwrap();
        graph::verify_json(&ast, &document).unwrap();
        let g: Value = serde_json::from_str(&document).unwrap();
        let node = g["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["id"] == "multi.run")
            .unwrap();
        let scope = &node["task_scopes"][0];
        let tasks = scope["tasks"].as_array().unwrap();
        let reader = &tasks[1];
        assert!(reader.get("capture").is_none());
        let captures = reader["captures"].as_array().unwrap();
        assert_eq!(captures.len(), 2);
        assert!(
            captures[0]["span"][1].as_u64().unwrap() < captures[1]["span"][0].as_u64().unwrap()
        );
        assert_eq!(
            captures[0]["source"] == captures[1]["source"],
            expected == 10
        );
        for (capture, argument) in captures.iter().zip([0, 2]) {
            assert_eq!(capture["mode"], "borrow");
            assert_eq!(capture["argument"], argument);
            assert!(capture["source"].is_string());
            assert_eq!(capture["borrow_end"]["expression"], reader["call"]);
            assert_eq!(capture["borrow_end"]["phase"], "after");
        }
        assert_eq!(reader["dependencies"][0]["task"], tasks[0]["id"]);
        assert_eq!(reader["dependencies"][0]["argument"], 1);
        let options = graph::AgentContextV2Options::new(
            0,
            65536,
            1,
            [graph::AgentContextFilter::Effects],
            graph::AgentContextDirection::Forward,
        )
        .unwrap();
        let context: Value = serde_json::from_str(
            &graph::agent_context_v2_json(&ast, "multi.run", &options)
                .unwrap()
                .unwrap(),
        )
        .unwrap();
        assert_eq!(context["facts"][0]["task_scopes"][0], *scope);
        let small = graph::AgentContextV2Options::new(
            0,
            2048,
            1,
            [graph::AgentContextFilter::Effects],
            graph::AgentContextDirection::Forward,
        )
        .unwrap();
        let short: Value = serde_json::from_str(
            &graph::agent_context_v2_json(&ast, "multi.run", &small)
                .unwrap()
                .unwrap(),
        )
        .unwrap();
        assert_eq!(short["truncation"]["truncated"], true);
        assert!(short["facts"].as_array().unwrap().is_empty());
        super::default_prints(&canonical, expected, "");
    }
    let failure = multiple_views().replace("+ bias\n}", "/ (bias - 3)\n}");
    super::default_fails(&failure, super::ARITHMETIC, "semaprax.arithmetic.v1 4");
}

#[test]
fn second_task_view_conflicts_with_owner_in_either_order() {
    for reader_first in [true, false] {
        let source = multiple_views().replace("size(other)", "size(first)");
        let source = if reader_first {
            source
        } else {
            source.replace(
                "let a = read(left, seed, right); let b = size(first);",
                "let b = size(first); let a = read(left, seed, right);",
            )
        };
        let errors = hir::resolve(&parse(&source, "multi-view-conflict.spx").unwrap()).unwrap_err();
        let error = errors
            .iter()
            .find(|e| e.code == "SPX-T399")
            .unwrap_or_else(|| panic!("{errors:?}"));
        let reader = source.find("read(left, seed, right)").unwrap() + "read(left, seed, ".len();
        let owner = source.find("size(first)").unwrap() + "size(".len();
        let (first, second) = if reader_first {
            (reader, owner)
        } else {
            (owner, reader)
        };
        assert_eq!(error.span.unwrap().start, second);
        assert_eq!(error.shown_related().next().unwrap().span.start, first);
    }
}

#[test]
fn forged_second_task_view_root_is_rejected_by_hir() {
    use hir::{ResolvedExprKind as E, ResolvedStatement as S};
    let mut program = hir::resolve(&parse(&multiple_views(), "multi-view.spx").unwrap()).unwrap();
    let f = program
        .functions
        .iter_mut()
        .find(|f| f.id.as_str() == "multi.run")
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
    let E::Place(place) = &mut args[2].kind else {
        panic!()
    };
    place.root = f.params[2].id.clone();
    assert_eq!(hir::validate(&program).unwrap_err().code, "SPX-H006");
}
