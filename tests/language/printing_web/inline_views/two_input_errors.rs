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
        conflict(
            &program(
                helper,
                "",
                &format!("let moved = take(left);\n{call}\nmoved + code(part)"),
            ),
            "left",
            "let left_view = bytes_as_slice(left);",
        );
        conflict(
            &program(
                helper,
                "",
                &format!("{call}\nlet moved = take(right);\nmoved + code(part)"),
            ),
            "right",
            &call,
        );
    }
}

#[test]
fn repeated_input_keeps_its_owner_until_the_last_read_in_either_position() {
    let first = edited(SELECT, "byte_range(payload,", "byte_range(header,");
    for helper in [SELECT, first.as_str()] {
        for (view, owner, other) in [
            ("left_view", "left", "right"),
            ("right_view", "right", "left"),
        ] {
            let call = format!("let part = view_select({view}, {view});");
            conflict(
                &program(
                    helper,
                    "",
                    &format!("{call}\nlet moved = take({owner});\nmoved + code(part)"),
                ),
                owner,
                &call,
            );

            // The same move after the last read, or of the other owner, is legal.
            for body in [
                format!("{call}\nlet seen = code(part);\nlet moved = take({owner});\nseen + moved"),
                format!("{call}\nlet moved = take({other});\nmoved + code(part)"),
            ] {
                let source = program(helper, "", &body);
                if let Err(errors) = expand(&source, Path::new("inline-views.spx")) {
                    panic!("{errors:?}\n{source}");
                }
            }
        }
    }
}

/// The byte range of `needle`, which occurs once in `source`.
fn only(source: &str, needle: &str) -> std::ops::Range<usize> {
    assert_eq!(source.matches(needle).count(), 1, "{needle}\n{source}");
    let start = source.find(needle).unwrap();
    start..start + needle.len()
}

/// `source` is refused with `SPX-T265` on the argument of `take(owner)`. Its
/// related locations lie in `borrow`, the statement that forms the live view.
/// All spans address the text given to `expand`, not the generated core.
fn conflict(source: &str, owner: &str, borrow: &str) {
    assert!(refused(source).contains(&"SPX-T265"), "{source}");
    let Err(errors) = expand(source, Path::new("inline-views.spx")) else {
        unreachable!("refused above");
    };
    let call = only(source, &format!("take({owner})"));
    let moved = call.start + "take(".len()..call.end - ")".len();
    let borrow = only(source, borrow);
    for error in errors.iter().filter(|error| error.code == "SPX-T265") {
        let span = error.span.expect("primary span");
        assert_eq!(span.start..span.end, moved, "{error:?}\n{source}");

        let mut related = 0;
        for live in error.shown_related() {
            assert!(
                live.span.start < live.span.end
                    && borrow.start <= live.span.start
                    && live.span.end <= borrow.end,
                "{}..{} is outside {borrow:?}: {error:?}\n{source}",
                live.span.start,
                live.span.end,
            );
            related += 1;
        }
        assert_eq!(related, 1, "{error:?}\n{source}");
    }
}
