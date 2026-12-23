//! Everyday text spellings (#3002): `string_to_upper`, `string_to_lower`,
//! `string_from_f64`, an `f64` value of `string_format`, `eprintln` and
//! `grid[r][c]` print the same bytes on the interpreter, native C11 and the web
//! package, and `fmt` prints the operations they spell.

use super::{calls, engines, fails, main_calls, main_with, printing, prints, run};
use crate::backend_tools::command_available;
use semaprax::{format, graph, parse, verify};
use std::path::Path;

/// The canonical text of `source`, which verifies and has an equal graph.
fn canonical(source: &str) -> String {
    let short = parse(source, Path::new("everyday.spx"))
        .unwrap_or_else(|error| panic!("{error}\n{source}"));
    let errors: Vec<_> = verify::verify(&short)
        .into_iter()
        .filter(|item| item.severity.is_error())
        .collect();
    assert!(errors.is_empty(), "{errors:?}\n{source}");
    let canonical = format::canonical(&short);
    let explicit = parse(&canonical, Path::new("everyday.spx"))
        .unwrap_or_else(|error| panic!("{error}\n{canonical}"));
    assert_eq!(format::canonical(&explicit), canonical);
    assert_eq!(
        graph::to_json(&short).unwrap(),
        graph::to_json(&explicit).unwrap(),
        "{canonical}"
    );
    canonical
}

fn codes(source: &str) -> Vec<String> {
    let program = match parse(source, Path::new("everyday.spx")) {
        Ok(program) => program,
        Err(error) => return vec![error.code.to_string()],
    };
    verify::verify(&program)
        .into_iter()
        .filter(|item| item.severity.is_error())
        .map(|item| item.code.to_string())
        .collect()
}

#[test]
fn ascii_case_prints_the_same_bytes_on_every_engine() {
    let source = printing(
        "    let name = \"héllo, World 42 [z]{a}\";\n    println(string_to_upper(name));\n    \
         println(string_to_lower(name));\n    let edges = string_to_lower(\"ÀB@[`{\") + \"|\" + \
         string_to_upper(\"az`{\" + \"y\");\n    println(edges);\n    println(name);\n    0",
    );
    let text = canonical(&source);
    assert!(!text.contains("string_to_"), "{text}");
    assert!(text.contains("i64_from_char("), "{text}");
    prints(
        &source,
        0,
        "HéLLO, WORLD 42 [Z]{A}\nhéllo, world 42 [z]{a}\nÀb@[`{|AZ`{Y\nhéllo, World 42 [z]{a}\n",
    );
}

#[test]
fn a_borrowed_view_changes_case_like_its_text() {
    let helper = "@id(\"p.shout\")\nfn shout(view: borrow str) -> string\n{\n    \
                  string_to_upper(view) + \"!\"\n}\n";
    let source = main_with(
        "process.stdout.write",
        helper,
        "    let name = \"ada é\";\n    let view = string_as_str(name);\n    \
         println(shout(view));\n    0",
    );
    canonical(&source);
    prints(&source, 0, "ADA é!\n");
}

#[test]
fn float_text_has_six_decimals_on_every_engine() {
    let source = printing(
        "    let mean = 7.5;\n    println(string_format(\"mean={} n={}\", mean, 3));\n    \
         let third = 2.0 / 3.0;\n    let text = string_from_f64(third);\n    \
         println(text + \" \" + string_from_f64(-2.25) + \" \" + string_from_f64(0.1 + 0.2));\n    \
         println(string_from_f64(1234567.0) + \" \" + string_from_f64(-0.0000004) + \" \" + \
         string_from_f64(3.9999999));\n    println(string_from_f64(0.000001) + \" \" + \
         string_from_f64(0.9999995) + \" \" + string_from_f64(f64_sqrt(152.41383936)));\n    0",
    );
    let text = canonical(&source);
    assert!(!text.contains("string_from_f64"), "{text}");
    assert!(text.contains("* 1000000.0 + 0.5"), "{text}");
    prints(
        &source,
        0,
        "mean=7.500000 n=3\n0.666667 -2.250000 0.300000\n1234567.000000 0.000000 4.000000\n\
         0.000001 1.000000 12.345600\n",
    );
}

