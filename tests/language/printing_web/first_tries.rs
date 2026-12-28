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

#[test]
fn free_functions_and_methods_of_other_languages_are_the_known_ones() {
    let text = prints(
        r##"    let a = 3;
    let x = 1.5;
    let mut v: Vec<i64> = [4, 9, 2];
    println("{} {} {}", max(a, 7), min(a, 7, -2), abs(0 - a));
    println("{} {} {} {}", max(v), min(v), sum(v), len(v));
    println("{:.1}", max(x, 2.5));
    println("{} {}", "#".repeat(3), "ab".repeat(v.len()));
    v.clear();
    println("{}", v.len());
    let mut out = "";
    for c in "héy" {
        out.push(c);
        out += '.';
        out.push_str("-");
    }
    println("{} {} {}", out, a.to_string() + "!", 'z'.to_string());
    println(str(a) + "?");
    let text = "The End the";
    let found = string_to_lower(text).words();
    println("{}", found.len());"##,
        "7 -2 3\n9 2 15 3\n2.5\n### ababab\n0\nh.-é.-y.- 3! z\n3?\n3\n",
    );
    for form in ["i64_max(", "string_repeat(", "vec_clear<i64>(v)"] {
        assert!(text.contains(form), "{form}\n{text}");
    }
}

#[test]
fn a_statement_sorts_rows_by_their_fields() {
    let source = r#"module m;

permit { process.stdout.write }

@id("m.p")
record P {
    @id("m.p.name") name: string,
    @id("m.p.n") n: i64,
}

@id("m.main")
fn main() -> i64
    uses { process.stdout.write }
{
    let mut rows: Vec<P> = [P { name: "a", n: 1 }, P { name: "b", n: 2 }];
    rows.sort_by("n:desc");
    for row in rows { println("{} {}", row.name, row.n); }
    0
}
"#;
    assert!(canonical(source).contains("rows = vec_sort_by<P>(rows, \"n:desc\");"));
    default_prints(source, 0, "b 2\na 1\n");
}

#[test]
fn a_function_of_the_file_and_an_ambiguous_word_keep_their_meaning() {
    let own = "module m;\n@id(\"m.max\")\nfn max(a: i64, b: i64) -> i64\n{\n    a - b\n}\n\
               @id(\"m.main\")\nfn main() -> i64\n{\n    max(4, 1)\n}\n";
    assert!(!canonical(own).contains("i64_max"));
    refusals(&[
        ("    let s = \"abc\";\n    let n = len(s);", "SPX-T203", ""),
        ("    let n = max(\"a\", \"b\");", "SPX-T203", ""),
        (
            "    let mut v: Vec<i64> = [1];\n    v.reverse();",
            "SPX-T203",
            "let turned",
        ),
    ]);
}

#[test]
fn an_index_of_a_text_is_refused_with_both_meanings() {
    for body in [
        "    let s = \"abc\";\n    let c = s[1];",
        "    let s = \"a b\";\n    for w in s.split(\" \") {\n        let c = w[0];\n    }",
        "    let s = \"abc\";\n    let c = s[0..1];",
    ] {
        let (code, help) = refused(body);
        assert_eq!(code, "SPX-P106", "{body}: {help}");
        for form in ["s.chars()", "string_byte_at(s, 1)", "string_slice(s, 1, 3)"] {
            assert!(help.contains(form), "{body}: {help}");
        }
    }
    prints(
        r#"    let s = "aéc";
    let chars = s.chars();
    println("{} {} {}", chars[1], string_byte_at(s, 1), string_slice(s, 0, 1));"#,
        "é 195 a\n",
    );
}

#[test]
fn a_chained_comparison_names_the_two_comparisons() {
    refusals(&[
        (
            "    let r = 2;\n    if 0 <= r < 4 { println(\"in\"); }",
            "SPX-P106",
            "`0 <= r && r < 4`",
        ),
        (
            "    let r = 2;\n    let on = 9 > r + 1 >= 3;",
            "SPX-P106",
            "bind the value in the middle",
        ),
    ]);
    // An equality of a comparison has one meaning.
    canonical(&program(
        "    let r = 2;\n    let on = r < 4 == true;\n    if on { println(\"on\"); }",
    ));
    let (code, _) = refused("    let r = 2;\n    let on = (0 <= r) < 4;");
    assert_eq!(code, "SPX-T208");
}

