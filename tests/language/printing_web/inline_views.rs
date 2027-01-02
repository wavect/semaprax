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
fn view_calls_outside_an_immutable_top_level_let_are_refused() {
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
