//! A helper returns the checked suffix of its own input (#4212).
use super::*;
use serde_json::json;

/// `view_pick` reaches the suffix of its first input through a swap.
const HELPERS: &str = r#"
@id("inline.payload") fn view_payload(input: borrow Slice<u8>) -> Slice<u8> {
    byte_range(input, 1usize, byte_len(input))
}
@id("inline.whole") fn view_whole(all: borrow Slice<u8>) -> Slice<u8> {
    byte_range(all, 0usize, byte_len(all))
}
@id("inline.second") fn view_second(x: borrow Slice<u8>, y: borrow Slice<u8>) -> Slice<u8> {
    byte_range(y, 1usize, byte_len(y))
}
@id("inline.pick") fn view_pick(a: borrow Slice<u8>, b: borrow Slice<u8>) -> Slice<u8> {
    view_second(b, a)
}
@id("inline.field") fn view_field(v: borrow Slice<u8>) -> Slice<u8> {
    byte_range(view_payload(v), 1usize, 2usize)
}"#;
const PICK: &str = "let picked = view_pick(right_view, left_view);";

#[test]
fn a_suffix_keeps_its_symbolic_end_in_source_reports_and_on_each_engine() {
    let source = program(
        HELPERS,
        PREFIX,
        &format!(
            r#"
    let tail = view_payload(left_view);
    {PICK}
    let field = view_field(right_view);
    let sub = byte_range(right_view, 1usize, 3usize);
    let inner = view_payload(sub);
    let none = byte_range(left_view, 3usize, 3usize);
    let whole = view_whole(none);
    let sized = byte_len(tail) == 2usize && byte_len(inner) == 1usize && byte_len(whole) == 0usize;
    let seen = code(tail) * 10000 + code(picked) * 100;
    let moved = take(left);
    let total = seen + digit(field, 0usize) * 10 + digit(inner, 0usize);
    if sized {{ total + moved }} else {{ 0 }}
"#
        ),
    );
    let path = Path::new("suffix.spx");
    let checked = semaprax::check(&source, path).unwrap();
    let canonical = format::canonical(&checked);
    for tail in [
        "byte_range(input, 1usize, byte_len(input))",
        "byte_range(all, 0usize, byte_len(all))",
        "byte_range(view_payload(v), 1usize, 2usize)",
    ] {
        assert!(canonical.contains(tail), "{canonical}");
    }
    let round_trip = semaprax::check(&canonical, path).unwrap();
    assert_eq!(format::canonical(&round_trip), canonical);
    let graph: Value = serde_json::from_str(&graph::to_json(&checked).unwrap()).unwrap();
    let reformatted: Value = serde_json::from_str(&graph::to_json(&round_trip).unwrap()).unwrap();
    let views = &graph["inline_views"];
    assert_eq!(reformatted["inline_views"], *views);

    // Whole rows: only the symbolic end changes, and a literal end stays a number.
    let rows = views["views"].as_array().unwrap();
    assert_eq!(rows.len(), 6);
    for (name, arity, input, key, steps) in [
        ("payload", 1, 0, "range", json!([1, "byte_len"])),
        ("whole", 1, 0, "range", json!([0, "byte_len"])),
        ("second", 2, 1, "range", json!([1, "byte_len"])),
        ("pick", 2, 0, "range", json!([1, "byte_len"])),
        ("field", 1, 0, "ranges", json!([[1, "byte_len"], [1, 2]])),
        ("prefix", 1, 0, "range", json!([0, 2])),
    ] {
        let mut expected = json!({
            "id": format!("inline.{name}"), "name": format!("view_{name}"),
            "arity": arity, "input": input
        });
        expected[key] = steps;
        assert!(rows.contains(&expected), "{expected}\n{views}");
    }
    let calls = views["calls"].as_array().unwrap();
    for (call, (argument, steps)) in calls.iter().zip([
        ("left_view", 1),
        ("right_view", 1),
        ("right_view", 2),
        ("sub", 2),
        ("none", 2),
    ]) {
        assert_eq!(call["argument"], argument, "{call}");
        assert_eq!(call["range_steps"], steps, "{call}");
    }
    assert_eq!(calls.len(), 5);
    assert_eq!(calls[0]["root"], calls[4]["root"]);
    assert_eq!(calls[1]["root"], calls[3]["root"]);
    assert_ne!(calls[0]["root"], calls[1]["root"]);

    // The view report repeats those facts and replays to the same core.
    let expansion = expand(&source, path).unwrap();
    let report: Value = serde_json::from_str(&expansion.report).unwrap();
    assert_eq!(report["views"], views["views"]);
    let core = parse(&expansion.source, path).unwrap();
    assert_eq!(format::canonical(&core), expansion.source);
    let expected: Value = serde_json::from_str(&graph::to_json(&core).unwrap()).unwrap();
    assert!(report.as_object().unwrap().values().any(|v| *v == expected));
    assert_eq!(expand(&source, path).unwrap().report, expansion.report);
    for helper in ["view_payload", "view_pick", "view_field"] {
        assert!(!expansion.source.contains(helper), "{}", expansion.source);
    }
    assert_eq!(expansion.source.matches("byte_range(").count(), 8);
    super::super::default_prints(&source, 238_999, "");
}