#[test]
fn a_loop_names_a_position_and_the_parts_of_a_step() {
    let text = prints(
        r#"    let pairs = [("a", 1), ("b", 2)];
    for (i, (name, n)) in pairs.enumerate() { println("{} {} {}", i, name, n); }
    let v: Vec<i64> = [1, 2, 3];
    let w = "x y".split(" ");
    for (n, word) in v.zip(w) {
        if n == 1 { continue; }
        println("{} {}", n, word);
    }
    for (i, (n, word)) in v.iter().zip(w.iter()).enumerate() { println("{} {} {}", i, n, word); }
    for a, b in zip(v, v) { print("{} ", a * b); }
    for i, (_, word) in enumerate(zip(v, w)) { print("{}{} ", i, word); }
    println("");"#,
        "0 a 1\n1 b 2\n2 y\n0 1 x\n1 2 y\n1 4 9 0x 1y \n",
    );
    assert!(text.contains("for borrow "), "{text}");
}

#[test]
fn other_sources_of_a_nested_pattern_stay_refused() {
    let list = "    let mut v: Vec<i64> = [1, 2];\n    let w: Vec<i64> = [3];\n";
    let row = "for (i, row) in rows.enumerate()";
    for header in ["(i, (a, b)) in v.enumerate()", "(i, (a, b)) in v.zip(w)"] {
        let (code, help) = refused(&format!("{list}    for {header} {{ }}"));
        assert_eq!(code, "SPX-P106", "{header}");
        assert!(help.contains(row), "{header}: {help}");
    }
    let (code, _) = refused(&format!(
        "{list}    for (a, b) in v.zip(w) {{ v.push(a); }}"
    ));
    assert_eq!(code, "SPX-T284");
}

#[test]
fn a_cell_of_a_grid_is_written() {
    let text = prints(
        r#"    let mut grid = [[0; 3]; 3];
    for i in 0..3 {
        for j in 0..3 { grid[i][j] = i * 3 + j; }
    }
    grid[1][1] += 10;
    let j = 2usize;
    grid[0][j] = grid[1][j] - grid[2][0];
    println("{} {} {}", grid[1][1], grid[0][2], grid[2][2]);
    let mut on = [[false; 2]; 2];
    on[1][0] = !on[1][0];
    println("{} {}", on[1][0], on[0][0]);"#,
        "14 -1 8\ntrue false\n",
    );
    assert!(text.contains("vec_replace<Vec<i64>>(grid, "), "{text}");
}

#[test]
fn a_whole_vector_is_replaced() {
    let step = "@id(\"m.step\")\nfn step(grid: borrow Vec<i64>) -> Vec<i64>\n{\n    let mut out: Vec<i64> = [];\n    \
                for x in grid { out.push(x * 2); }\n    out\n}\n";
    let body = r#"    let mut grid = [1, 2, 3];
    for _ in 0..3 { grid = step(grid); }
    let mut names = ["a"];
    names = "b c".split(" ");
    let mut row: Vec<i64> = [];
    for i in 0..5 {
        row.push(i);
        if row.len() == 2 { println("{} {}", row[0], row[1]); row = []; }
    }
    let mut rows: Vec<Vec<i64>> = [];
    rows.push([7]);
    rows = [];
    rows.push([8, 9]);
    println("{} {} {} {}", grid[2], names[1], row.len(), rows[0][1]);"#;
    let source = program(body) + "\n" + step;
    let text = canonical(&source);
    default_prints(&source, 0, "0 1\n2 3\n24 c 1 9\n");
    default_prints(&text, 0, "0 1\n2 3\n24 c 1 9\n");
    // The call only borrows the vector, so its result is bound first.
    assert!(
        text.contains(" = step(grid);") && !text.contains("grid = step(grid);"),
        "{text}"
    );
}

