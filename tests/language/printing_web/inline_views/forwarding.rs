//! A facade inherits its terminal helper's selection and bounds (#4191).
use super::*;
use serde_json::json;

const HELPERS: &str = r#"
@id("inline.outer")
fn view_outer(a: borrow Slice<u8>, b: borrow Slice<u8>) -> Slice<u8> {
    view_swap(b, a)
}
@id("inline.swap")
fn view_swap(x: borrow Slice<u8>, y: borrow Slice<u8>) -> Slice<u8> {
    view_tail(y, x)
}
@id("inline.repeat")
fn view_repeat(z: borrow Slice<u8>) -> Slice<u8> {
    view_outer(z, z)
}
@id("inline.tail")
fn view_tail(first: borrow Slice<u8>, last: borrow Slice<u8>) -> Slice<u8> {
    byte_range(last, 1usize, 3usize)
}"#;
const CALL: &str = "let part = view_outer(left_view, right_view);";

#[test]
fn forward_declarations_compose_once_in_the_authored_graph_and_on_each_engine() {
    let source = program(
        HELPERS,
        "",
        r#"
    let part = view_outer(left_view, right_view);
    let other = view_swap(left_view, right_view);
    let repeated = view_repeat(right_view);
    let seen = code(other);
    let moved = take(left);
    let total = code(part) * 10000 + seen * 100 + code(repeated);
    if byte_len(part) == 2usize { total + moved } else { 0 }
"#,
    );
    let path = Path::new("forwarding.spx");
    let checked = semaprax::check(&source, path).unwrap();
    let canonical = format::canonical(&checked);
    for tail in ["view_swap(b, a)", "view_tail(y, x)", "view_outer(z, z)"] {
        assert!(canonical.contains(tail), "{canonical}");
    }
    let round_trip = semaprax::check(&canonical, path).unwrap();
    assert_eq!(format::canonical(&round_trip), canonical);
    let graph: Value = serde_json::from_str(&graph::to_json(&checked).unwrap()).unwrap();
    let reformatted: Value = serde_json::from_str(&graph::to_json(&round_trip).unwrap()).unwrap();
    let views = &graph["inline_views"];
    assert_eq!(reformatted["inline_views"], *views);
    let expansion = expand(&source, path).unwrap();
    let report: Value = serde_json::from_str(&expansion.report).unwrap();
    assert_eq!(report["schema"], "semaprax.inline-views.v1");
    assert_eq!(report["views"], views["views"]);
    assert_eq!(views["views"].as_array().unwrap().len(), 4);
    for (name, arity, input) in [
        ("outer", 2, 1),
        ("swap", 2, 0),
        ("repeat", 1, 0),
        ("tail", 2, 1),
    ] {
        let expected = json!({
            "id": format!("inline.{name}"), "name": format!("view_{name}"),
            "arity": arity, "input": input, "range": [1, 3]
        });
        assert!(
            views["views"].as_array().unwrap().contains(&expected),
            "{views}"
        );
    }
    let calls = views["calls"].as_array().unwrap();
    assert_eq!(calls.len(), 3);
    assert_eq!(calls[0]["helper"], "inline.outer");
    assert_eq!(calls[0]["arguments"], json!(["left_view", "right_view"]));
    assert_eq!(calls[0]["argument"], "right_view");
    assert_eq!(calls[0]["input"], 1);
    assert_eq!(calls[0]["root"], calls[2]["root"]);
    assert_ne!(calls[0]["root"], calls[1]["root"]);
    for call in calls {
        assert_eq!(call["range_steps"], 1);
    }
    super::super::default_prints(&source, 892_389, "");
}

#[test]
fn invalid_delegation_is_refused_before_erasure_even_in_an_unused_helper() {
    let source = program(HELPERS, "", &format!("{CALL} code(part)"));
    semaprax::check(&source, "forwarding.spx").unwrap();
    for (from, to) in [
        ("view_swap(b, a)", "view_outer(a, b)"),
        ("view_tail(y, x)", "view_outer(y, x)"),
        ("view_swap(b, a)", "view_unknown(b, a)"),
        ("view_swap(b, a)", "view_swap(b, unknown)"),
        ("view_swap(b, a)", "view_swap(b)"),
        ("view_swap(b, a)", "view_swap<i64>(b, a)"),
        (
            "view_swap(b, a)",
            "view_swap(b, byte_range(a, 0usize, 1usize))",
        ),
        ("view_swap(b, a)", "let a = b; view_swap(b, a)"),
        (
            "view_outer(a: borrow Slice<u8>, b: borrow Slice<u8>) -> Slice<u8> {\n    view_swap(b, a)",
            "view_outer(view_swap: borrow Slice<u8>, b: borrow Slice<u8>) -> Slice<u8> {\n    view_swap(b, view_swap)",
        ),
        ("view_outer(z, z)", "view_repeat(z)"),
        ("fn view_repeat(", "fn view_repeat<T>("),
        (
            "view_outer(z, z)",
            "let raw = [1u8, 2u8]; let local = array_as_slice(raw); view_outer(z, local)",
        ),
    ] {
        let invalid = edited(&source, from, to);
        assert_eq!(refused(&invalid), ["SPX-Y107"], "{to}");
    }
}

#[test]
fn forwarding_requires_both_live_inputs_and_preserves_the_selected_loan() {
    for body in [
        format!("let moved = take(left);\n{CALL}\nmoved + code(part)"),
        format!("{CALL}\nlet moved = take(right);\nmoved + code(part)"),
    ] {
        let source = program(HELPERS, "", &body);
        let Err(errors) = semaprax::check(&source, "forwarding.spx") else {
            panic!("accepted a stale loan in {source}");
        };
        assert!(errors.iter().any(|e| e.code == "SPX-T265"), "{errors:?}");
    }
}
