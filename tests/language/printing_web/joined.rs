//! `string_join`, `string_ends_with`, `string_repeat`, `string_pad_left` and
//! `string_pad_right` (#3019): provided functions like `string_split`. They
//! print the same bytes on the interpreter, native C11 and the web package.

use super::{fails, printing, prints};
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
    assert!(text.contains("string_join(names, \"-\")"), "{text}");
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
            ["semaprax.contract.v1/1", "contract failure"],
            "semaprax.contract.v1 1",
        );
    }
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