#[test]
fn a_cell_outside_the_grid_fails() {
    let source = program("    let mut g = [[0; 2]; 2];\n    g[1][2] = 1;");
    canonical(&source);
    for native in engines() {
        assert_eq!(run(&source, native).0, Some(1));
    }
    refused("    let g = [[0; 2]; 2];\n    g[1][1] = 1;");
}

#[test]
fn a_match_without_a_value_is_an_arm() {
    prints(
        r#"    let mut x = 0;
    let mut turn = 0;
    for c in "FRFLF" {
        match c {
            'F' => match turn { 0 => x += 1, 1 => x += 10, _ => () },
            'R' => if turn < 3 { turn += 1; },
            'L' => if turn > 0 { turn -= 1; } else { turn = 3; },
            _ => (),
        }
    }
    println("{} {}", x, turn);"#,
        "12 0\n",
    );
    // A `match` with values keeps them.
    prints(
        "    let n = 1;\n    let r = match n { 1 => match n { 1 => 5, _ => 6 }, _ => 7 };\n    \
         println(\"{}\", r);",
        "5\n",
    );
}

/// A comparison function in a sort is refused with the key it stands for.
#[test]
fn a_sort_by_a_function_names_the_key() {
    let rows = "    let mut rows: Vec<P> = [];\n    rows.push(P { n: 1, name: \"a\" });\n    ";
    for (sort, code, form) in [
        (
            "rows.sort_by(fn(a: P, b: P) -> bool { a.n < b.n });",
            "SPX-T203",
            "write `rows.sort_by(\"n:asc\");`",
        ),
        (
            "rows.sort_by(fn(a: P, b: P) -> bool { b.n < a.n });",
            "SPX-T203",
            "write `rows.sort_by(\"n:desc\");`",
        ),
        (
            "rows.sort_by(fn(a: P) -> i64 { a.n });",
            "SPX-T203",
            "vec_sort_by<P>(rows, \"n:asc\")",
        ),
        (
            "rows.sort_by(\"size:asc\");",
            "SPX-T311",
            "each key is a field of `P` (`n`, `name`)",
        ),
        (
            "rows.sort_by(|a, b| a.n < b.n);",
            "SPX-P201",
            "takes no comparison function",
        ),
    ] {
        let source = format!(
            "record P {{ n: i64, name: string }}\nfn main() {{\n{rows}{sort}\n    println(\"{{}}\", rows.len());\n}}\n"
        );
        let found = match parse(&source, Path::new("first.spx")) {
            Err(error) => vec![error],
            Ok(program) => verify::verify(&program),
        };
        let row = (found.iter().find(|row| row.severity.is_error()))
            .unwrap_or_else(|| panic!("accepted: {sort}"));
        assert_eq!(row.code, code, "{sort}: {row}");
        assert!(
            row.help.as_deref().unwrap_or_default().contains(form),
            "{sort}: {row}"
        );
    }
}

