//! One task may move several disjoint owners at a single call commit (#4146).
use super::super::owned_record_outcomes::agrees;
use semaprax::{codegen, format, graph, hir, parse};
use serde_json::{json, Value};

const ROWS: &str =
    "let a = pack(packet.left.payload, 1, packet.right);\n    let b = consume(packet.trailing);";

/// `audit.parts` moves a leaf and a sibling subtree in one call. In
/// `audit.failure` the callee fails after it owns both. In `audit.early` an
/// earlier task fails, so the caller still owns everything.
fn source() -> String {
    let (shared, _) = include_str!("../../../scripts/verification_audit/ownership/flat_helper.spx")
        .split_once("@id(\"audit.settle\")")
        .unwrap();
    format!(
        r#"{shared}
@id("audit.pack") fn pack(head: own Bytes, n: i64, rest: own Leaf) -> i64 {{ consume(head) + n + rest.marker }}
@id("audit.pair") fn pair(head: own Bytes, tail: own Bytes) -> i64 {{ consume(head) * 10 + consume(tail) }}
@id("audit.broken") fn broken(head: own Bytes, n: i64, rest: own Leaf) -> i64 {{ n / (rest.marker - 2) }}
@id("audit.both") fn both(packet: own Envelope, leaf: own Leaf) -> i64 {{ packet.left.marker + leaf.marker }}
@id("audit.divide") fn divide(a: i64, b: i64) -> i64 {{ a / b }}
@id("audit.zeros") fn zeros() -> Bytes {{
    let data = [0u8, 0u8];
    bytes_copy(array_as_slice(data))
}}
@id("audit.add") fn add(a: i64, b: i64) -> i64 {{ a + b }}
@id("audit.parts") fn parts(packet: own Envelope) -> i64 {{
    tasks {{ {ROWS} let c = add(a, b); join c }}
}}
@id("audit.buffers") fn buffers(first: own Bytes, second: own Bytes) -> i64 {{
    tasks {{ let a = pair(first, second); let b = add(a, 1); join b }}
}}
@id("audit.failure") fn failure() -> i64 {{
    let packet = make();
    tasks {{ let a = broken(packet.left.payload, 1, packet.right); let b = consume(packet.trailing); let c = add(a, b); join c }}
}}
@id("audit.early") fn early(packet: own Envelope, zero: i64) -> i64 {{
    tasks {{ let a = divide(1, zero); let b = pack(packet.left.payload, a, packet.right); join b }}
}}
@id("app.main") fn main() -> i64 {{ parts(make()) + buffers(zeros(), zeros()) }}
"#
    )
}

/// The graph profile of `source` admits a borrowed parameter only beside a
/// projected reader task, so the reader is added where a test needs it.
const PEEK: &str = "\n@id(\"audit.peek\") fn peek(view: borrow Slice<u8>) -> i64 { i64_from_usize(byte_len(view)) }\n";

