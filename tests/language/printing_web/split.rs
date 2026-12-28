//! `string_split` and `string_lines` (#3019): functions the compiler provides
//! as source to a file that calls them. They print the same bytes on the
//! interpreter, native C11 and the web package, and `fmt` leaves them out of
//! a file outside a Project.

use super::{default_fails as fails, default_prints as prints, printing};
use semaprax::{format, formatted, parse, verify};
use std::path::Path;

/// The canonical text of `source`, which verifies and prints itself again.
fn canonical(source: &str) -> String {
    let short =
        parse(source, Path::new("split.spx")).unwrap_or_else(|error| panic!("{error}\n{source}"));
    let errors: Vec<_> = verify::verify(&short)
        .into_iter()
        .filter(|item| item.severity.is_error())
        .collect();
    assert!(errors.is_empty(), "{errors:?}\n{source}");
    let canonical = format::canonical(&short);
    let explicit = parse(&canonical, Path::new("split.spx"))
        .unwrap_or_else(|error| panic!("{error}\n{canonical}"));
    assert_eq!(format::canonical(&explicit), canonical);
    canonical
}

const BODY: &str = "    let line = \"a,bb,,c\" + \"\";\n    let parts = string_split(line, \",\");\n    \
     let mut out = \"\";\n    for part in parts {\n        out = out + \"[\" + part + \"]\";\n    }\n    \
     println(out);\n    let text = \"first\\r\\nsecond\\n\\nlast\\n\";\n    let rows = text.lines();\n    \
     let mut joined = string_from_i64(i64_from_usize(rows.len()));\n    for row in rows {\n        \
     joined = joined + \"<\" + row + \">\";\n    }\n    println(joined);\n    \
     let words = \"one two\".split(\" \");\n    \
     println(string_from_i64(i64_from_usize(words.len())));\n    0";

#[test]
fn split_and_lines_print_the_same_bytes_on_every_engine() {
    let source = printing(BODY);
    prints(&source, 0, "[a][bb][][c]\n4<first><second><><last>\n2\n");
}

/// The byte before a line break may end a character of several bytes.
#[test]
fn a_line_may_end_in_a_character_of_several_bytes() {
    let source = printing(
        "    let text = \"café\\n€\\r\\n\\r\\n😀\\r\";\n    let rows = text.lines();\n    \
         let mut out = \"\";\n    for row in rows {\n        out = out + \"<\" + row + \">\";\n    }\n    \
         println(out);\n    0",
    );
    prints(&source, 0, "<café><€><><😀>\n");
}

/// `fmt` keeps the calls and leaves out each function that the shorter text
/// brings in again; a function that the author changed stays.
#[test]
fn fmt_leaves_out_what_the_parser_provides_again() {
    let path = Path::new("split.spx");
    let source = printing(BODY);
    let full = canonical(&source);
    let short = formatted(&source, path).unwrap();
    assert!(!short.contains("fn string_"), "{short}");
    assert!(
        short.contains("line.split(\",\")")
            && short.contains("text.lines()")
            && short.contains("string_split(\"one two\", \" \")"),
        "{short}"
    );
    // The file's own lines keep their small forms (`small_forms`).
    assert!(
        short.contains("    let line = \"a,bb,,c\" + \"\";\n"),
        "{short}"
    );
    assert!(
        full.contains("let line = string_concat(\"a,bb,,c\", \"\");"),
        "{full}"
    );
    // File formatting also recovers println; expand it before comparing
    // the authored prefix with the full project representation.
    assert!(short.contains("println(out);"), "{short}");
    let expanded = semaprax::formatted_in_project(&short, path).unwrap();
    assert_eq!(expanded, full);
    assert_eq!(formatted(&short, path).unwrap(), short);
    assert_eq!(formatted(&full, path).unwrap(), short);
    assert_eq!(format::canonical(&parse(&short, path).unwrap()), full);
    prints(&short, 0, "[a][bb][][c]\n4<first><second><><last>\n2\n");

    let edited = full.replace("let mut total = 1;", "let mut total = 1 + 0;");
    assert_ne!(edited, full);
    let kept = formatted(&edited, path).unwrap();
    assert!(kept.contains("let mut total = 1 + 0;"), "{kept}");
    assert_eq!(kept.matches("fn string_split(").count(), 1, "{kept}");
    assert!(!kept.contains("fn string_lines("), "{kept}");
    assert_eq!(formatted(&kept, path).unwrap(), kept);

    // An earlier `fmt` could leave one function written and the others out,
    // which puts it before them; unchanged, it is left out all the same.
    let first = full.find("@id(\"test.p.string_split\")").unwrap();
    let second = full.find("@id(\"test.p.string_lines\")").unwrap();
    let one_written = format!("{}{}", &full[..first], &full[second..]);
    assert_eq!(formatted(&one_written, path).unwrap(), short);

    // A function that nothing in the file calls is the file's own.
    let lines = canonical(&printing(
        "    let rows = string_lines(\"a\\nb\");\n    i64_from_usize(rows.len())",
    ));
    let uncalled = lines.replacen("= string_lines(", "= string_from_str(", 1);
    assert_ne!(uncalled, lines);
    let own = formatted(&uncalled, path).unwrap();
    assert_eq!(own.matches("fn string_lines(").count(), 1, "{own}");
}

