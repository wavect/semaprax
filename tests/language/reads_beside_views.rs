//! A text function reads a named owner while a view of it is still in use.

use semaprax::{parse, verify};
use std::path::Path;

const READS: &str = r#"module test.reads_beside_views;

@id("v.width")
fn width(view: borrow str, more: i64) -> i64
{
    str_len_bytes(view) * 100 + more
}

@id("v.chain")
fn chain() -> i64
{
    let s = "abc";
    let n = "z";
    let view = string_as_str(s);
    let hit = string_is_empty(s) || string_contains(s, n) || string_starts_with(s, n) || str_len_bytes(view) == 3;
    if hit { string_len(s) } else { 0 }
}

@id("v.steps")
fn steps() -> i64
{
    let s = "abc";
    let view = string_as_str(s);
    let mut total = 0;
    for round in 0..2 {
        if s != "ab" && string_contains(s, "b") { total += str_len_bytes(view); }
        if s == "abc" { total += 10; }
    }
    total + width(view, string_len(s)) + width(string_as_str(s), string_len(s))
}
"#;

#[test]
fn text_reads_do_not_end_a_view_on_any_engine() {
    super::text_contracts::assert_outcomes(
        READS,
        &[("v.chain", "chain", "3"), ("v.steps", "steps", "632")],
    );
}

#[test]
fn a_move_or_change_of_the_viewed_text_stays_refused() {
    let refused = |statements: &str| {
        let source = format!(
            "module test.v;\n@id(\"take\")\nfn take(s: string) -> i64\n{{\n    string_len(s)\n}}\n@id(\"main\")\nfn main() -> i64\n{{\n    let mut s = \"abc\";\n    let view = string_as_str(s);\n    {statements}\n    str_len_bytes(view)\n}}\n"
        );
        let program = parse(&source, Path::new("views.spx")).unwrap();
        verify::verify(&program)
            .into_iter()
            .find(|item| item.severity.is_error())
            .unwrap_or_else(|| panic!("accepted:\n{source}"))
            .code
    };
    for (statements, code) in [
        ("let n = take(s);", "SPX-T265"),
        ("let n = string_len(s) > 9 || take(s) == 3;", "SPX-T265"),
        ("let other = string_concat(s, \"d\");", "SPX-T265"),
        ("let other = s;", "SPX-T265"),
        ("s = \"d\";", "SPX-T265"),
    ] {
        assert_eq!(refused(statements), code, "{statements}");
    }
}
