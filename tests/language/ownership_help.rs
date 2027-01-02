//! Ownership refusals that ordinary programs reach name the form to write
//! (#3019): the help lines of `source_verify::hints::method_table::settle`.
//! Each repaired form verified and ran on the interpreter and natively.

use semaprax::{diagnostic::Diagnostic, parse, verify};
use std::path::Path;

fn errors(source: &str) -> Vec<Diagnostic> {
    verify::verify(&parse(source, Path::new("ownership.spx")).unwrap())
        .into_iter()
        .filter(|row| row.severity.is_error())
        .collect()
}

fn help_of(found: &[Diagnostic], code: &str) -> String {
    found
        .iter()
        .find(|row| row.code == code)
        .and_then(|row| row.help.clone())
        .unwrap_or_else(|| panic!("no help for {code} in {found:?}"))
}

const JOIN: &str = "module own.t;\n@id(\"own.join\")\nfn join(parts: borrow Vec<string>, sep: SEP) -> string\n{\n    let mut out = \"\";\n    for i in 0usize..vec_len<string>(parts) {\n        if i > 0usize { out = out + COPY; }\n        out = out + parts[i];\n    }\n    out\n}\n@id(\"app.main\")\nfn main() -> i64\n{\n    let parts: Vec<string> = [\"a\", \"b\"];\n    string_len(join(parts, \"-\"))\n}\n";

#[test]
fn a_text_given_away_in_a_loop_names_the_two_forms() {
    // A text made by a built-in call: a `string` parameter given away and
    // read again is copied by the parser and no longer reaches this refusal.
    let refused = JOIN
        .replace("sep: SEP", "n: i64")
        .replace(
            "let mut out = \"\";",
            "let mut out = \"\";\n    let sep = string_from_i64(n);",
        )
        .replace("join(parts, \"-\")", "join(parts, 7)")
        .replace("COPY", "sep");
    let help = help_of(&errors(&refused), "SPX-T252");
    assert!(help.contains("`sep: borrow str`"), "{help}");
    assert!(
        help.contains("string_from_str(string_as_str(sep))"),
        "{help}"
    );
    for (mode, copy) in [
        ("borrow str", "string_from_str(sep)"),
        ("string", "string_from_str(string_as_str(sep))"),
    ] {
        let fixed = JOIN.replace("SEP", mode).replace("COPY", copy);
        assert!(errors(&fixed).is_empty(), "{:?}\n{fixed}", errors(&fixed));
    }
}

const VIEW: &str = "module own.t;\n@id(\"app.main\")\nfn main() -> i64\n{\n    let mut items: Vec<string> = vec_with_capacity<string>(4usize);\n    items = vec_push<string>(items, \"a\");\n    let first = READ;\n    items = vec_push<string>(items, first + \"b\");\n    i64_from_usize(vec_len<string>(items))\n}\n";

#[test]
fn a_view_into_a_changed_vector_names_the_copy() {
    let help = help_of(&errors(&VIEW.replace("READ", "items[0]")), "SPX-T265");
    assert!(
        help.contains("`let first = string_from_str(items[0]);`"),
        "{help}"
    );
    let fixed = VIEW.replace("READ", "string_from_str(items[0])");
    assert!(errors(&fixed).is_empty(), "{:?}", errors(&fixed));
}

#[test]
fn a_vector_parameter_without_a_mode_is_borrowed_when_only_read() {
    let source = "module own.t;\n@id(\"own.max\")\nfn max(xs: Vec<i64>) -> i64\n{\n    let mut m = xs[0];\n    for x in xs { if x > m { m = x; } }\n    m\n}\n@id(\"app.main\")\nfn main() -> i64\n{\n    let items: Vec<i64> = [3, 9, 4];\n    max(items)\n}\n";
    let found = errors(source);
    assert!(found.is_empty(), "{found:?}");
}

fn loan_source(body: &str) -> String {
    format!(
        r#"module own.loans;
@id("own.pair")
record Pair {{ @id("own.left") left: string, @id("own.right") right: string, }}
@id("own.take")
fn take(s: string) -> i64 {{ string_len(s) }}
@id("app.main")
fn main() -> i64 {{
    {body}
}}
"#
    )
}

#[test]
fn consuming_calls_and_local_moves_point_to_the_live_borrower() {
    for transfer in ["let n = take(s);", "let other = s;"] {
        let source = loan_source(&format!(
            "let s = \"abc\";\n    let live = string_as_str(s);\n    {transfer}\n    str_len_bytes(live)"
        ));
        let found = errors(&source);
        let refusal = found
            .iter()
            .find(|row| row.code == "SPX-T265")
            .unwrap_or_else(|| panic!("{transfer}: {found:?}"));
        let related = refusal.shown_related().collect::<Vec<_>>();
        assert_eq!(related.len(), 1, "{transfer}: {related:?}");
        // SourceLoanId uses the binding name, not the initializer or its owner.
        let start = source.find("live").unwrap();
        let span = related[0].span;
        assert_eq!((span.start, span.end), (start, start + "live".len()));
        let mut json = String::new();
        refusal.write_json_row(&mut json).unwrap();
        let row: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(row["related"][0]["line"], 9);
        assert_eq!(row["related"][0]["column"], 9);
    }
}

#[test]
fn the_earliest_live_loan_wins_even_when_another_name_sorts_first() {
    let source = loan_source(
        r#"let s = "abc";
    let dead = string_as_str(s);
    let used = str_len_bytes(dead);
    let zulu = string_as_str(s);
    let alpha = string_as_str(s);
    let n = take(s);
    used + n + str_len_bytes(zulu) + str_len_bytes(alpha)"#,
    );
    let found = errors(&source);
    let refusal = found
        .iter()
        .find(|row| row.code == "SPX-T265")
        .unwrap_or_else(|| panic!("{found:?}"));
    let site = refusal.shown_related().next().unwrap().span;
    assert_eq!(&source[site.start..site.end], "zulu");
}

#[test]
fn disjoint_fields_and_moves_after_last_use_do_not_conflict() {
    for body in [
        "let pair = Pair { left: \"a\", right: \"b\" };\n    let view = string_as_str(pair.left);\n    let n = take(pair.right);\n    n + str_len_bytes(view)",
        "let s = \"abc\";\n    let view = string_as_str(s);\n    let n = str_len_bytes(view);\n    n + take(s)",
    ] {
        let found = errors(&loan_source(body));
        assert!(found.is_empty(), "{body}: {found:?}");
    }
}