#[test]
fn the_program_text_holds_the_provided_functions() {
    let text = canonical(&printing(BODY));
    for name in ["string_split", "string_lines"] {
        assert!(
            text.contains(&format!(
                "@id(\"test.p.{name}\")\nfn {name}(text: borrow str"
            )),
            "{text}"
        );
        assert_eq!(text.matches(&format!("fn {name}(")).count(), 1, "{text}");
    }
    assert!(
        !text.contains(".lines()") && !text.contains(".split("),
        "{text}"
    );
    // The printed text holds the functions, so nothing is provided twice.
    prints(&text, 0, "[a][bb][][c]\n4<first><second><><last>\n2\n");

    let only_lines = canonical(&printing(
        "    let rows = string_lines(\"a\\nb\");\n    i64_from_usize(rows.len())",
    ));
    assert!(only_lines.contains("fn string_lines("), "{only_lines}");
    assert!(!only_lines.contains("fn string_split("), "{only_lines}");
}

#[test]
fn edges_of_split_and_lines() {
    let count = |call: &str| {
        printing(&format!(
            "    let found = {call};\n    println(string_from_i64(i64_from_usize(found.len())));\n    0"
        ))
    };
    for (call, fields) in [
        ("string_split(\"\", \", \")", 1),
        ("string_split(\",x,\", \",\")", 3),
        ("string_split(\"a--b\", \"--\")", 2),
        ("string_lines(\"\")", 0),
        ("string_lines(\"a\\nb\\n\")", 2),
        ("string_lines(\"\\n\")", 1),
    ] {
        prints(&count(call), 0, &format!("{fields}\n"));
    }
}

#[test]
fn an_empty_separator_is_a_contract_failure() {
    let source = printing(
        "    let parts = string_split(\"a\", \"\");\n    \
         println(string_from_i64(i64_from_usize(parts.len())));\n    0",
    );
    fails(
        &source,
        [
            r#""domain_id":"semaprax.contract.v1","code":1,"class":"contract""#,
            "contract failure",
        ],
        "semaprax.contract.v1 1",
    );
}

#[test]
fn a_file_that_declares_the_name_keeps_its_function() {
    let source = "module test.p;\n@id(\"p.split\")\nfn string_split(value: i64) -> i64\n{\n    \
                  value + 1\n}\n@id(\"main\")\nfn main() -> i64\n{\n    string_split(41)\n}\n";
    let text = canonical(source);
    assert_eq!(text.matches("fn string_split(").count(), 1, "{text}");
    assert!(
        text.contains("fn string_split(value: i64) -> i64"),
        "{text}"
    );
}

