use super::*;

const SELECT: &str = r#"@id("inline.select")
fn view_select(header: borrow Slice<u8>, payload: borrow Slice<u8>) -> Slice<u8> {
    byte_range(payload, 0usize, 2usize)
}"#;
const CALL: &str = "let part = view_select(left_view, right_view);";

#[test]
fn two_input_templates_require_distinct_parameters_and_an_unshadowed_helper() {
    let source = program(SELECT, "", &format!("{CALL} code(part)"));
    for (from, to) in [
        ("header: borrow", "payload: borrow"),
        ("header: borrow Slice<u8>", "header: borrow str"),
        (
            "byte_range(payload,",
            "let payload = header; byte_range(payload,",
        ),
    ] {
        assert_eq!(refused(&edited(&source, from, to)), ["SPX-Y107"]);
    }
    let shadowed = edited(&source, CALL, &format!("let view_select = 1; {CALL}"));
    assert_eq!(refused(&shadowed), ["SPX-Y108"]);
}

#[test]
fn two_input_calls_require_both_names_even_when_only_one_is_returned() {
    let source = program(SELECT, "", &format!("{CALL} code(part)"));
    for args in [
        "right_view",
        "left_view, right_view, left_view",
        "bytes_as_slice(left), right_view",
    ] {
        let invalid = edited(&source, "left_view, right_view", args);
        assert_eq!(refused(&invalid), ["SPX-Y108"], "{args}");
    }
}

#[test]
fn unused_input_must_resolve_to_a_live_slice_in_either_position() {
    let alias = edited(SELECT, "byte_range(payload, 0usize, 2usize)", "header");
    for (helper, args) in [
        (SELECT, "left_view, right_view"),
        (alias.as_str(), "right_view, left_view"),
    ] {
        let call = format!("let part = view_select({args});");
        for bad in ["missing", "scalar", "left"] {
            let invalid = edited(&call, "left_view", bad);
            refused(&program(
                helper,
                "",
                &format!("let scalar = 7; {invalid} code(part)"),
            ));
        }

        // Both forms select right. Left must survive the call, right the final read.
        for body in [
            format!("let moved = take(left); {call} moved + code(part)"),
            format!("{call} let moved = take(right); moved + code(part)"),
        ] {
            let codes = refused(&program(helper, "", &body));
            assert!(codes.contains(&"SPX-T265"), "{body}: {codes:?}");
        }
    }
}
