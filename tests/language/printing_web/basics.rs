//! The everyday operations of numbers, vectors and characters (#3019), as
//! functions and as methods: provided functions like `string_split`, and
//! methods of the compiler-owned ones.

use super::{command_available, engines, main_calls, printing, run};
use semaprax::{format, formatted, parse, verify};
use std::path::Path;

/// `source` prints `stdout` on the interpreter, native C11 and the default web
/// package. The text toolkit package has no vectors.
pub(super) fn everywhere(source: &str, stdout: &str) {
    for native in engines() {
        assert_eq!(
            run(source, native),
            // A file that prints is a command: its value, 0, is the status.
            (Some(0), stdout.to_owned(), String::new()),
            "native={native}\n{source}"
        );
    }
    if command_available("node") {
        for outcome in main_calls(source) {
            assert_eq!(outcome["value"], "0", "{outcome}\n{source}");
            assert_eq!(outcome["stdout"], stdout, "{source}");
        }
    }
}

fn canonical(source: &str) -> String {
    let program = parse(source, Path::new("basics.spx")).unwrap_or_else(|error| panic!("{error}"));
    let errors: Vec<_> = verify::verify(&program)
        .into_iter()
        .filter(|item| item.severity.is_error())
        .collect();
    assert!(errors.is_empty(), "{errors:?}\n{source}");
    format::canonical(&program)
}

fn help(line: &str) -> String {
    let source = printing(&format!(
        "    let mut v: Vec<i64> = [3, 1];\n    let n = 2;\n    {line}\n    0"
    ));
    let program = parse(&source, Path::new("basics.spx")).unwrap();
    verify::verify(&program)
        .into_iter()
        .find(|item| item.code == "SPX-T203")
        .and_then(|item| item.help)
        .unwrap_or_else(|| panic!("{line}"))
}