/// Only a receiver the source spells as text brings a function in.
#[test]
fn a_method_of_another_value_brings_nothing_in() {
    let source = "module test.p;\n@id(\"p.pick\")\nfn pick(value: i64) -> i64\n{\n    \
                  value.split(1) + value.lines()\n}\n@id(\"main\")\nfn main() -> i64\n{\n    0\n}\n";
    let program = parse(source, Path::new("split.spx")).unwrap();
    let text = format::canonical(&program);
    assert!(!text.contains("fn string_split("), "{text}");
    assert!(!text.contains("fn string_lines("), "{text}");
    assert!(text.contains("value.split(1)"), "{text}");
}

/// A failure inside a provided function is reported at the call.
#[test]
fn a_provided_function_stands_at_the_call_that_brought_it_in() {
    let source = printing(
        "    let text = \"a b\";\n    let parts = text.split(\" \");\n    \
         println(string_from_i64(i64_from_usize(parts.len())));\n    0",
    );
    let program = parse(&source, Path::new("split.spx")).unwrap();
    let provided = program
        .functions
        .iter()
        .find(|function| function.name == "string_split")
        .expect("the method call on a text brings the function in");
    let line = 1 + source[..source.find("text.split").unwrap()]
        .matches('\n')
        .count();
    assert_eq!(provided.name_span.line, line, "{source}");
    prints(&source, 0, "2\n");
}

/// Words and occurrences (#3036): `string_words` splits at runs of ASCII
/// whitespace, `string_count` counts a text without overlap.
#[test]
fn words_and_occurrences_agree_on_every_engine() {
    let source = printing(
        "    let text = \" é one\\ttwo\\r\\n x \";\n    let words = text.split_whitespace();\n    \
         let mut out = string_from_usize(string_words(\"\").len() + string_words(\" \\t\\n\").len());\n    \
         for word in words {\n        out = out + \"[\" + word + \"]\";\n    }\n    println(out);\n    \
         let joined = \"a, b,,\";\n    \
         println(\"{} {} {} {}\", joined.words().len(), joined.count(\",\"), string_count(\"aaaa\", \"aa\"), string_count(\"\", \"a\"));\n    \
         println(text);\n    0",
    );
    prints(
        &source,
        0,
        "0[é][one][two][x]\n2 3 2 0\n é one\ttwo\r\n x \n",
    );
    let full = canonical(&source);
    for name in ["string_words", "string_count"] {
        assert_eq!(full.matches(&format!("fn {name}(")).count(), 1, "{full}");
    }
    let path = Path::new("split.spx");
    let short = formatted(&source, path).unwrap();
    assert!(!short.contains("fn string_"), "{short}");
    assert_eq!(format::canonical(&parse(&short, path).unwrap()), full);
}

/// The byte before a line end may close a character of several bytes, and only
/// a `\r` there is left out. Growing keeps every element in its place.
#[test]
fn lines_and_words_keep_characters_of_several_bytes() {
    let source = printing(
        "    let text = \"caf\\u{e9}\\n\\u{e9}\\r\\n\\r\\nx\\ry\\r\";\n    let mut out = \"\";\n    \
         for line in string_lines(text) {\n        out = out + \"[\" + line + \"]\";\n    }\n    \
         for word in \"a\\tb\\u{b}c\\u{c} d\\re  \\n\\u{e9}\\u{a0}x\".words() {\n        \
         out = out + \"<\" + word + \">\";\n    }\n    println(out.replace(\"\\r\", \"~\"));\n    \
         let many = string_repeat(\"ab c,d\\n\", 40);\n    let words = many.words();\n    \
         println(\"{} {} {}\", many.lines().len(), words.len(), words[79]);\n    0",
    );
    prints(
        &source,
        0,
        "[caf\u{e9}][\u{e9}][][x~y]<a><b><c><d><e><\u{e9}\u{a0}x>\n40 80 c,d\n",
    );
}
