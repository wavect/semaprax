//! Returned-view helpers projected to checked core source (#3987).
#[path = "inline_views/forwarding.rs"]
mod forwarding;
#[path = "inline_views/ordinary.rs"]
mod ordinary;
#[path = "inline_views/ordinary_errors.rs"]
mod ordinary_errors;
#[path = "inline_views/ranges.rs"]
mod ranges;
#[path = "inline_views/record_errors.rs"]
mod record_errors;
#[path = "inline_views/records.rs"]
mod records;
#[path = "inline_views/suffix.rs"]
mod suffix;
#[path = "inline_views/two_input_errors.rs"]
mod two_input_errors;
#[path = "inline_views/two_inputs.rs"]
mod two_inputs;
#[path = "inline_views/windows.rs"]
mod windows;
use semaprax::inline_views::expand;
use semaprax::{format, graph, parse};
use serde_json::Value;
use std::path::Path;

const IDENTITY: &str =
    "@id(\"inline.identity\") fn view_identity(view: borrow Slice<u8>) -> Slice<u8> { view }";
const PREFIX: &str = "@id(\"inline.prefix\") fn view_prefix(view: borrow Slice<u8>) -> Slice<u8> { byte_range(view, 0usize, 2usize) }";

/// Two owners of equal length, so a view of the wrong one changes the value.
const BODY: &str = r#"
    let left_part = view_prefix(left_view);
    let before = code(left_part);
    let right_whole = view_identity(right_view);
    let right_part = view_prefix(right_whole);
    let between = code(right_part);
    let sized = byte_len(left_part) == 2usize && byte_len(right_part) == 2usize && digit(right_whole, 2usize) == 9;
    let total = before * 1000000 + between * 10000 + code(left_part) * 100 + code(right_part);
    let released = take(left) + take(right);
    if sized { total + released } else { 0 }
"#;
const VALUE: i64 = 12_781_278;

fn program(identity: &str, prefix: &str, body: &str) -> String {
    format!(
        r#"module test.inline_views;

{identity}
{prefix}
@id("inline.take") fn take(value: own Bytes) -> i64 {{ 0 }}
@id("inline.digit") fn digit(view: borrow Slice<u8>, index: usize) -> i64 {{
    match byte_get(view, index) {{ Option::Some {{ value: byte }} => i64_from_u8(byte), Option::None {{}} => -1, }}
}}
@id("inline.code") fn code(view: borrow Slice<u8>) -> i64 {{
    digit(view, 0usize) * 10 + digit(view, 1usize)
}}
@id("app.main") fn main() -> i64 {{
    let left_raw = [1u8, 2u8, 3u8];
    let right_raw = [7u8, 8u8, 9u8];
    let left = bytes_copy(array_as_slice(left_raw));
    let right = bytes_copy(array_as_slice(right_raw));
    let left_view = bytes_as_slice(left);
    let right_view = bytes_as_slice(right);
{body}
}}
"#
    )
}

/// The codes that refuse `source`, which is well-formed syntax.
fn refused(source: &str) -> Vec<&'static str> {
    let path = Path::new("inline-views.spx");
    if let Err(errors) = parse(source, path) {
        panic!("the case must reach admission: {errors:?}\n{source}");
    }
    let Err(errors) = expand(source, path) else {
        panic!("admitted:\n{source}");
    };
    assert!(!errors.is_empty(), "{source}");
    errors.iter().map(|error| error.code).collect()
}

/// One edit of an admitted program.
fn edited(source: &str, from: &str, to: &str) -> String {
    assert_eq!(source.matches(from).count(), 1, "{from}\n{source}");
    source.replace(from, to)
}

#[test]
fn two_live_views_keep_their_own_owner_on_every_engine() {
    let path = Path::new("inline-views.spx");
    let source = program(IDENTITY, PREFIX, BODY);
    let expansion = expand(&source, path).unwrap();
    let core = parse(&expansion.source, path).unwrap();
    assert_eq!(format::canonical(&core), expansion.source);
    assert!(
        !expansion.source.contains("view_prefix") && !expansion.source.contains("view_identity"),
        "{}",
        expansion.source
    );
    let report: Value = serde_json::from_str(&expansion.report).unwrap();
    assert_eq!(report["schema"], "semaprax.inline-views.v1");
    assert_eq!(report["calls"].as_array().unwrap().len(), 3);
    assert_ne!(report["calls"][0]["root"], report["calls"][2]["root"]);
    assert_eq!(report["calls"][1]["root"], report["calls"][2]["root"]);
    assert_eq!(report["calls"][2]["range_steps"], 1);
    for name in [
        "inline.identity",
        "inline.prefix",
        "left_part",
        "right_whole",
        "right_part",
    ] {
        assert!(expansion.report.contains(name), "{name}: {report}");
    }
    let expected: Value = serde_json::from_str(&graph::to_json(&core).unwrap()).unwrap();
    assert!(
        report
            .as_object()
            .unwrap()
            .values()
            .any(|value| *value == expected),
        "the report carries the graph of the core source: {report}"
    );
    assert_eq!(expand(&source, path).unwrap().report, expansion.report);
    super::default_prints(&expansion.source, VALUE, "");
}

