//! `string_join`, `string_ends_with`, `string_repeat`, `string_pad_left` and
//! `string_pad_right` (#3019): provided functions like `string_split`. They
//! print the same bytes on the interpreter, native C11 and the web package.

use super::{default_fails as fails, default_prints as prints, printing};
use semaprax::{format, parse};
use std::path::Path;

#[test]
fn joined_text_prints_the_same_bytes_on_every_engine() {
    let source = printing(
        "    let names: Vec<string> = [\"ada\", \"bo\", \"\"];\n    let sep = \", \";\n    \
         let none: Vec<string> = vec_with_capacity<string>(1usize);\n    \
         let mut out = string_join(names, sep) + \"|\" + string_join(none, \"-\") + \"|\";\n    \
         let word = \"héllo.txt\";\n    let tail = \".txt\";\n    \
         if string_ends_with(word, tail) && !string_ends_with(\"a\", \"ba\") && string_ends_with(word, \"\") {\n        \
         out = out + \"ends\";\n    }\n    \
         out = out + \"|\" + string_repeat(\"ab\", 3) + \"|\" + string_repeat(word, 0) + \"|\";\n    \
         out = out + string_pad_left(\"7\", 3, \"0\") + \"|\" + string_pad_right(\"é\", 3, \".\") + \"|\" + \
         string_pad_left(word, 2, \" \") + \"|\" + string_pad_left(\"x\", 4, \"ab\") + \"|\" + \
         string_pad_right(\"x\", 4, \"ab\");\n    println(out);\n    0",
    );
    prints(
        &source,
        0,
        "ada, bo, ||ends|ababab||007|é..|héllo.txt|abx|xab\n",
    );
}

/// A suffix may be as long as a part of the last character of the text.
#[test]
fn a_suffix_is_compared_beside_characters_of_several_bytes() {
    let mut body = String::new();
    let mut stdout = String::new();
    for (text, suffix) in [("é", "a"), ("😀", "xy"), ("aé", "é"), ("é", "é"), ("", "")] {
        body += &format!(
            "    println(string_format(\"{{}}\", string_ends_with(\"{text}\", \"{suffix}\")));\n"
        );
        stdout += &format!("{}\n", text.ends_with(suffix));
    }
    prints(&printing(&format!("{body}    0")), 0, &stdout);
}

#[test]
fn join_and_ends_with_are_methods_where_the_source_spells_the_type() {
    let source = printing(
        "    let names: Vec<string> = [\"ada\", \"bo\"];\n    let word = \"a.txt\";\n    \
         let mut out = names.join(\"-\");\n    if word.ends_with(\".txt\") {\n        \
         out = out + \"!\";\n    }\n    println(out);\n    0",
    );
    let program = parse(&source, Path::new("joined.spx")).unwrap();
    let text = format::canonical(&program);
    for name in ["string_join", "string_ends_with"] {
        assert_eq!(text.matches(&format!("fn {name}(")).count(), 1, "{text}");
    }
    assert!(text.contains("string_join(names, str\"-\")"), "{text}");
    for absent in ["string_repeat", "string_pad_left", "string_split"] {
        assert!(!text.contains(absent), "{text}");
    }
    prints(&source, 0, "ada-bo!\n");
}

#[test]
fn a_join_of_another_vector_brings_nothing_in() {
    let source = "module test.p;\n@id(\"main\")\nfn main() -> i64\n{\n    \
                  let values: Vec<i64> = [1, 2];\n    values.join(1)\n}\n";
    let program = parse(source, Path::new("joined.spx")).unwrap();
    let text = format::canonical(&program);
    assert!(!text.contains("fn string_join("), "{text}");
}

#[test]
fn a_negative_count_and_an_empty_fill_are_contract_failures() {
    for call in [
        "string_repeat(\"a\", 0 - 1)",
        "string_pad_left(\"a\", 3, \"\")",
    ] {
        let source = printing(&format!(
            "    let made = {call};\n    println(made);\n    0"
        ));
        fails(
            &source,
            [
                r#""domain_id":"semaprax.contract.v1","code":1,"class":"contract""#,
                "contract failure",
            ],
            "semaprax.contract.v1 1",
        );
    }
}

