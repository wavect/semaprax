//! Forms a writer from Python, Rust or Go tries first: names for a list,
//! `[0; n]`, `max(a, b)`, `for (a, b) in v.zip(w)`, `grid[r][c] = x`, and the
//! refusals of `text[1]` and `0 <= r < 4`, on the interpreter, native C11 and
//! the default web package (#3036).

use super::{default_prints, engines, run};
use semaprax::{format, parse, verify};
use std::path::Path;

fn program(body: &str) -> String {
    format!(
        "module m;\n\npermit {{ process.stdout.write }}\n\n@id(\"m.main\")\nfn main() -> i64\n    \
         uses {{ process.stdout.write }}\n{{\n{body}\n    0\n}}\n"
    )
}

/// The explicit text of `source`, which reads as itself.
fn canonical(source: &str) -> String {
    let path = Path::new("first.spx");
    let program = parse(source, path).unwrap_or_else(|error| panic!("{error}\n{source}"));
    let errors: Vec<_> = verify::verify(&program)
        .into_iter()
        .filter(|item| item.severity.is_error())
        .collect();
    assert!(errors.is_empty(), "{errors:?}\n{source}");
    let text = format::canonical(&program);
    assert_eq!(format::canonical(&parse(&text, path).unwrap()), text);
    text
}

/// The short and the explicit text print the same.
fn prints(body: &str, stdout: &str) -> String {
    let source = program(body);
    let text = canonical(&source);
    default_prints(&source, 0, stdout);
    default_prints(&text, 0, stdout);
    text
}

fn refused(body: &str) -> (String, String) {
    let source = program(body);
    let found = match parse(&source, Path::new("first.spx")) {
        Err(error) => error,
        Ok(program) => verify::verify(&program)
            .into_iter()
            .find(|item| item.severity.is_error())
            .unwrap_or_else(|| panic!("accepted: {body}")),
    };
    (found.code.to_string(), found.help.unwrap_or_default())
}

fn refusals(cases: &[(&str, &str, &str)]) {
    for (body, code, form) in cases {
        let (found, help) = refused(body);
        assert_eq!(found, *code, "{body}: {help}");
        assert!(help.contains(form), "{body}: {help}");
    }
}

#[test]
fn names_stand_for_the_elements_of_a_list() {
    let text = prints(
        r#"    let line = "key=value";
    let (key, mut value) = line.split("=");
    value += "!";
    println("{} {}", key, value);
    let v: Vec<i64> = [1, 2, 3];
    let [a, _, c] = v;
    println("{} {} {}", a, c, v.len());
    for row in ["a,1", "b,2"] {
        let [name, count] = row.split(",");
        println("{} {}", name, i64(count) + 1);
    }"#,
        "key value!\n1 3 3\na 2\nb 3\n",
    );
    assert!(text.contains("list_fits_names("), "{text}");
}

#[test]
fn another_number_of_elements_is_a_failure_that_names_both() {
    let source = program("    let line = \"a,b,c\";\n    let (a, b) = line.split(\",\");");
    canonical(&source);
    for native in engines() {
        let (code, _, stderr) = run(&source, native);
        assert_eq!(code, Some(1), "{stderr}");
    }
    let (_, _, stderr) = run(&source, false);
    for named in ["elements = 3usize", "names = 2usize"] {
        assert!(stderr.contains(named), "{stderr}");
    }
}

#[test]
fn names_of_an_unknown_value_stay_refused() {
    refusals(&[
        ("    let [a, b] = 5;", "SPX-P106", "declare the list first"),
        (
            "    let pair = (1, 2);\n    let [a, b] = pair;",
            "SPX-P106",
            "`let (a, b) = pair;`",
        ),
    ]);
    let own = program("    let (a, b) = (1, 2);\n    println(\"{}\", a + b);");
    assert!(!canonical(&own).contains("list_fits_names"));
}

#[test]
fn a_value_repeats_in_a_list() {
    let text = prints(
        r#"    let n = 3;
    let mut counts = [0; 5];
    counts[2] += 7;
    let names = [""; n];
    let flags = [true; counts.len()];
    let sizes: Vec<usize> = [4; 2];
    let grid = [[0; n]; 2];
    let marks = [['.'; 2]; 2];
    println("{} {} {}", counts.len(), counts[2], counts.sum());
    println("{} {} {}", names.len(), names[2].is_empty(), flags[4]);
    println("{} {} {}", sizes[1], grid[1][2], marks[1][0]);"#,
        "5 7 7\n3 true true\n4 0 .\n",
    );
    for name in [
        "vec_filled_i64(0, 5usize)",
        "vec_filled_string(",
        "vec_filled_usize(4usize, 2usize)",
        "vec_filled_rows_i64(0, usize_from_i64(n), 2usize)",
    ] {
        assert!(text.contains(name), "{name}\n{text}");
    }
    // Bytes stay the fixed array.
    assert!(!canonical(&program("    let b = [0u8; 4];")).contains("vec_filled"));
}

#[test]
fn rows_are_pushed_onto_an_empty_list() {
    let text = prints(
        r#"    let mut rows: Vec<Vec<i64>> = [];
    for i in 0..3 {
        let mut row: Vec<i64> = [];
        row.push(i);
        rows.push(row);
    }
    println("{} {}", rows.len(), rows[2][0]);"#,
        "3 2\n",
    );
    assert!(
        text.contains("vec_with_capacity<Vec<i64>>(8192usize)"),
        "{text}"
    );
}

#[test]
fn a_negative_count_fails_and_a_row_is_no_repeated_value() {
    let source = program("    let n = 0 - 1;\n    let v = [0; n];\n    println(\"{}\", v.len());");
    canonical(&source);
    for native in engines() {
        assert_eq!(run(&source, native).0, Some(1));
    }
    refusals(&[
        ("    let v = [(1, 2); 3];", "SPX-T262", "Vec<Row>"),
        ("    let v = [1, 2; 3];", "SPX-P106", ""),
    ]);
}