#[test]
fn an_owner_cannot_move_while_only_the_projected_view_is_live() {
    for call in ["view_identity(left_view)", "view_prefix(left_view)"] {
        let body = |tail: &str| format!("    let part = {call};\n{tail}");
        let after = program(
            IDENTITY,
            PREFIX,
            &body("    let seen = code(part);\n    let moved = take(left);\n    seen + moved"),
        );
        expand(&after, Path::new("inline-views.spx")).unwrap();
        let before = program(
            IDENTITY,
            PREFIX,
            &body("    let moved = take(left);\n    let seen = code(part);\n    seen + moved"),
        );
        let codes = refused(&before);
        assert!(codes.contains(&"SPX-T265"), "{call}: {codes:?}");
    }
}

#[test]
fn helpers_outside_the_exact_shape_are_refused() {
    let source = program(IDENTITY, PREFIX, BODY);
    for (from, to) in [
        ("inline.identity", "semaprax.function-execution.v1:test"),
        // The result borrows a local, a computed range or a rebound name.
        (
            "{ byte_range(view, 0usize, 2usize) }",
            "{ let local = [1u8, 2u8]; array_as_slice(local) }",
        ),
        (
            "byte_range(view, 0usize, 2usize)",
            "byte_range(view, 0usize, byte_len(view) - 1usize)",
        ),
        (
            "-> Slice<u8> { view }",
            "-> Slice<u8> { let view = view; view }",
        ),
        // The signature names another carrier, result or number of inputs.
        (
            "view_identity(view: borrow Slice<u8>) -> Slice<u8>",
            "view_identity(view: borrow str) -> str",
        ),
        (
            "view_identity(view: borrow Slice<u8>) -> Slice<u8> { view }",
            "view_identity(view: borrow Slice<u8>) -> usize { byte_len(view) }",
        ),
        (
            "view_identity(view: borrow Slice<u8>)",
            "view_identity(view: borrow Slice<u8>, other: borrow Slice<u8>)",
        ),
        (
            "-> Slice<u8> { view }",
            "-> Slice<u8> requires true { view }",
        ),
        ("@id(\"inline.identity\") ", ""),
    ] {
        refused(&edited(&source, from, to));
    }
    // The length of the ranged parameter itself is a checked end (#4212).
    let suffix = edited(
        &source,
        "byte_range(view, 0usize, 2usize)",
        "byte_range(view, 0usize, byte_len(view))",
    );
    expand(&suffix, Path::new("inline-views.spx")).unwrap();

    assert_eq!(
        refused(&edited(&source, "inline.identity", "inline.prefix")),
        ["SPX-Y107"]
    );
    assert_eq!(
        refused(&edited(&source, "let left_part =", "let mut left_part =")),
        ["SPX-Y108"]
    );
    let generic = edited(&source, "fn view_identity(", "fn view_identity<T>(");
    refused(&edited(
        &generic,
        "view_identity(right_view)",
        "view_identity<i64>(right_view)",
    ));

    let header = "module test.inline_views;\n";
    let effectful = edited(
        &source,
        "-> Slice<u8> { view }",
        "-> Slice<u8> uses { clock.read } { view }",
    );
    refused(&edited(
        &effectful,
        header,
        &format!("{header}permit {{ clock.read }}\n"),
    ));
    refused(&edited(
        &source,
        header,
        &format!("{header}use function @id(\"other.size\") from test.other as size;\n"),
    ));
}

#[test]
fn view_calls_outside_an_admitted_immutable_let_are_refused() {
    for body in [
        "    let mut part = view_prefix(left_view);\n    code(part)",
        "    code(view_prefix(left_view))",
        "    let part = view_prefix(view_identity(left_view));\n    code(part)",
        "    let part = view_prefix(bytes_as_slice(left));\n    code(part)",
        "    let seen = { let part = view_prefix(left_view); code(part) };\n    seen",
        "    let part = view_prefix(left_view);\n    let part = view_prefix(right_view);\n    code(part)",
        // An alias of an owner is not a view: it must not become a move.
        "    let part = view_identity(left);\n    0",
        "    let part = view_prefix(left);\n    0",
    ] {
        refused(&program(IDENTITY, PREFIX, body));
    }
}