/// The text profile of Core Wasm runs the provided functions that need no
/// vector when each text argument has a name, and refuses the others.
#[test]
fn the_text_profile_takes_named_text_and_refuses_vectors() {
    let named = printing(
        "    let word = \"héllo.txt\";\n    let tail = \".txt\";\n    let seven = \"7\";\n    \
         let zero = \"0\";\n    let mut out = string_repeat(word, 2) + \"|\" + \
         string_pad_left(seven, 3, zero) + \"|\" + string_pad_right(seven, 3, zero);\n    \
         if string_ends_with(word, tail) {\n        out = out + \"|ends\";\n    }\n    \
         println(out);\n    0",
    );
    super::prints(&named, 0, "héllo.txthéllo.txt|007|700|ends\n");
    for body in [
        "    println(string_repeat(\"ab\", 3));\n    0",
        "    let names: Vec<string> = [\"ada\"];\n    let dash = \"-\";\n    \
         println(string_join(names, dash));\n    0",
        "    let text = \"a,b\";\n    let comma = \",\";\n    let parts = string_split(text, comma);\n    \
         i64_from_usize(parts.len())",
    ] {
        let source = printing(body);
        let fixture = super::Fixture::new(&source);
        let output = fixture.root.join("web");
        let errors =
            super::build_toolkit_web_from_source(&fixture.source, &output, &["main".to_owned()])
                .expect_err(&source);
        assert!(
            errors.iter().any(|error| error.code == "SPX-W111"),
            "{errors:?}\n{source}"
        );
        fixture.cleanup();
    }
}

/// A reading text function over an unnamed copy of a view reads the view: the
/// text profile made a copy that nothing released, and its package then
/// refused every call ("runtime is poisoned").
#[test]
fn the_text_profile_reads_an_unnamed_copy_of_a_view() {
    let source = super::main_with(
        "process.stdout.write",
        "@id(\"p.count\")\nfn count(text: borrow str, other: borrow str) -> i64\n{\n    \
         let mut n = string_len(string_from_str(text)) + string_len_chars(string_from_str(text)) + \
         string_compare(string_from_str(text), string_from_str(other));\n    \
         if string_starts_with(string_from_str(text), string_from_str(other)) {\n        n = n + 10;\n    }\n    \
         if string_contains(string_from_str(text), string_from_str(other)) {\n        n = n + 1;\n    }\n    \
         n + string_find(string_from_str(text), string_from_str(other), 0)\n}\n",
        "    let word = \"s7é\";\n    let digit = \"7\";\n    println(digit);\n    count(word, digit)",
    );
    super::prints(&source, 10, "7\n");
}

/// A provided function types the name whose method brings in the next one:
/// no `let` needs a spelled type, and nothing is called that the file lacks.
#[test]
fn provided_functions_chain_through_method_spellings() {
    let source = printing(
        "    let text = \"a b c\";\n    let parts = text.split(\" \");\n    \
         println(parts.join(\"+\"));\n    let rows = \"p\\nq\".lines();\n    \
         let joined: string = rows.join(\"/\");\n    println(joined);\n    \
         println(string_join(string_split(\"x,y\", \",\"), \"-\"));\n    \
         let keys = \"k l\".split(\" \");\n    let mut n = 0;\n    for key in keys {\n        \
         n = n + string_len(key);\n    }\n    n",
    );
    let program = parse(&source, Path::new("joined.spx")).unwrap();
    let text = format::canonical(&program);
    for name in ["string_split", "string_lines", "string_join"] {
        assert_eq!(text.matches(&format!("fn {name}(")).count(), 1, "{text}");
    }
    let errors: Vec<_> = semaprax::verify::verify(&program)
        .into_iter()
        .filter(|item| item.severity.is_error())
        .collect();
    assert!(errors.is_empty(), "{errors:?}");
    prints(&source, 2, "a+b+c\np/q\nx-y\n");
}