#[test]
fn vectors_sort_reverse_search_and_sum() {
    let source = printing(
        "    let mut v: Vec<i64> = [3, 1, 2, 7, 1];
    let mut f: Vec<f64> = [3.0, -0.5, 2.0];
    let mut s: Vec<string> = [\"b\", \"é\", \"\", \"Z\", \"b\"];
    let c: Vec<char> = ['a', 'é'];
    v.sort();
    f.sort();
    s.sort();
    println(string_format(\"{} {} {} {}\", v[0], v[4], v.index_of(2), v.index_of(9)));
    println(string_format(\"{} {} {}\", v.sum(), f.sum(), f.index_of(3.0)));
    if v.contains(7) && !v.contains(8) && c.contains('é') && s.contains(\"Z\") && !s.contains(\"z\") {
        println(s.join(\",\"));
    }
    let r = v.reverse();
    let t = s.reverse();
    println(string_format(\"{} {} {}\", r[0], r[4], t.join(\",\")));
    0",
    );
    let text = canonical(&source);
    for one in [
        "v = vec_sort<i64>(v);",
        "f = vec_sort<f64>(f);",
        "s = vec_sort_owned<string>(s);",
        "fn vec_index_of_char(",
        "vec_reverse<i64>(v)",
        "vec_reverse_string(s)",
    ] {
        assert_eq!(text.matches(one).count(), 1, "{one}\n{text}");
    }
    assert!(!text.contains("fn f64_min("), "{text}");
    everywhere(&source, "1 7 2 -1\n14 4.500000 2\n,Z,b,b,é\n7 1 é,b,b,Z,\n");
}

#[test]
fn numbers_have_their_methods_where_the_type_is_shown() {
    let source = printing(
        "    let n = -3;
    let x = 1.5;
    println(string_format(\"{} {} {} {}\", n.abs(), n.min(2), n.max(2), n.clamp(0, 5)));
    println(string_format(\"{} {} {}\", n.pow(3), i64_pow(-2, 63), i64_pow(1, 9223372036854775807)));
    println(string_format(\"{} {} {}\", x.min(2.0), x.max(2.0), x.clamp(0.0, 1.0)));
    println(string_format(\"{} {} {}\", x.powi(3), f64_powi(2.0, -2), x.floor()));
    0",
    );
    everywhere(
        &source,
        "3 -3 2 0\n-27 -9223372036854775808 1\n1.500000 2.000000 1.000000\n3.375000 0.250000 1.000000\n",
    );
}

/// Trimming looks at the ends only, a whole character at a time.
#[test]
fn trimming_takes_characters_of_every_length() {
    let rows = [
        ("", "a", "||"),
        ("a", "", "a|a|a"),
        ("ééé", "é", "||"),
        ("é😀a€é", "€é😀", "a|a€é|é😀a"),
        ("a é b", "ab ", "é|é b|a é"),
        ("--a-b--", "-", "a-b|a-b--|--a-b"),
    ];
    let mut body = String::new();
    let mut stdout = String::new();
    for (text, set, trimmed) in rows {
        body += &format!(
            "    println(string_trim_chars(\"{text}\", \"{set}\") + \"|\" + string_trim_start(\"{text}\", \"{set}\") + \"|\" + string_trim_end(\"{text}\", \"{set}\"));\n"
        );
        stdout += &format!("{trimmed}\n");
    }
    everywhere(&printing(&format!("{body}    0")), &stdout);
}

#[test]
fn characters_are_trimmed_collected_and_visited() {
    let source = printing(
        "    let a = \"--é-x--\";
    let set = \"-\";
    println(a.trim_chars(set) + \"|\" + a.trim_start(\"-\") + \"|\" + string_trim_end(a, set));
    println(\"[\" + string_trim_chars(set, \"-+\") + string_trim_start(set, \"-\") + string_trim_end(set, \"-\") + \"]\");
    let all = a.chars();
    println(string_format(\"{} {}\", vec_len<char>(all), string_from_char(all[2])));
    0",
    );
    everywhere(&source, "é-x|é-x--|--é-x\n[]\n7 é\n");
}

#[test]
fn a_loop_over_chars_visits_the_text_and_brings_nothing_in() {
    let source = printing(
        "    let a = \"abc\";\n    let mut out = \"\";\n    for c in a.chars() {\n        \
         out = string_from_char(c) + out;\n    }\n    println(out);\n    0",
    );
    assert!(!canonical(&source).contains("string_chars"));
    everywhere(&source, "cba\n");
}

#[test]
fn a_radix_reads_every_i64_and_no_other_text() {
    let cases = [
        ("ff", 16, "255"),
        ("-Ff", 16, "-255"),
        ("7fffffffffffffff", 16, "9223372036854775807"),
        ("8000000000000000", 16, "none"),
        ("-8000000000000000", 16, "-9223372036854775808"),
        ("-8000000000000001", 16, "none"),
        ("1011", 2, "11"),
        ("12", 2, "none"),
        ("zz", 36, "1295"),
        ("-0", 10, "0"),
        ("", 10, "none"),
        ("-", 10, "none"),
        ("--1", 10, "none"),
        ("1-", 36, "none"),
        ("é-1", 36, "none"),
        ("+1", 10, "none"),
        ("1é", 16, "none"),
        ("-99999999999999999999999", 10, "none"),
    ];
    let mut body = String::new();
    let mut expected = String::new();
    for (text, radix, value) in cases {
        body.push_str(&format!("    println(show(\"{text}\", {radix}));\n"));
        expected.push_str(&format!("{value}\n"));
    }
    let show = "\n@id(\"p.show\")\nfn show(text: borrow str, radix: i64) -> string\n{\n    \
                match string_to_i64_radix(text, radix) { Some(x) => string_from_i64(x), None => \"none\", }\n}\n";
    everywhere(&(printing(&(body + "    0")) + show), &expected);
}

#[test]
fn contracts_and_overflow_end_with_a_status() {
    for (call, failure) in [
        ("i64_pow(2, -1)", "requires"),
        ("i64_clamp(1, 3, 2)", "requires"),
        ("i64_pow(2, 63)", "overflow"),
    ] {
        let source = printing(&format!("    println(string_from_i64({call}));\n    0"));
        let (code, stdout, stderr) = run(&source, false);
        assert_eq!((code, stdout.as_str()), (Some(1), ""), "{call}");
        assert!(stderr.contains(failure), "{call}: {stderr}");
    }
}

#[test]
fn a_file_keeps_its_own_function_of_the_name() {
    let source =
        "module test.p;\n@id(\"own\")\nfn i64_pow(a: i64, b: i64) -> i64\n{\n    a + b\n}\n\
                  @id(\"main\")\nfn main() -> i64\n{\n    i64_pow(2, 3)\n}\n";
    assert_eq!(canonical(source).matches("fn i64_pow(").count(), 1);
}

#[test]
fn a_refused_spelling_names_the_form() {
    for (line, form) in [
        ("v.reverse();", "let turned = v.reverse();"),
        ("let a = v.sort();", "the statement `v.sort();`"),
        ("let a = vec_sum(v);", "vec_sum_i64(v)"),
        ("let a = vec_contains(v, 1);", "`v.contains(x)`"),
        ("let a = min('a', 'b');", "i64_min(a, b)"),
        ("let a = pow(n, 2);", "i64_pow(base, exponent)"),
        (
            "let a = string_index_of(\"a\", \"b\");",
            "string_find(text, needle, 0)",
        ),
        (
            "let a = i64_from_str_radix(\"a\", 16);",
            "string_to_i64_radix(text, 16)",
        ),
        ("let a = 'a'.toString();", "string_from_char(x)"),
    ] {
        let help = help(line);
        assert!(help.contains(form), "{line}: {help}");
    }
}

/// Every provided function named here is left out by `fmt`, also where a
/// function that a method brings in stands before one that is called by name.
#[test]
fn fmt_leaves_every_provided_function_out() {
    let path = Path::new("basics.spx");
    for lines in [
        "    let mut v: Vec<i64> = [3, 1];\n    v.sort();\n    let total = v.sum();\n    \
         let has = v.contains(3);\n    let word = \"--a--\".trim_chars(\"-\");\n    \
         if has { string_len(word) + total } else { 0 }",
        "    let v: Vec<i64> = [3, 1];\n    let total = vec_sum_i64(v);\n    let text = \"a b\";\n    \
         let parts = text.split(\" \");\n    let out = parts.join(\"+\");\n    \
         string_len(out) + total + total.pow(2) + total.clamp(0, 9)",
        "    let text = \"a1\";\n    let all = text.chars();\n    let turned = all.reverse();\n    \
         let n: i64 = match string_to_i64_radix(\"ff\", 16) { Some(x) => x, None => 0, };\n    \
         let x = 1.5;\n    let y = x.min(2.0) + x.max(2.0) + x.clamp(0.0, 1.0) + x.powi(2);\n    \
         let ends = string_trim_start(text, \"a\") + string_trim_end(text, \"1\");\n    \
         n + i64_from_usize(turned.len()) + i64_from_f64(y) + string_len(ends)",
        "    let v: Vec<string> = [\"a\", \"b\"];\n    let f: Vec<f64> = [1.5];\n    \
         let c: Vec<char> = ['a'];\n    let at = v.index_of(\"b\") + f.index_of(1.5) + c.index_of('a');\n    \
         let sum = f.sum();\n    let back = v.reverse();\n    \
         at + i64_from_f64(sum) + i64_from_usize(back.len())",
    ] {
        let source = format!("module test.p;\n\n@id(\"main\")\nfn main() -> i64\n{{\n{lines}\n}}\n");
        let full = canonical(&source);
        let short = formatted(&source, path).unwrap();
        assert_eq!(short.matches("\nfn ").count(), 1, "{short}");
        assert!(full.matches("\nfn ").count() > 2, "{full}");
        assert_eq!(formatted(&full, path).unwrap(), short);
        assert_eq!(format::canonical(&parse(&short, path).unwrap()), full);
    }
}