/// A case may list types without names; its values are `value`, or `first` to
/// `fourth`, and a literal in a pattern is a condition of the arm.
#[test]
fn a_variant_case_lists_its_types() {
    let source = r#"module m;
@id("m.token")
variant Token {
    @id("m.token.number")
    Number(i64),
    @id("m.token.symbol")
    Symbol(char),
    @id("m.token.span")
    Span(i64, i64),
    @id("m.token.end")
    End,
}
fn show(t: Token) -> i64 {
    match t {
        Token::Symbol('+' | '-') => 1,
        Token::Symbol(_) => 2,
        Token::Span(-1, b) if b > 5 || b == 3 => 3,
        Token::Span(a, _) => a,
        Token::Number(3) => 5,
        Token::Number(n) => n,
        Token::End => 0,
    }
}
fn main() {
    println("{} {} {}", show(Token::Symbol('-')), show(Token::Symbol('x')), show(Token::End));
    println("{} {} {}", show(Token::Span(-1, 3)), show(Token::Span(-1, 4)), show(Token::Span(9, 6)));
    let t = Token::Number(4);
    if let Token::Number(n) = t { println("{} {}", n, show(Token::Number(3))); }
}
"#;
    default_prints(source, 0, "1 2 0\n3 -1 9\n4 5\n");
    let text = canonical(source);
    default_prints(&text, 0, "1 2 0\n3 -1 9\n4 5\n");
    for part in [
        "@id(\"m.token.number.value\")",
        "@id(\"m.token.span.second\")",
        "Token::Number { value: 4 }",
        "if _part1 == '+' || _part1 == '-' =>",
    ] {
        assert!(text.contains(part), "{part}\n{text}");
    }
    // Names in the list, and another number of values, stay refused.
    for (case, value, code) in [
        ("Number(n: i64)", "Token::Number { n: 1 }", "SPX-P106"),
        ("Number(i64)", "Token::Number(1, 2)", "SPX-P202"),
    ] {
        let source = format!(
            "variant Token {{ {case}, End }}\nfn main() {{\n    let t = {value};\n    \
             println(\"{{}}\", 1);\n}}\n"
        );
        let error = parse(&source, Path::new("first.spx")).unwrap_err();
        assert_eq!(error.code, code, "{error}");
    }
}

/// `let Some(n) = v else { return Err(…); };` in a function whose result owns
/// data: one path runs, and the value is read once.
#[test]
fn a_missing_value_leaves_with_an_owned_result() {
    let source = r#"module m;
@id("m.pair")
fn pair(a: borrow str, b: borrow str) -> Result<i64, string> {
    let Some(n) = string_to_i64(a) else { return Err("bad a"); };
    if n < 0 { return Err("negative"); }
    let Some(k) = string_to_f64(b) else { println("no {}", b); return Err("bad b"); };
    Ok(n * k as i64)
}
@id("m.found")
fn found(n: i64) -> Option<char> { if n > 1 { Some('x') } else { None } }
@id("m.list")
fn list(n: i64) -> Vec<char> {
    match found(n) {
        None => [],
        Some(c) => { let twice: Vec<char> = [c, c]; twice },
    }
}
fn show(a: borrow str, b: borrow str) {
    match pair(a, b) { Ok(n) => println("{} {:.1}", n, n as f64 / 2.0), Err(m) => println("{}", m), }
}
fn main() {
    show("5", "3");
    show("x", "3");
    show("-5", "3");
    show("5", "y");
    println("{} {}", list(1).len(), list(2).len());
    let Some(n) = string_to_i64("7") else { return; };
    let half = n * 3;
    println("{:.2}", half as f64 / 2.0);
}
"#;
    let shown = "15 7.5\nbad a\nnegative\nno y\nbad b\n0 2\n10.50\n";
    default_prints(source, 0, shown);
    default_prints(&canonical(source), 0, shown);
}

/// A refused method on a text is the first thing refused, not a later read of
/// what it would give.
#[test]
fn a_refused_text_method_is_refused_where_it_stands() {
    let body = r#"    let raw = " a = 1 ";
    let line = raw.trim();
    let parts = line.split("=");
    println("[{}] [{}]", parts[0], parts[1]);"#;
    let (code, help) = refused(body);
    assert_eq!(code, "SPX-T203");
    assert!(help.contains("string_trim("), "{help}");
    prints(
        &body.replace("raw.trim()", "string_trim(raw)"),
        "[a ] [ 1]\n",
    );
}

#[test]
fn a_list_is_copied_and_a_macro_is_a_list() {
    let text = prints(
        r#"    let mut v = vec![3, 1, 2];
    let before = v.clone();
    v.sort();
    let names = ["b", "a"];
    let mut more = names.clone();
    more.push("c");
    let mut zeros = vec![0; v.len() + 1];
    zeros[1] += 5;
    println("{} {} {}", before[0], v[0], zeros[1]);
    println("{} {} {}", names.len(), more.len(), more[1]);
    let digit = 7;
    println("{}", ('0' as u8 + digit as u8) as char);"#,
        "3 1 5\n2 3 a\n7\n",
    );
    assert!(text.contains("vec_copied_i64(v)"), "{text}");
    assert!(text.contains("vec_copied_string(names)"), "{text}");
}