#[test]
fn float_text_fails_like_the_conversion_it_uses() {
    let convert = ["semaprax.convert.v1", "semaprax.convert.v1"];
    for (value, code) in [
        ("f64_sqrt(-1.0)", 2),
        ("9223372036854775808.0", 1),
        ("-9223372036854775808.0", 1),
    ] {
        let source = printing(&format!(
            "    println(\"first\");\n    let value = {value};\n    \
             println(string_from_f64(value));\n    0"
        ));
        fails(&source, convert, &format!("semaprax.convert.v1 {code}"));
    }
}

#[test]
fn eprintln_writes_lines_to_standard_error_on_every_engine() {
    let source = main_with(
        "process.stderr.write, process.stdout.write",
        "",
        "    let name = \"é\";\n    eprintln(\"warn \" + name);\n    println(\"out\");\n    \
         for i in 0..2 {\n        eprintln(name);\n    }\n    0",
    );
    let text = canonical(&source);
    assert!(!text.contains("println("), "{text}");
    assert!(text.contains("stderr_append("), "{text}");
    let (stdout, stderr) = ("out\n", "warn é\né\né\n");
    for native in engines() {
        assert_eq!(
            run(&source, native),
            (Some(0), stdout.to_owned(), stderr.to_owned()),
            "native={native}"
        );
    }
    if command_available("node") {
        let toolkit = calls(&source, &["main"], &["main"; 2]);
        for outcome in toolkit.into_iter().chain(main_calls(&source)) {
            assert_eq!(outcome["kind"], "success", "{outcome}");
            assert_eq!(outcome["stdout"], stdout, "{outcome}");
            assert_eq!(outcome["stderr"], stderr, "{outcome}");
        }
    }
    // The effect stays required, and a file's own function keeps its name.
    let unpermitted = printing("    eprintln(\"x\");\n    0");
    assert!(
        codes(&unpermitted)
            .iter()
            .any(|code| code.starts_with("SPX-E10")),
        "{:?}",
        codes(&unpermitted)
    );
    let own = main_with(
        "process.stdout.write",
        "@id(\"p.own\")\nfn eprintln(text: string) -> i64\n{\n    string_len(text)\n}\n",
        "    eprintln(\"abc\") - 3",
    );
    let own = format::canonical(&parse(&own, Path::new("everyday.spx")).unwrap());
    assert!(own.contains("eprintln(\"abc\") - 3"), "{own}");
}

#[test]
fn a_nested_index_reads_a_cell_on_every_engine() {
    let source = printing(
        "    let grid: Vec<Vec<i64>> = [[1, 2], [3, 4]];\n    let r = 1usize;\n    \
         let total = grid[r][0] + grid[0][r] * 10 + grid[r][r] * 100;\n    \
         println(string_from_i64(total));\n    0",
    );
    let text = canonical(&source);
    for cell in [
        "vec_cell<Vec<i64>>(grid, r, 0usize)",
        "vec_cell<Vec<i64>>(grid, 0usize, r)",
        "vec_cell<Vec<i64>>(grid, r, r)",
    ] {
        assert!(text.contains(cell), "{cell}\n{text}");
    }
    prints(&source, 0, "423\n");
}

#[test]
fn an_unspelled_argument_keeps_its_refusal_with_help() {
    for (body, name, help) in [
        (
            "    let s = string_to_upper(4);\n    0",
            "string_to_upper",
            "ASCII letters",
        ),
        (
            "    let s = string_from_f64(4);\n    0",
            "string_from_f64",
            "six decimals",
        ),
        ("    eprintln(4);\n    0", "eprintln", "standard error"),
    ] {
        let source = printing(body);
        let program = parse(&source, Path::new("everyday.spx")).unwrap();
        let unknown: Vec<_> = verify::verify(&program)
            .into_iter()
            .filter(|item| item.code == "SPX-T203" && item.message.contains(name))
            .collect();
        assert_eq!(unknown.len(), 1, "{name}\n{source}");
        let shown = unknown[0].help.clone().unwrap_or_default();
        assert!(shown.contains(help), "{name}: {shown}");
    }
    let untyped = printing("    let rows = 3;\n    let cell = rows[0][1];\n    0");
    let error = parse(&untyped, Path::new("everyday.spx")).unwrap_err();
    assert_eq!(error.code, "SPX-P106");
    let shown = error.help.clone().unwrap_or_default();
    assert!(shown.contains("vec_cell<Vec<T>>"), "{shown}");
}