fn scope(ast: &semaprax::ast::Program, id: &str) -> Value {
    let document = graph::to_json(ast).unwrap();
    graph::verify_json(ast, &document).unwrap();
    let g: Value = serde_json::from_str(&document).unwrap();
    let node = g["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["id"] == id)
        .unwrap();
    let options = graph::AgentContextV2Options::new(
        0,
        65536,
        1,
        [graph::AgentContextFilter::Effects],
        graph::AgentContextDirection::Forward,
    )
    .unwrap();
    let context = graph::agent_context_v2_json(ast, id, &options)
        .unwrap()
        .unwrap();
    let context: Value = serde_json::from_str(&context).unwrap();
    assert_eq!(context["facts"][0]["task_scopes"], node["task_scopes"]);
    node["task_scopes"][0].clone()
}

#[test]
fn several_owners_commit_together_on_every_backend() {
    let canonical = format::canonical(&parse(&source(), "owners.spx").unwrap());
    let ast = parse(&canonical, "owners.spx").unwrap();
    assert_eq!(format::canonical(&ast), canonical);
    hir::validate(&hir::resolve(&ast).unwrap()).unwrap();
    assert!(!codegen::emit_c(&ast)
        .unwrap()
        .contains("spx_status = spx_task_dispatch("));
    // parts: (7 + 1 + 2) + 5. buffers: (5 * 10 + 5) + 1. The probe also checks
    // that the callee failure releases each transferred owner exactly once.
    agrees(&canonical, "audit", 15 + 56);
    let (prefix, _) = canonical.split_once("fn main()").unwrap();
    for call in ["failure()", "early(make(), 0)"] {
        super::default_fails(
            &format!("{prefix}fn main() -> i64 {{ {call} }}\n"),
            super::ARITHMETIC,
            "semaprax.arithmetic.v1 4",
        );
    }
}

#[test]
fn early_failure_leaves_every_staged_owner_with_the_caller() {
    // The allocation probe of `agrees` runs the function named `failure`.
    let source = source()
        .replace("fn failure() -> i64", "fn late_failure() -> i64")
        .replace("@id(\"audit.failure\")", "@id(\"audit.late_failure\")")
        + "\n@id(\"audit.failure\") fn failure() -> i64 { early(make(), 0) }\n";
    agrees(&source, "audit", 15 + 56);
}

#[test]
fn graph_lists_each_owner_with_its_path_and_commit_parameter() {
    let ast = parse(&source(), "owners.spx").unwrap();
    let parts = scope(&ast, "audit.parts");
    let task = &parts["tasks"][0];
    assert!(task.get("capture").is_none());
    let captures = task["captures"].as_array().unwrap();
    assert_eq!(captures.len(), 2);
    assert_eq!(captures[0]["source"], captures[1]["source"]);
    assert_eq!(
        captures[0]["projections"],
        json!(["audit.envelope.left", "audit.leaf.payload"])
    );
    assert_eq!(captures[1]["projections"], json!(["audit.envelope.right"]));
    for (capture, argument) in captures.iter().zip([0, 2]) {
        assert_eq!(capture["mode"], "own");
        assert_eq!(capture["argument"], argument);
        assert_eq!(capture["commit"]["call"], task["call"]);
        assert_eq!(capture["commit"]["parameter_index"], argument);
        assert_eq!(capture["cleanup_order"]["function"], "audit.pack");
    }
    // A single owner keeps the scalar `capture` form.
    assert_eq!(parts["tasks"][1]["capture"]["mode"], "own");
    let buffers = scope(&ast, "audit.buffers");
    let captures = buffers["tasks"][0]["captures"].as_array().unwrap();
    assert_eq!(captures.len(), 2);
    assert_ne!(captures[0]["source"], captures[1]["source"]);
}

/// Replace the two rows of `audit.parts` and require `SPX-T399` from the
/// argument `first` to the argument `second`, each located by its call text.
fn conflict(rows: &str, first: (&str, &str), second: (&str, &str)) {
    let source = source().replace(ROWS, rows);
    let errors = hir::resolve(&parse(&source, "overlap.spx").unwrap()).unwrap_err();
    let error = errors
        .iter()
        .find(|e| e.code == "SPX-T399")
        .unwrap_or_else(|| panic!("{rows}: {errors:?}"));
    let base = source.find(rows).unwrap();
    let at = |(call, argument): (&str, &str)| {
        let call_start = base + rows.find(call).unwrap();
        call_start + call.rfind(argument).unwrap()
    };
    let related = error.shown_related().next().expect("earlier capture");
    assert_eq!(related.span.start, at(first), "{rows}: {error:?}");
    assert_eq!(error.span.unwrap().start, at(second), "{rows}: {error:?}");
    assert!(errors.iter().all(|e| e.code != "SPX-T398"), "{errors:?}");
}

#[test]
fn overlapping_owners_in_one_call_or_two_name_both_sites() {
    let tail = "let b = add(a, 1);";
    for (call, first, second) in [
        // The same leaf twice, a parent before its child and the reverse.
        (
            "pair(packet.left.payload, packet.left.payload)",
            "pair(packet.left.payload",
            "pair(packet.left.payload, packet.left.payload",
        ),
        (
            "both(packet, packet.left)",
            "both(packet",
            "both(packet, packet.left",
        ),
        (
            "pack(packet.left.payload, 1, packet.left)",
            "pack(packet.left.payload",
            "pack(packet.left.payload, 1, packet.left",
        ),
    ] {
        let last = |text: &str| text.rsplit(['(', ' ']).next().unwrap().to_owned();
        conflict(
            &format!("let a = {call}; {tail}"),
            (first, &last(first)),
            (second, &last(second)),
        );
    }
    // The second owner of one task conflicts with a sibling in either order.
    let pack = "pack(packet.left.payload, 1, packet.right";
    let consume = "consume(packet.right.payload";
    conflict(
        &format!("let a = {pack});\n    let b = {consume});"),
        (pack, "packet.right"),
        (consume, "packet.right.payload"),
    );
    conflict(
        &format!("let a = {consume});\n    let b = {pack});"),
        (consume, "packet.right.payload"),
        (pack, "packet.right"),
    );
}

#[test]
fn readers_must_be_separate_from_every_owner_of_a_task() {
    let rows = |field: &str| {
        format!(
            "let a = peek(view);\n    let b = pair(packet.left.payload, packet.{field}.payload);"
        )
    };
    let bound = |rows: &str| {
        source().replace(
            &format!("    tasks {{ {ROWS}"),
            &format!("    let view = bytes_as_slice(packet.right.payload);\n    tasks {{ {rows}"),
        ) + PEEK
    };
    let overlap = bound(&rows("right"));
    let errors = hir::resolve(&parse(&overlap, "reader.spx").unwrap()).unwrap_err();
    let error = errors
        .iter()
        .find(|e| e.code == "SPX-T399")
        .unwrap_or_else(|| panic!("{errors:?}"));
    let call = "pair(packet.left.payload, ";
    assert_eq!(
        error.span.unwrap().start,
        overlap.find(call).unwrap() + call.len()
    );
    assert_eq!(
        error.shown_related().next().unwrap().span.start,
        overlap.find("peek(view);").unwrap() + "peek(".len()
    );

    // The view's sibling leaf and the trailing buffer are both separate.
    let separate = bound(&rows("right").replace("packet.right.payload", "packet.trailing"));
    let ast = parse(&separate, "reader.spx").unwrap();
    hir::validate(&hir::resolve(&ast).unwrap()).unwrap();
    let document = graph::to_json(&ast).unwrap();
    graph::verify_json(&ast, &document).unwrap();
    let g: Value = serde_json::from_str(&document).unwrap();
    assert_eq!(g["schema"], "semaprax.graph.v92");
    // parts: 2 + (7 * 10 + 5).
    super::default_prints(&separate, 77 + 56, "");
}

#[test]
fn moved_owners_stay_moved_and_one_call_cannot_also_borrow() {
    for again in ["packet.left.payload", "packet.right.payload"] {
        let source = source().replace(
            &format!("tasks {{ {ROWS} let c = add(a, b); join c }}"),
            &format!("let n = tasks {{ {ROWS} let c = add(a, b); join c }}; n + consume({again})"),
        );
        let errors = hir::resolve(&parse(&source, "reuse.spx").unwrap()).unwrap_err();
        assert!(
            errors.iter().any(|e| e.code.starts_with("SPX-O")),
            "{errors:?}"
        );
        assert!(errors.iter().all(|e| e.code != "SPX-T399"), "{errors:?}");
    }
    let mixed = source()
        + PEEK
        + r#"
@id("audit.blend") fn blend(head: own Bytes, view: borrow Slice<u8>) -> i64 { consume(head) + peek(view) }
@id("audit.blended") fn blended(first: own Bytes, second: own Bytes) -> i64 {
    let view = bytes_as_slice(second);
    tasks { let a = blend(first, view); let b = add(a, 1); join b }
}
"#;
    let errors = hir::resolve(&parse(&mixed, "blend.spx").unwrap()).unwrap_err();
    assert!(errors.iter().any(|e| e.code == "SPX-T398"), "{errors:?}");
}

#[test]
fn forged_second_owner_of_one_call_is_refused() {
    use hir::{ResolvedExprKind as E, ResolvedStatement as S};
    let mut program = hir::resolve(&parse(&source(), "owners.spx").unwrap()).unwrap();
    hir::validate(&program).unwrap();
    let f = program
        .functions
        .iter_mut()
        .find(|f| f.id.as_str() == "audit.buffers")
        .unwrap();
    let first = f.params[0].id.clone();
    let E::Block { tail, .. } = &mut f.body.kind else {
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
    let E::Place(place) = &mut args[1].kind else {
        panic!()
    };
    place.root = first;
    assert_eq!(hir::validate(&program).unwrap_err().code, "SPX-H006");
}