/// `fmt` writes these forms back as they were written: no generated name, no
/// provided function and no `0` at the end of a loop body is left.
#[test]
fn fmt_keeps_the_forms_of_a_first_try() {
    let path = Path::new("first.spx");
    let lines = [
        "    let mut items = [];",
        "    for line in data.split(\"\\n\") {",
        "        let (name, c) = line.split(\",\");",
        "        items.push(name + \":\" + c);",
        "    let mut g = [[0; 3]; 2];",
        "    g[1][2] = 7;",
        "    g[0][1] += g[1][2];",
        "    let flags = [false; 4];",
        "    for (i, (x, y)) in a.zip(b).enumerate() {",
        "    for (x, y) in a.zip(b) {",
        "    for (i, x) in a.enumerate() {",
        "    s += (max(3, 9) + min(s, 2) + abs(0 - 4) + i64(\"5\"));",
    ];
    let body = format!(
        "    let data = \"tea,3\\nmilk,2\";\n{}\n{}\n{}\n    }}\n{}\n{}\n{}\n{}\n    \
         let a = [1, 2, 3];\n    let b = [10, 20, 30];\n    let mut s = 0;\n{}\n        \
         s += i * (x + y);\n    }}\n{}\n        s += x + y;\n    }}\n{}\n        s += i * x;\n    }}\n{}\n    \
         println(\"{{s}} {{}} {{}} {{}}\", g[0][1], flags.len(), items.len());",
        lines[0], lines[1], lines[2..4].join("\n"), lines[4], lines[5], lines[6], lines[7],
        lines[8], lines[9], lines[10], lines[11]
    );
    let source = program(&body);
    let explicit = canonical(&source);
    assert!(explicit.contains("list_fits_names("), "{explicit}");
    let short = semaprax::formatted(&source, path).unwrap();
    // The empty list keeps the type that `fmt` found for it.
    for line in &lines[1..] {
        assert!(short.contains(&format!("{line}\n")), "{line}\n{short}");
    }
    assert!(!short.contains("_if"), "{short}");
    assert!(
        !short.contains("\nfn vec_filled") && !short.contains("\n        0\n"),
        "{short}"
    );
    assert_eq!(semaprax::formatted(&short, path).unwrap(), short);
    assert_eq!(semaprax::formatted(&explicit, path).unwrap(), short);
    assert_eq!(format::canonical(&parse(&short, path).unwrap()), explicit);
}

/// Element writes, casts, a method on a text literal, an empty list, a plain
/// loop and plain sizes: `fmt` gives back the text that was written.
#[test]
fn fmt_gives_back_what_a_first_try_wrote() {
    let path = Path::new("first.spx");
    let source = program(
        "    let mut counts = [0; 6];\n    let seed = 14;\n    counts[seed % 6] += 1;\n    \
         counts[2] = 9;\n    let c = 'a';\n    let code = c as i64;\n    \
         let next = (code + 1) as char;\n    let bar = \"#\".repeat(3);\n    \
         let mut seen = [];\n    for i in 0..counts.len() {\n        seen.push(counts[i]);\n    }\n    \
         for value in seen {\n        println(\"{value}\");\n    }\n    \
         println(\"{code} {next} {bar}\");",
    );
    let explicit = canonical(&source);
    assert!(explicit.contains("vec_set<i64>(counts, "), "{explicit}");
    // `fmt` leaves the derived `uses` out.
    let short = source.replace("    uses { process.stdout.write }\n", "");
    assert_eq!(semaprax::formatted(&source, path).unwrap(), short);
    assert_eq!(semaprax::formatted(&explicit, path).unwrap(), short);
}