#[test]
fn the_end_is_the_length_of_the_immediate_view_and_each_step_fails_in_order() {
    // `short` is the last `3 - lo` bytes of a three-byte owner.
    for (lo, call, failure) in [
        (3, "view_whole(short)", None),
        (2, "view_payload(short)", None),
        (0, "view_field(short)", Some(0)),
        // The start is past the end of an empty input, also when forwarded.
        (3, "view_payload(short)", Some(1)),
        (3, "view_pick(short, left_view)", Some(1)),
        // Both steps are out of bounds, so the suffix decides.
        (3, "view_field(short)", Some(1)),
        // 1..2 fits the owner and the input, but not the one-byte suffix.
        (1, "view_field(short)", Some(2)),
    ] {
        let body = format!(
            "let short = byte_range(right_view, {lo}usize, 3usize);\nlet part = {call};\ni64_from_usize(byte_len(part)) + 7"
        );
        let source = program(HELPERS, "", &body);
        semaprax::check(&source, "suffix.spx").unwrap();
        match failure {
            None => super::super::default_prints(&source, 7, ""),
            Some(0) => super::super::default_prints(&source, 8, ""),
            Some(code) => super::super::default_fails(
                &source,
                [
                    &format!("semaprax.byte-range.v1/{code}"),
                    "semaprax.byte-range.v1",
                ],
                &format!("semaprax.byte-range.v1 {code}"),
            ),
        }
    }
}

#[test]
fn only_the_length_of_the_ranged_parameter_is_an_end() {
    let source = program(HELPERS, "", &format!("{PICK}\ncode(picked)"));
    semaprax::check(&source, "suffix.spx").unwrap();
    for (from, to) in [
        // Another input, a computed value or a length of anything but the source.
        ("byte_len(y)", "byte_len(x)"),
        ("byte_len(input)", "byte_len(input) - 1usize"),
        ("byte_len(input)", "byte_len(input) + 0usize"),
        ("byte_len(input)", "usize_from_i64(2)"),
        ("byte_len(input)", "byte_len(missing)"),
        ("byte_len(input)", "byte_len(input, input)"),
        (
            "byte_len(input)",
            "byte_len(byte_range(input, 0usize, 2usize))",
        ),
        ("byte_len(input)", "byte_len(view_whole(input))"),
        ("1usize, byte_len(input)", "byte_len(input), 2usize"),
        // A range of a forwarded result keeps literal bounds.
        ("1usize, 2usize", "1usize, byte_len(v)"),
        (
            "view_second(b, a)",
            "byte_range(view_second(b, a), 0usize, byte_len(a))",
        ),
        ("view_second(b, a)", "view_second(b, byte_len(a))"),
    ] {
        assert_eq!(refused(&edited(&source, from, to)), ["SPX-Y107"], "{to}");
    }
    let hidden = program(
        HELPERS,
        "",
        &format!("let byte_len = 0;\n{PICK}\ncode(picked)"),
    );
    assert_eq!(refused(&hidden), ["SPX-Y108"]);
    // A user function cannot stand in for either compiler operation.
    for name in ["byte_len", "byte_range"] {
        let user =
            format!("@id(\"user.{name}\") fn {name}(view: borrow Slice<u8>) -> usize {{ 0usize }}");
        let shadowed = program(HELPERS, &user, &format!("{PICK}\ncode(picked)"));
        assert!(semaprax::check(&shadowed, "suffix.spx").is_err(), "{name}");
        assert!(
            expand(&shadowed, Path::new("suffix.spx")).is_err(),
            "{name}"
        );
    }
}

#[test]
fn a_suffix_holds_only_the_selected_owner_until_its_last_read() {
    let admitted = format!("{PICK}\nlet moved = take(left);\nmoved + code(picked)");
    semaprax::check(&program(HELPERS, "", &admitted), "suffix.spx").unwrap();
    for body in [
        // The discarded input is still checked at the call.
        format!("let moved = take(left);\n{PICK}\nmoved + code(picked)"),
        format!("{PICK}\nlet moved = take(right);\nmoved + code(picked)"),
        "let tail = view_payload(right_view);\nlet moved = take(right);\nmoved + code(tail)"
            .to_owned(),
    ] {
        let source = program(HELPERS, "", &body);
        let codes = refused(&source);
        assert!(codes.contains(&"SPX-T265"), "{codes:?}\n{body}");
        let Err(errors) = semaprax::check(&source, "suffix.spx") else {
            panic!("accepted a stale loan in {source}");
        };
        let conflicts: Vec<_> = errors.iter().filter(|e| e.code == "SPX-T265").collect();
        assert!(!conflicts.is_empty(), "{errors:?}");
        for error in conflicts {
            assert!(error.shown_related().count() > 0, "{error:?}");
            assert!(!error.message.contains("spx_view_"), "{error:?}");
        }
    }
}
