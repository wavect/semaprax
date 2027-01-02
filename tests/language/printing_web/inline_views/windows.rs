//! Named dynamic bounds in a direct returned-view helper (#4221).
use super::*;
use serde_json::json;

// A packet parser can bind offsets before asking for the payload window.
const WINDOW: &str = r#"@id("inline.window")
fn view_window(input: borrow Slice<u8>, start: usize, end: usize) -> Slice<u8> {
    byte_range(input, start, end)
}"#;
const CALL: &str = "let part = view_window(right_view, start, end);";

fn window(start: usize, end: usize) -> String {
    program(
        WINDOW,
        "",
        &format!(
            "let start = {start}usize; let end = {end}usize; {CALL} i64_from_usize(byte_len(part))"
        ),
    )
}

#[test]
fn named_window_round_trips_and_projects_parameter_indices() {
    let source = program(WINDOW, "", &format!(
        "let start = 1usize; let end = 3usize; {CALL} let seen = code(part); let moved = take(right); seen + moved"
    ));
    let path = Path::new("windows.spx");
    let checked = semaprax::check(&source, path).unwrap();
    let canonical = format::canonical(&checked);
    assert!(canonical.contains("byte_range(input, start, end)"));
    let again = semaprax::check(&canonical, path).unwrap();
    assert_eq!(format::canonical(&again), canonical);
    let graph: Value = serde_json::from_str(&graph::to_json(&checked).unwrap()).unwrap();
    let other: Value = serde_json::from_str(&graph::to_json(&again).unwrap()).unwrap();
    assert_eq!(graph["inline_views"], other["inline_views"]);
    assert!(graph["inline_views"]["views"]
        .as_array()
        .unwrap()
        .contains(&json!({
            "id": "inline.window", "name": "view_window", "arity": 3, "input": 0,
            "range": [{"parameter": 1}, {"parameter": 2}]
        })));
    let report: Value = serde_json::from_str(&expand(&source, path).unwrap().report).unwrap();
    assert_eq!(report["views"], graph["inline_views"]["views"]);
    super::super::default_prints(&source, 89, "");
}

#[test]
fn window_bounds_and_repeated_actual_are_consistent_on_all_engines() {
    for (lo, hi, value) in [(0, 3, 3), (1, 3, 2), (3, 3, 0)] {
        super::super::default_prints(&window(lo, hi), value, "");
    }
    let repeated = program(WINDOW, "", "let point = 2usize; let part = view_window(right_view, point, point); i64_from_usize(byte_len(part))");
    super::super::default_prints(&repeated, 0, "");
    for (lo, hi, code) in [(2, 1, 1), (0, 4, 2)] {
        let source = window(lo, hi);
        semaprax::check(&source, "windows.spx").unwrap();
        super::super::default_fails(
            &source,
            [
                &format!("semaprax.byte-range.v1/{code}"),
                "semaprax.byte-range.v1",
            ],
            &format!("semaprax.byte-range.v1 {code}"),
        );
    }
}

#[test]
fn scalar_parameters_and_arbitrary_helper_names_work() {
    let helper = WINDOW
        .replace("input", "slice")
        .replace("start", "lower")
        .replace("end", "upper");
    let caller = r#"@id("inline.select")
fn select(source: borrow Slice<u8>, lo: usize, hi: usize) -> i64 {
    let part = view_window(source, lo, hi);
    i64_from_usize(byte_len(part))
}"#;
    let source = program(
        &helper,
        caller,
        "let lo = 1usize; let hi = 3usize; select(right_view, lo, hi)",
    );
    super::super::default_prints(&source, 2, "");
}

#[test]
fn the_selected_owner_stays_borrowed_until_the_last_window_use() {
    let prefix = format!("let start = 0usize; let end = 2usize; {CALL}");
    let good = program(
        WINDOW,
        "",
        &format!("{prefix} let seen = code(part); let moved = take(right); seen + moved"),
    );
    semaprax::check(&good, "windows.spx").unwrap();
    let bad = program(
        WINDOW,
        "",
        &format!("{prefix} let moved = take(right); code(part) + moved"),
    );
    let errors = refused(&bad);
    assert!(errors.contains(&"SPX-T265"), "{errors:?}");
}

#[test]
fn only_the_exact_three_parameter_body_is_admitted() {
    let source = window(0, 2);
    for (from, to) in [
        (
            "byte_range(input, start, end)",
            "byte_range(input, end, start)",
        ),
        (
            "byte_range(input, start, end)",
            "byte_range(input, start, start)",
        ),
        (
            "byte_range(input, start, end)",
            "byte_range(input, 0usize, end)",
        ),
        (
            "byte_range(input, start, end)",
            "byte_range(input, start, 2usize)",
        ),
        ("start: usize", "start: i64"),
        ("input: borrow Slice<u8>", "input: borrow str"),
        ("end: usize", "start: usize"),
    ] {
        let invalid = edited(&source, from, to);
        assert_eq!(refused(&invalid), ["SPX-Y107"], "{to}");
    }
    let forwarded_into =
        "@id(\"inline.identity\") fn view_identity(v: borrow Slice<u8>) -> Slice<u8> { v }";
    let dynamic = WINDOW.replace(
        "byte_range(input, start, end)",
        "byte_range(view_identity(input), start, end)",
    );
    assert_eq!(
        refused(&program(
            &dynamic,
            forwarded_into,
            "let a = 0usize; let b = 2usize; let part = view_window(right_view, a, b); code(part)"
        )),
        ["SPX-Y107"]
    );
}