/// A constant and an `else if`: `fmt` writes both back, the constant with
/// every use of it.
#[test]
fn fmt_writes_back_a_constant_and_an_else_if() {
    let path = Path::new("first.spx");
    let source = "module m;\n\npermit { process.stdout.write }\n\nconst LIMIT: i64 = 5;\n\n\
        fn grade(n: i64) -> i64\n{\n    \
        if n > LIMIT { 2 } else if n == LIMIT { 1 } else { 0 }\n}\n\n\
        @id(\"m.main\")\nfn main() -> i64\n    uses { process.stdout.write }\n{\n    \
        println(\"{}\", grade(7) + LIMIT);\n    0\n}\n";
    let explicit = canonical(source);
    assert!(
        explicit.contains("fn LIMIT() -> i64\n{\n    5\n}"),
        "{explicit}"
    );
    assert!(
        explicit.contains("} else { if n == LIMIT() {"),
        "{explicit}"
    );
    let short = semaprax::formatted(source, path).unwrap();
    assert!(short.contains("const LIMIT: i64 = 5;"), "{short}");
    assert!(
        short.contains("if n > LIMIT { 2 } else if n == LIMIT { 1 } else { 0 }"),
        "{short}"
    );
    assert!(short.contains("grade(7) + LIMIT)"), "{short}");
    assert_eq!(semaprax::formatted(&explicit, path).unwrap(), short);
    assert_eq!(semaprax::formatted(&short, path).unwrap(), short);
}

/// A field of an element, a `pop` as a value and under `if let`, and what
/// stands after a `pop`: `fmt` writes them back.
#[test]
fn fmt_writes_back_fields_of_elements_and_pops() {
    let path = Path::new("first.spx");
    let lines = [
        "    let mut teams: Vec<Team> = [];",
        "    teams.push(Team { name: \"red\", points: 1 });",
        "    teams.push(Team { name: \"blue\", points: 2 });",
        "    for i in 0..2 {",
        "        teams[i].points += i + 3;",
        "    }",
        "    println(\"{} {}\", teams[0].name, teams[1].points);",
        "    let mut stack = [7, 8];",
        "    let top = stack.pop().unwrap_or(0);",
        "    if let Some(next) = stack.pop() {",
        "        println(\"{next}\");",
        "    }",
        "    let c = 'x';",
        "    println(\"{c} {top} {}\", stack.len() as i64 - 1);",
    ];
    let source = format!(
        "module m;\n\npermit {{ process.stdout.write }}\n\nrecord Team {{\n    name: string,\n    \
         points: i64,\n}}\n\n@id(\"m.main\")\nfn main() -> i64\n    \
         uses {{ process.stdout.write }}\n{{\n{}\n    0\n}}\n",
        lines.join("\n")
    );
    let explicit = canonical(&source);
    assert!(
        explicit.contains("vec_field<Team>(teams, 0usize, \"name\")"),
        "{explicit}"
    );
    assert!(
        explicit.contains("stack = vec_pop<i64>(stack); _if"),
        "{explicit}"
    );
    let short = semaprax::formatted(&source, path).unwrap();
    let branch = format!("{} {} }}", lines[9], lines[10].trim());
    for line in [lines[4], lines[6], lines[8], &branch, lines[13]] {
        assert!(short.contains(&format!("\n{line}\n")), "{line}\n{short}");
    }
    assert_eq!(semaprax::formatted(&explicit, path).unwrap(), short);
    assert_eq!(semaprax::formatted(&short, path).unwrap(), short);
}

#[test]
fn two_lists_are_equal_by_their_elements() {
    let text = prints(
        r#"    let a = [1, 2, 3];
    let mut b = vec![1, 2, 3];
    println("{} {}", a == b, a != b);
    b.push(4);
    println("{} {} {}", a == b, a == [1, 2, 3], [1, 2, 4] == a);
    let sizes: Vec<usize> = [1usize, 2usize];
    let halves: Vec<f64> = [0.5, 1.5];
    println("{} {}", sizes == [1usize, 2usize], halves != [0.5, 1.5]);
    let line = "x,y";
    let names = ["x", "y"];
    let mut hits = 0;
    for i in 0..3 {
        if names == line.split(",") && a == [i, 2, 3] { hits += 1; }
    }
    let empty: Vec<i64> = [];
    println("{} {} {} {}", hits, empty == [], a != [], names.len());"#,
        "true false\nfalse true false\ntrue false\n1 true true 2\n",
    );
    assert!(text.contains("vec_equal_i64(a, b)"), "{text}");
    assert!(text.contains("!vec_equal_i64(a, b)"), "{text}");
}

