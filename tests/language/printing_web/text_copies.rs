//! A `str` where the file declares a `string` (#3032): the parser spells the
//! copy, and the copy prints the same bytes on the interpreter, native C11 and
//! the default web package.

use super::basics::everywhere;
use super::{main_with, printing};
use semaprax::diagnostic::Diagnostic;
use semaprax::{format, formatted, graph, parse, verify};
use std::path::Path;

const DECLARATIONS: &str = r#"@id("t.sale")
record Sale {
    @id("t.sale.item")
    item: string,
    @id("t.sale.amount")
    amount: i64,
}
@id("t.note")
variant Note {
    @id("t.note.text")
    Text {
        @id("t.note.text.body")
        body: string,
    },
    @id("t.note.none")
    Nothing,
}
@id("t.size")
fn size(text: string) -> i64
{
    string_len(text)
}
@id("t.owned")
fn owned(text: borrow str) -> string
{
    text
}
@id("t.long")
fn long(text: borrow str) -> Option<string>
{
    if str_len_bytes(text) > 2 { return Some(text); }
    None
}
@id("t.tag")
fn tag(text: borrow str) -> string
{
    string_format("<{}>", text)
}
"#;

const BODY: &str = r#"    let words: Vec<string> = ["tea", "of"];
    let mut sales: Vec<Sale> = [];
    let mut copies: Vec<string> = [];
    for word in words {
        println(string_format("{}|{:>4}|", word, word));
        sales.push(Sale { item: word, amount: size(word) });
        copies.push(word);
    }
    for borrow sale in sales {
        let item: string = sale.item;
        println(string_format("{:<4}{}", sale.item, sale.amount));
        println(item);
    }
    let first: string = words[0usize];
    let fixed: string = str"fixed";
    let mut last: string = "";
    last = words[1usize];
    let own_view = string_as_str(first);
    println(string_format("{} {} {}", own_view, fixed, str"static"));
    println(string_format("{} {} {}", string_as_str(tag(own_view)), owned(own_view), last));
    let chosen: string = if words.len() > 5usize { "many" } else { words[1usize] };
    println(chosen);
    let note = Note::Text { body: words[0usize] };
    println(string_format("{}", match own note { Note::Text { body } => size(body), Note::Nothing => 0, }));
    println(string_format("{}", match own long(own_view) { Some(text) => size(text), None => 0, }));
    let other = Sale { item: "x", amount: 1 };
    let changed = other with { item: words[1usize] };
    println(string_format("{} {}", string_as_str(changed.item), copies.len()));
    0"#;

const PRINTED: &str =
    "tea| tea|\nof|  of|\ntea 3\ntea\nof  2\nof\ntea fixed static\n<tea> tea of\nof\n3\n3\nof 2\n";

fn source() -> String {
    main_with("process.stdout.write", DECLARATIONS, BODY)
}

fn errors(source: &str) -> Vec<Diagnostic> {
    verify::verify(&parse(source, Path::new("copies.spx")).unwrap())
        .into_iter()
        .filter(|item| item.severity.is_error())
        .collect()
}

#[test]
fn a_view_is_copied_where_the_file_declares_a_string() {
    everywhere(&source(), PRINTED);
}

#[test]
fn the_printed_form_has_the_copies_and_no_other() {
    let path = Path::new("copies.spx");
    let written = parse(&source(), path).unwrap();
    let canonical = format::canonical(&written);
    for form in [
        "let item: string = string_from_str(sale.item);",
        "let first: string = string_from_str(vec_str_at(words, 0usize));",
        "let fixed: string = \"fixed\";",
        "last = string_from_str(vec_str_at(words, 1usize));",
        "body: string_from_str(vec_str_at(words, 0usize))",
        "item: string_from_str(word)",
        "size(string_from_str(word))",
        "string_format(\"<{}>\", string_from_str(text))",
        "Option<string>::Some { value: string_from_str(text) }",
        "with { item: string_from_str(vec_str_at(words, 1usize)) }",
        "string_from_str(string_as_str(changed.item))",
    ] {
        assert!(canonical.contains(form), "{form}\n{canonical}");
    }
    // A `string` is never copied: its move keeps its diagnostic.
    for copied in [
        "string_from_str(string_from_str(",
        "string_from_str(fixed)",
        "string_from_str(chosen)",
    ] {
        assert!(!canonical.contains(copied), "{copied}\n{canonical}");
    }
    let explicit = parse(&canonical, path).unwrap();
    assert_eq!(format::canonical(&explicit), canonical);
    assert_eq!(
        graph::to_json(&written).unwrap(),
        graph::to_json(&explicit).unwrap()
    );
    let short = formatted(&source(), path).unwrap();
    assert_eq!(formatted(&short, path).unwrap(), short);
}