fn branch_windows(pick: bool, as_initializer: bool, right_end: usize) -> String {
    let helper = r#"@id("inline.window") fn view_window(input: borrow Slice<u8>, start: usize, end: usize) -> Slice<u8> {
    byte_range(input, start, end)
}"#;
    let choice = format!(
        r#"if {pick} {{
        let local = left_view;
        let start = 0usize;
        let end = 2usize;
        let part = view_window(local, start, end);
        code(part)
    }} else {{
        let local = right_view;
        let start = 1usize;
        let end = {right_end}usize;
        let part = view_window(local, start, end);
        code(part)
    }}"#
    );
    let body = if as_initializer {
        format!("let selected = {choice}; selected + take(left) + take(right)")
    } else {
        choice
    };
    program(helper, "", &body)
}

#[test]
fn branch_local_windows_preserve_binding_identity_and_source_spans() {
    for as_initializer in [false, true] {
        for (pick, expected) in [(true, 12), (false, 89)] {
            let source = branch_windows(pick, as_initializer, 3);
            let path = Path::new("branch-windows.spx");
            let checked = semaprax::check(&source, path).unwrap();
            let canonical = format::canonical(&checked);
            let again = semaprax::check(&canonical, path).unwrap();
            assert_eq!(format::canonical(&again), canonical);
            let graph: Value = serde_json::from_str(&graph::to_json(&checked).unwrap()).unwrap();
            let calls = graph["inline_views"]["calls"].as_array().unwrap();
            assert_eq!(calls.len(), 2);
            assert_eq!(calls[0]["argument"], "local");
            assert_eq!(calls[1]["argument"], "local");
            assert_ne!(calls[0]["result"], calls[1]["result"]);
            assert_ne!(calls[0]["root"], calls[1]["root"]);
            let report: Value =
                serde_json::from_str(&expand(&source, path).unwrap().report).unwrap();
            let calls = report["calls"].as_array().unwrap();
            assert_eq!(calls.len(), 2);
            assert_ne!(calls[0]["result"], calls[1]["result"]);
            assert_ne!(calls[0]["root"], calls[1]["root"]);
            for call in calls {
                let start = call["span"][0].as_u64().unwrap() as usize;
                let end = call["span"][1].as_u64().unwrap() as usize;
                assert_eq!(&source[start..end], "view_window(local, start, end)");
            }
            assert_ne!(calls[0]["span"], calls[1]["span"]);
            super::default_prints(&canonical, expected, "");
        }
    }
}

#[test]
fn branch_local_windows_check_only_the_selected_range_at_runtime() {
    for as_initializer in [false, true] {
        let skipped = branch_windows(true, as_initializer, 4);
        super::default_prints(&skipped, 12, "");
        let selected = branch_windows(false, as_initializer, 4);
        super::default_fails(
            &selected,
            ["semaprax.byte-range.v1/2", "semaprax.byte-range.v1"],
            "semaprax.byte-range.v1 2",
        );
    }
}

#[test]
fn branch_local_forwarded_calls_preserve_the_module_limit() {
    let identity = format!("{IDENTITY}\n@id(\"inline.forward\") fn view_forward(input: borrow Slice<u8>) -> Slice<u8> {{ view_identity(input) }}");
    let branch = |n: usize| {
        let mut text = String::new();
        for index in 0..n {
            text.push_str(&format!("let item{index} = view_forward(left_view);\n"));
        }
        text.push_str("code(item0)");
        text
    };
    // The per-function loan bound applies separately to the snapshots,
    // aliases and borrowed calls. Distribute 256 applications across four
    // functions and put the optional extra site in the last inactive arm.
    let source = |extra: usize| {
        let mut text = program(&identity, "", "batch0(left_view)");
        for index in 0..4 {
            let count = if index == 3 { 32 + extra } else { 32 };
            text.push_str(&format!(
                r#"
@id("batch{index}") fn batch{index}(left_view: borrow Slice<u8>) -> i64 {{
    if true {{ {} }} else {{ {} }}
}}
"#,
                branch(32),
                branch(count)
            ));
        }
        text
    };
    let report: Value = serde_json::from_str(
        &expand(&source(0), Path::new("branch-budget.spx"))
            .unwrap()
            .report,
    )
    .unwrap();
    assert_eq!(report["calls"].as_array().unwrap().len(), 256);
    assert_eq!(refused(&source(1)), ["SPX-Y108"]);
}
