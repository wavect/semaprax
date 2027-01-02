//! Helpers that take two views and return a borrow of exactly one (#3987).
use super::{program, IDENTITY};
use semaprax::inline_views::expand;
use semaprax::{format, graph, parse};
use serde_json::{json, Value};
use std::path::Path;

const HEADER: &str = "@id(\"inline.header\") fn view_header(header: borrow Slice<u8>, payload: borrow Slice<u8>) -> Slice<u8> { header }";
const PAYLOAD_TAIL: &str = "@id(\"inline.payload_tail\") fn view_payload_tail(header: borrow Slice<u8>, payload: borrow Slice<u8>) -> Slice<u8> { byte_range(payload, 1usize, 3usize) }";
const PAYLOAD_FIRST: &str = "@id(\"inline.payload_first\") fn view_payload_first(header: borrow Slice<u8>, payload: borrow Slice<u8>) -> Slice<u8> { byte_range(payload, 0usize, 1usize) }";

/// Expands `source`, checks that the report describes the canonical core and
/// returns that core with the report.
fn expanded(source: &str) -> (String, Value) {
    let path = Path::new("inline-views.spx");
    let expansion = expand(source, path).unwrap_or_else(|errors| panic!("{errors:?}\n{source}"));
    let core = parse(&expansion.source, path).unwrap();
    assert_eq!(format::canonical(&core), expansion.source);
    for name in [
        "view_header",
        "view_payload_tail",
        "view_payload_first",
        "view_identity",
    ] {
        assert!(!expansion.source.contains(name), "{}", expansion.source);
    }
    let report: Value = serde_json::from_str(&expansion.report).unwrap();
    let graph: Value = serde_json::from_str(&graph::to_json(&core).unwrap()).unwrap();
    assert_eq!(report["graph"], graph);
    assert_eq!(expand(source, path).unwrap().report, expansion.report);
    (expansion.source, report)
}

/// The recorded call that initializes `binding`. Its span is the call
/// `callee(arguments)` and its argument is the one at the selected input.
fn call<'a>(
    source: &str,
    report: &'a Value,
    binding: &str,
    callee: &str,
    arguments: &[&str],
    input: usize,
) -> &'a Value {
    let mut calls = report["calls"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|call| call["binding"] == binding);
    let call = calls.next().unwrap_or_else(|| panic!("{binding}"));
    assert!(calls.next().is_none(), "{binding}");
    assert_eq!(call["arguments"], json!(arguments), "{binding}");
    assert_eq!(call["input"], json!(input), "{binding}");
    assert_eq!(call["argument"], arguments[input], "{binding}");
    let bound = |index: usize| call["span"][index].as_u64().unwrap() as usize;
    assert_eq!(
        &source[bound(0)..bound(1)],
        format!("{callee}({})", arguments.join(", ")),
        "{binding}"
    );
    call
}

#[test]
fn swapped_equal_length_owners_follow_the_selected_input() {
    let source = program(
        HEADER,
        PAYLOAD_TAIL,
        r#"
    let first = view_header(left_view, right_view);
    let second = view_payload_tail(left_view, right_view);
    let third = view_header(right_view, left_view);
    let fourth = view_payload_tail(right_view, left_view);
    code(first) * 1000000 + code(second) * 10000 + code(third) * 100 + code(fourth)
"#,
    );
    let (core, report) = expanded(&source);
    assert_eq!(
        report["views"],
        json!([
            {"id": "inline.header", "name": "view_header", "arity": 2, "input": 0, "range": null},
            {"id": "inline.payload_tail", "name": "view_payload_tail", "arity": 2, "input": 1, "range": [1, 3]},
        ])
    );
    assert_eq!(report["calls"].as_array().unwrap().len(), 4);
    let in_order = ["left_view", "right_view"];
    let swapped = ["right_view", "left_view"];
    let first = call(&source, &report, "first", "view_header", &in_order, 0);
    let second = call(
        &source,
        &report,
        "second",
        "view_payload_tail",
        &in_order,
        1,
    );
    let third = call(&source, &report, "third", "view_header", &swapped, 0);
    let fourth = call(&source, &report, "fourth", "view_payload_tail", &swapped, 1);
    assert_eq!(first["helper"], "inline.header");
    assert_eq!(second["helper"], "inline.payload_tail");
    assert_eq!(first["root"], fourth["root"]);
    assert_eq!(second["root"], third["root"]);
    assert_ne!(first["root"], second["root"]);
    assert_eq!(first["range_steps"], 0);
    assert_eq!(second["range_steps"], 1);
    super::super::default_prints(&core, 12_897_823, "");
}

#[test]
fn the_unselected_owner_may_move_before_the_last_read() {
    for (helper, input, unselected, selected) in [
        ("view_header", 0, "right", "left"),
        ("view_payload_tail", 1, "left", "right"),
    ] {
        let source = program(
            HEADER,
            PAYLOAD_TAIL,
            &format!(
                "    let part = {helper}(left_view, right_view);
    let moved = take({unselected});
    let seen = code(part);
    let released = take({selected});
    seen + moved + released"
            ),
        );
        let (_, report) = expanded(&source);
        call(
            &source,
            &report,
            "part",
            helper,
            &["left_view", "right_view"],
            input,
        );
    }
}

#[test]
fn repeated_and_nested_reborrows_keep_the_selected_root() {
    let source = program(
        &format!("{IDENTITY}\n{HEADER}"),
        &format!("{PAYLOAD_TAIL}\n{PAYLOAD_FIRST}"),
        r#"
    let whole = view_identity(right_view);
    let tail = view_payload_tail(left_view, whole);
    let again = view_header(tail, left_view);
    let inner = view_payload_first(left_view, again);
    let repeated = view_payload_tail(left_view, left_view);
    let seen = code(repeated);
    let moved = take(left);
    let total = digit(whole, 0usize) * 100000 + seen * 1000 + code(again) * 10 + digit(inner, 0usize) + digit(inner, 1usize);
    let released = take(right);
    total + moved + released
"#,
    );
    let (core, report) = expanded(&source);
    let whole = call(
        &source,
        &report,
        "whole",
        "view_identity",
        &["right_view"],
        0,
    );
    for (binding, callee, arguments, input, steps) in [
        ("tail", "view_payload_tail", ["left_view", "whole"], 1, 1),
        ("again", "view_header", ["tail", "left_view"], 0, 1),
        ("inner", "view_payload_first", ["left_view", "again"], 1, 2),
    ] {
        let nested = call(&source, &report, binding, callee, &arguments, input);
        assert_eq!(nested["root"], whole["root"], "{binding}");
        assert_eq!(nested["range_steps"], steps, "{binding}");
    }
    let repeated = call(
        &source,
        &report,
        "repeated",
        "view_payload_tail",
        &["left_view", "left_view"],
        1,
    );
    assert_ne!(repeated["root"], whole["root"]);
    assert_eq!(repeated["range_steps"], 1);
    // The one-byte view ends before the second byte of its parent: 8 - 1.
    super::super::default_prints(&core, 723_897, "");
}