/// The copy takes nothing, so it hides no move and keeps no view alive.
#[test]
fn a_copy_hides_no_move() {
    let body = |statements: &str| {
        main_with(
            "process.stdout.write",
            "@id(\"t.size\")\nfn size(text: string) -> i64\n{\n    string_len(text)\n}\n@id(\"t.both\")\nfn both(words: own Vec<string>, text: string) -> i64\n{\n    string_len(text)\n}\n",
            &format!("    let words: Vec<string> = [\"a\"];\n    {statements}\n    println(\"\");\n    0"),
        )
    };
    for (statements, code) in [
        (
            "let s: string = \"a\"; let n = size(s); let m = size(s);",
            "SPX-O101",
        ),
        ("let n = both(words, words[0usize]);", "SPX-O101"),
        (
            "let mut s: string = \"a\"; let view = string_as_str(s); s = view;",
            "SPX-T265",
        ),
    ] {
        let found = errors(&body(statements));
        assert!(
            found.iter().any(|item| item.code == code),
            "{statements}: {found:?}"
        );
    }
}

/// What the parser does not copy names the copy, and says it once.
#[test]
fn a_refused_view_or_value_names_the_fix() {
    let list = |value: &str| {
        printing(&format!(
            "    let words: Vec<string> = [\"a\"];\n    let c = 'c';\n    let made = {value};\n    println(\"\");\n    0"
        ))
    };
    // The elements of a list literal keep the rules of `vec_of`.
    let sale = "@id(\"t.sale\")\nrecord Sale {\n    @id(\"t.sale.item\")\n    item: string,\n}\n";
    let source = main_with(
        "process.stdout.write",
        sale,
        "    let words: Vec<string> = [\"a\"];\n    let w = words[0usize];\n    let sales: Vec<Sale> = [Sale { item: w }];\n    println(\"\");\n    0",
    );
    let found = errors(&source);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].code, "SPX-T215");
    let help = found[0].help.as_deref().unwrap();
    assert!(help.contains("`string_from_str(w)`"), "{help}");

    for (value, message, fix) in [
        (
            "string_format(\"{}\", c)",
            "this one is char",
            "string_from_char(c)",
        ),
        (
            "string_format(\"{}\", 3i32)",
            "this one is i32",
            "i64_from_i32(n)",
        ),
        (
            "string_format(\"{}\", if true { 1.5 } else { 2.5 })",
            "this one is f64",
            "let x: f64",
        ),
        (
            "string_format(\"{}\", if true { words[0usize] } else { str\"b\" })",
            "this one is str",
            "string_from_str(",
        ),
        (
            "string_format(\"{}\", string_to_f64(\"1.5\"))",
            "this one is Option<f64>",
            "match o",
        ),
    ] {
        let found = errors(&list(value));
        let refusal = found.iter().find(|item| item.code == "SPX-T205");
        let refusal = refusal.unwrap_or_else(|| panic!("{value}: {found:?}"));
        assert!(
            refusal.message.contains("bool, f64, or own string"),
            "{refusal}"
        );
        assert!(refusal.message.contains(message), "{refusal}");
        assert!(refusal.help.as_deref().unwrap().contains(fix), "{refusal}");
    }

    let borrowed = main_with(
        "process.stdout.write",
        &format!("{sale}@id(\"t.show\")\nfn show(row: borrow Sale) -> string\n{{\n    string_format(\"{{}}\", row.item)\n}}\n"),
        "    println(\"\");\n    0",
    );
    let found = errors(&borrowed);
    assert_eq!(found[0].code, "SPX-O108", "{found:?}");
    let help = found[0].help.as_deref().unwrap();
    assert!(
        help.contains("`string_from_str(string_as_str(row.item))`"),
        "{help}"
    );
}

/// Contracts copy nothing.
#[test]
fn a_contract_keeps_its_refusal() {
    let source = "module t;\n@id(\"t.size\")\nfn size(text: string) -> i64\n{\n    string_len(text)\n}\n@id(\"t.f\")\nfn f(text: borrow str) -> i64\n    requires size(text) > 0\n{\n    1\n}\n@id(\"t.main\")\nfn main() -> i64\n{\n    0\n}\n";
    let found = errors(source);
    assert_eq!(found[0].code, "SPX-T205", "{found:?}");
}

/// `x.pow(y)` of two `f64` values is `x.powf(y)`; an `i64` exponent is `powi`.
#[test]
fn pow_of_an_f64_is_powf() {
    everywhere(
        &printing("    let x: f64 = 2.0;\n    let y: f64 = 0.5;\n    let n = 3;\n    println(string_format(\"{} {:.3} {}\", x.pow(y) == x.powf(y), x.pow(0.5), n.pow(2)));\n    0"),
        "true 1.414 9\n",
    );
    let found = errors(&printing(
        "    let x: f64 = 2.0;\n    let y = x.pow(3);\n    println(\"\");\n    0",
    ));
    assert_eq!(found[0].code, "SPX-T203", "{found:?}");
    assert!(found[0]
        .help
        .as_deref()
        .unwrap()
        .contains("f64_powi(x, exponent)"));
}