#[test]
fn actuals_must_be_named_in_all_three_positions() {
    let source = window(0, 2);
    for args in [
        "byte_range(right_view, 0usize, 2usize), start, end",
        "right_view, 0usize, end",
        "right_view, start, 2usize",
        "right_view, start + 0usize, end",
    ] {
        let invalid = edited(&source, "right_view, start, end", args);
        assert_eq!(refused(&invalid), ["SPX-Y108"], "{args}");
    }
}

const FORWARD: &str = r#"@id("inline.forward")
fn view_forward(v: borrow Slice<u8>, a: usize, b: usize) -> Slice<u8> {
    view_window(v, a, b)
}
@id("inline.facade")
fn view_facade(data: borrow Slice<u8>, lo: usize, hi: usize) -> Slice<u8> {
    view_forward(data, lo, hi)
}"#;

fn forwarded(lo: usize, hi: usize, tail: &str) -> String {
    program(
        WINDOW,
        FORWARD,
        &format!(
        "let lo = {lo}usize; let hi = {hi}usize; let part = view_facade(right_view, lo, hi); {tail}"
    ),
    )
}

#[test]
fn exact_window_forwarding_preserves_projection_and_execution() {
    let source = forwarded(
        1,
        3,
        "let seen = code(part); let moved = take(right); seen + moved",
    );
    let path = Path::new("window-forward.spx");
    let checked = semaprax::check(&source, path).unwrap();
    let canonical = format::canonical(&checked);
    let round_trip = semaprax::check(&canonical, path).unwrap();
    assert_eq!(format::canonical(&round_trip), canonical);
    let graph: Value = serde_json::from_str(&graph::to_json(&checked).unwrap()).unwrap();
    let again: Value = serde_json::from_str(&graph::to_json(&round_trip).unwrap()).unwrap();
    assert_eq!(graph["inline_views"], again["inline_views"]);
    let views = graph["inline_views"]["views"].as_array().unwrap();
    for (id, name) in [
        ("inline.window", "view_window"),
        ("inline.forward", "view_forward"),
        ("inline.facade", "view_facade"),
    ] {
        assert!(
            views.contains(&json!({"id":id, "name":name, "arity":3, "input":0,
            "range":[{"parameter":1},{"parameter":2}]})),
            "{views:?}"
        );
    }
    let calls = graph["inline_views"]["calls"].as_array().unwrap();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0]["helper"], "inline.facade");
    assert_eq!(calls[0]["argument"], "right_view");
    assert_eq!(calls[0]["input"], 0);
    assert_eq!(calls[0]["range_steps"], 1);
    let report: Value = serde_json::from_str(&expand(&source, path).unwrap().report).unwrap();
    assert_eq!(report["views"], graph["inline_views"]["views"]);
    super::super::default_prints(&source, 89, "");

    let repeated = program(WINDOW, FORWARD, "let point = 2usize; let part = view_facade(right_view, point, point); i64_from_usize(byte_len(part))");
    super::super::default_prints(&repeated, 0, "");
    for (lo, hi, code) in [(2, 1, 1), (0, 4, 2)] {
        let source = forwarded(lo, hi, "i64_from_usize(byte_len(part))");
        semaprax::check(&source, path).unwrap();
        super::super::default_fails(
            &source,
            [
                &format!("semaprax.byte-range.v1/{code}"),
                "semaprax.byte-range.v1",
            ],
            &format!("semaprax.byte-range.v1 {code}"),
        );
    }
    let stale = forwarded(0, 2, "let moved = take(right); code(part) + moved");
    assert!(refused(&stale).contains(&"SPX-T265"));
}

#[test]
fn malformed_and_cyclic_window_forwarding_stays_closed() {
    let source = forwarded(0, 2, "code(part)");
    for replacement in [
        "view_window(v, b, a)",
        "view_window(v, a, a)",
        "view_window(v, a)",
        "view_window(v, a, b, a)",
        "view_window(v, a + 0usize, b)",
        "view_window(byte_range(v, 0usize, 1usize), a, b)",
        "view_window(v, a, missing)",
        "view_forward(v, a, b)",
    ] {
        let invalid = edited(&source, "view_window(v, a, b)", replacement);
        assert_eq!(refused(&invalid), ["SPX-Y107"], "{replacement}");
    }
    for (from, to) in [
        ("a: usize", "a: i64"),
        ("b: usize", "a: usize"),
        ("v: borrow Slice<u8>", "v: borrow str"),
    ] {
        let invalid = edited(&source, from, to);
        assert_eq!(refused(&invalid), ["SPX-Y107"], "{to}");
    }
    // Unused malformed wrappers are checked too.
    let bad = FORWARD.replace("view_window(v, a, b)", "view_window(v, b, a)");
    assert_eq!(
        refused(&program(
            WINDOW,
            &bad,
            "let a = 0usize; let b = 2usize; let part = view_window(right_view, a, b); code(part)"
        )),
        ["SPX-Y107"]
    );
}