#[test]
fn a_test_compares_two_lists() {
    let source = "module m;\n\n@id(\"m.twice\")\nfn twice(n: i64) -> Vec<i64> { [n, n] }\n\n\
                  @id(\"m.test_twice\")\nfn test_twice() -> i64 { assert_eq(twice(2), [2, 2]); \
                  assert(twice(1) != twice(2)); 0 }\n\n@id(\"m.main\")\nfn main() -> i64 { test_twice() }\n";
    let text = canonical(source);
    assert!(text.contains("vec_equal_i64("), "{text}");
    default_prints(source, 0, "");
}

#[test]
fn lists_of_other_elements_stay_refused() {
    let lists = "in a function body `a == b` compares two lists of";
    refusals(&[
        (
            "    let a: Vec<Vec<i64>> = [[1]];\n    let b: Vec<Vec<i64>> = [[1]];\n    if a == b { println(\"x\"); }",
            "SPX-T207",
            lists,
        ),
        (
            "    let a = [(1, 2)];\n    let b = [(1, 2)];\n    if a == b { println(\"x\"); }",
            "SPX-T207",
            lists,
        ),
    ]);
}

#[test]
fn a_field_stands_in_the_middle_or_is_filled() {
    let body = r#"    let name = "é";
    let n = -42;
    let x = 2.5;
    println("[{:^4}] [{:^5}] [{:^2}] [{:^9.2}]", name, n, 12345, x);
    println("[{name:*^4}] [{:-^30}]", " Report ");
    println("[{:.<8}] [{:0>5}] [{:=>6.1}]", "Total", 7, x);"#;
    let text = prints(
        body,
        "[ é  ] [ -42 ] [12345] [  2.50   ]\n[*é**] [----------- Report -----------]\n\
         [Total...] [00007] [===2.5]\n",
    );
    assert!(!text.contains("{:"), "{text}");
    let path = Path::new("first.spx");
    let short = semaprax::formatted(&program(body), path).unwrap();
    for kept in ["{:^4}", ":*^4}", "{:-^30}", "{:.<8}", "{:0>5}", "{:=>6.1}"] {
        let named = kept.replace("{:", ":");
        assert!(
            short.contains(kept) || short.contains(&named),
            "{kept}\n{short}"
        );
    }
    assert_eq!(semaprax::formatted(&text, path).unwrap(), short);
    refusals(&[
        ("    println(\"{:8}\", 1);", "SPX-T204", "`{:^8}`"),
        ("    println(\"{:é^8}\", 1);", "SPX-T204", "`{:-^8}`"),
    ]);
}

/// Tuples: `fmt` writes back the values and the types, and no declaration of
/// the record that stands for them.
#[test]
fn fmt_writes_back_tuples() {
    let path = Path::new("first.spx");
    let source = "module m;\n\npermit { process.stdout.write }\n\n\
        fn low_high(a: i64, b: i64) -> (i64, i64)\n{\n    \
        if a < b { (a, b) } else { (b, a) }\n}\n\n\
        @id(\"m.main\")\nfn main() -> i64\n    uses { process.stdout.write }\n{\n    \
        let scores = [(2, 1), (0, 3)];\n    let (a, b) = scores[1];\n    \
        let (low, high) = low_high(a, b);\n    println(\"{low} {high}\");\n    0\n}\n";
    let explicit = canonical(source);
    assert!(explicit.contains("record TupleI64I64 {"), "{explicit}");
    assert!(
        explicit.contains("TupleI64I64 { first: 2, second: 1 }"),
        "{explicit}"
    );
    // `fmt` leaves the derived `uses` out.
    let short = source.replace("    uses { process.stdout.write }\n", "");
    assert_eq!(semaprax::formatted(source, path).unwrap(), short);
    assert_eq!(semaprax::formatted(&explicit, path).unwrap(), short);
}
