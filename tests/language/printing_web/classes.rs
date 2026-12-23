//! `string_replace` and the `char_is_*` classes (#3019): functions the
//! compiler provides as source to a file that calls them. They print the same
//! bytes on the interpreter, native C11 and the web package.

use super::{fails, main_with, printing, prints};
use semaprax::{parse, verify};
use std::path::Path;

/// Counts of digit, upper, lower, alpha, alnum and whitespace characters.
const CLASSES: &str = "@id(\"test.classes\")\nfn classes(text: borrow str) -> string\n{\n    \
     let mut d = 0;\n    let mut u = 0;\n    let mut l = 0;\n    let mut a = 0;\n    \
     let mut n = 0;\n    let mut w = 0;\n    for c in text {\n        \
     if char_is_digit(c) { d += 1; }\n        if char_is_upper(c) { u += 1; }\n        \
     if char_is_lower(c) { l += 1; }\n        if char_is_alpha(c) { a += 1; }\n        \
     if char_is_alnum(c) { n += 1; }\n        if char_is_whitespace(c) { w += 1; }\n    }\n    \
     string_format(\"{} {} {} {} {} {}\", d, u, l, a, n, w)\n}\n";

#[test]
fn replace_and_the_classes_print_the_same_bytes_on_every_engine() {
    let body = "    let text: string = \"the cat sat on the mat\";\n    \
                println(string_replace(text, \"the\", \"a\"));\n    \
                println(string_replace(text, \"t\", \"\"));\n    \
                println(string_replace(\"aaa\", \"aa\", \"b\"));\n    \
                println(string_replace(\"\", \"x\", \"y\"));\n    \
                println(string_replace(\"xyz\", \"xyz\", \"é\"));\n    \
                println(string_replace(\"abc\", \"c\", \"cc\"));\n    \
                println(classes(\"Az09 \\t\\n\\r_é@[`{/:\"));\n    0";
    let source = main_with("process.stdout.write", CLASSES, body);
    prints(
        &source,
        0,
        "a cat sat on a mat\nhe ca sa on he ma\nba\n\né\nabcc\n2 1 1 2 4 4\n",
    );
}

#[test]
fn the_method_spellings_mean_the_provided_functions() {
    let declarations = "@id(\"test.kind\")\nfn kind(c: char) -> i64\n{\n    \
                        if c.is_ascii_digit() { 1 } else if c.isalpha() { 2 } else if \
                        c.is_whitespace() { 3 } else { 0 }\n}\n";
    let body = "    let text: string = \"a-b-c\";\n    let dotted: string = text.replace(\"-\", \".\");\n    println(dotted);\n    \
                let cut: string = text.replaceAll(\"b\", \"\");\n    println(cut);\n    \
                println(string_from_i64(kind('7') * 100 + kind('x') * 10 + kind(' ')));\n    0";
    let source = main_with("process.stdout.write", declarations, body);
    prints(&source, 0, "a.b.c\na--c\n123\n");
}

#[test]
fn an_empty_search_text_is_a_contract_failure() {
    let source = printing("    println(string_replace(\"abc\", \"\", \"x\"));\n    0");
    fails(
        &source,
        ["semaprax.contract.v1", "contract failure"],
        "semaprax.contract.v1 1",
    );
}

#[test]
fn a_file_that_declares_the_name_keeps_its_function() {
    let source = "module test.p;\n@id(\"p.digit\")\nfn char_is_digit(value: i64) -> i64\n{\n    \
                  value + 1\n}\n@id(\"main\")\nfn main() -> i64\n{\n    char_is_digit(41)\n}\n";
    let program = parse(source, Path::new("classes.spx")).unwrap();
    assert_eq!(
        program
            .functions
            .iter()
            .filter(|function| function.name == "char_is_digit")
            .count(),
        1
    );
    assert!(verify::verify(&program).is_empty());
}

/// Where the source does not spell the receiver's type the parser leaves the
/// method, and the refusal names the function.
#[test]
fn an_unspelled_receiver_is_told_the_function() {
    let source = printing(
        "    let mut digits = 0;\n    let text: string = \"a1\";\n    for c in text {\n        \
         if c.isdigit() { digits += 1; }\n    }\n    digits",
    );
    let found = verify::verify(&parse(&source, Path::new("classes.spx")).unwrap());
    let help: Vec<&str> = found.iter().filter_map(|row| row.help.as_deref()).collect();
    assert!(
        help.iter().any(|text| text.contains("`char_is_digit(c)`")),
        "{found:?}"
    );
    let other = printing("    if char_is_alphabetic('a') { 1 } else { 0 }");
    let found = verify::verify(&parse(&other, Path::new("classes.spx")).unwrap());
    let help: Vec<&str> = found.iter().filter_map(|row| row.help.as_deref()).collect();
    assert!(
        help.iter().any(|text| text.contains("`char_is_alpha(c)`")),
        "{found:?}"
    );
}
