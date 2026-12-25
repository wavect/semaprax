//! `string_replace` and the `char_is_*` classes (#3019): functions the
//! compiler provides as source to a file that calls them. They print the same
//! bytes on the interpreter, native C11 and the web package.

use super::{
    default_fails as fails, default_prints as prints, main_with, printing, toolkit_refuses,
};
use semaprax::{format, parse, verify};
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
    toolkit_refuses(&source);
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
fn the_text_toolkit_borrows_named_replace_arguments() {
    let source = printing(
        r#"    let text = "abc";
    let search = "b";
    let replacement = "x";
    println(string_replace(text, search, replacement));
    0"#,
    );
    super::prints(&source, 0, "axc\n");
    let empty = source.replace("search = \"b\"", "search = \"\"");
    super::fails(
        &empty,
        ["semaprax.contract.v1", "contract failure"],
        "semaprax.contract.v1 1",
    );
}

#[test]
fn an_empty_search_text_is_a_contract_failure() {
    let source = printing("    println(string_replace(\"abc\", \"\", \"x\"));\n    0");
    toolkit_refuses(&source);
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
    let source = main_with(
        "process.stdout.write",
        "@id(\"test.first\")\nfn first() -> char\n{\n    'a'\n}\n",
        "    if first().isdigit() { 1 } else { 0 }",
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

/// `text = string_replace(text, a, b);` lends `text` to the call, so the
/// result is bound before `text` is replaced. `fmt` prints that form.
#[test]
fn a_text_is_replaced_by_a_call_that_was_lent_it() {
    let declarations = "@id(\"test.lend\")\nfn lend(line: borrow str) -> string\n{\n    \
                        string_from_str(line) + \"!\"\n}\n@id(\"test.take\")\nfn take(line: \
                        string) -> string\n{\n    line + \"?\"\n}\n";
    let body = "    let mut line: string = \"a  b   c\";\n    \
                while string_contains(line, \"  \") {\n        \
                line = string_replace(line, \"  \", \" \");\n    }\n    \
                line = line.replace(\"a\", \"z\");\n    line = lend(line);\n    \
                line = take(line);\n    line = string_trim(line);\n    \
                match string_len(line) {\n        7 => { line = string_replace(line, \"z\", \
                \"y\"); },\n        _ => {},\n    }\n    println(line);\n    0";
    let source = main_with("process.stdout.write", declarations, body);
    prints(&source, 0, "y b c!?\n");
    let printed = format::canonical(&parse(&source, Path::new("classes.spx")).unwrap());
    assert!(!printed.contains("line = string_replace(line"), "{printed}");
    assert!(!printed.contains("line = lend(line)"), "{printed}");
    assert!(printed.contains("line = take(line)"), "{printed}");
    prints(&printed, 0, "y b c!?\n");
}

/// The item of `for c in text` is a `char` for the method spellings.
#[test]
fn the_item_of_a_text_loop_takes_the_class_methods() {
    let body = "    let text: string = \"Ab 12\";\n    let mut digits = 0;\n    \
                let mut letters = 0;\n    for c in text {\n        \
                if c.is_digit() { digits += 1; }\n        \
                if c.isalpha() { letters += 1; }\n    }\n    \
                println(string_from_i64(digits * 10 + letters));\n    0";
    super::prints(&printing(body), 0, "22\n");
}
