//! Everyday text spellings (#3002): `string_to_upper`, `string_to_lower`,
//! `string_from_f64`, an `f64` value of `string_format`, `eprintln` and
//! `grid[r][c]` print the same bytes on the interpreter, native C11 and the web
//! package, and `fmt` prints the operations they spell.

use super::{calls, default_prints, engines, main_calls, main_with, printing, prints, run};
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
fn float_text_is_the_shortest_on_every_engine() {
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
    assert!(text.contains("f64_shortest_text(third)"), "{text}");
    assert_eq!(text.matches("fn f64_shortest_text(").count(), 1, "{text}");
    prints(
        &source,
        0,
        "mean=7.5 n=3\n0.6666666666666666 -2.25 0.30000000000000004\n1234567.0 -4e-07 3.9999999\n\
         1e-06 0.9999995 12.3456\n",
    );
}

#[test]
fn a_format_precision_rounds_half_up_on_every_engine() {
    let source = printing(
        "    let total = 19.99;\n    println(string_format(\"{:.2} EUR, {{{}}}\", total, 3));\n    \
         println(string_format(\"{:.2} {:.2} {:.2} {:.2}\", 2.675, 0.125, -0.004, 9.999));\n    \
         println(string_format(\"{:.0} {:.0} {:.1} {:.9}\", 2.5, -0.4, 7.04, 1.0 / 3.0));\n    \
         println(string_format(\"{:.2} {}\", 1234.5, total));\n    0",
    );
    let text = canonical(&source);
    assert!(!text.contains("{:"), "{text}");
    prints(
        &source,
        0,
        "19.99 EUR, {3}\n2.67 0.12 -0.00 10.00\n2 -0 7.0 0.333333333\n1234.50 19.99\n",
    );
}

#[test]
fn a_format_width_pads_on_every_engine() {
    let source = printing(
        "    let name = \"é\";\n    let n = -42;\n    let x = -2.5;\n    \
         println(string_format(\"[{:>4}] [{:<5}] [{:06}] [{:>2}]\", name, n, n, 12345));\n    \
         println(string_format(\"[{:>8.2}] [{:<8.1}] [{:08.2}] [{:>10}]\", x, x, x, x));\n    0",
    );
    canonical(&source);
    prints(
        &source,
        0,
        "[   é] [-42  ] [-00042] [12345]\n[   -2.50] [-2.5    ] [-0002.50] [      -2.5]\n",
    );
}

/// Seventeen decimals show the value an `f64` holds, by its exact value.
#[test]
fn a_field_has_up_to_seventeen_decimals() {
    let source = printing(
        "    let x = 0.1;\n    let y = 2.675;\n    let z = -1234567.0625;\n    \
         println(string_format(\"{:.10} {:.17}\", x, x));\n    \
         println(string_format(\"{:.15} {:.17}\", y, y));\n    \
         println(string_format(\"[{:>28.17}] {:.12}\", z, z));\n    0",
    );
    canonical(&source);
    prints(
        &source,
        0,
        "0.1000000000 0.10000000000000001\n\
         2.675000000000000 2.67499999999999982\n\
         [  -1234567.06250000000000000] -1234567.062500000000\n",
    );
}

/// A precision asserts an `f64`, so a value whose type the source does not
/// spell is admitted, and another known type is refused.
#[test]
fn a_refused_format_field_lists_the_fields() {
    for (template, value) in [
        ("{:.2f}", "1.5"),
        ("{:.18}", "1.5"),
        ("{:?}", "1"),
        ("{name}", "1"),
        ("{:8}", "1"),
        ("{:.2}", "1"),
        ("{:08}", "\"a\""),
    ] {
        let source = printing(&format!(
            "    println(string_format(\"{template}\", {value}));\n    0"
        ));
        let program = parse(&source, Path::new("everyday.spx")).unwrap();
        let found = verify::verify(&program);
        let refused = found
            .iter()
            .find(|item| item.code == "SPX-T204")
            .unwrap_or_else(|| panic!("{template}: {found:?}"));
        let help = refused.help.as_deref().unwrap_or_default();
        assert!(help.contains("`{:.2}`"), "{template}: {help}");
        assert!(help.contains("(0 to 17)"), "{template}: {help}");
    }
    let field = printing(
        "    let item = Item { price: 2.0 };\n    println(string_format(\"{:.2}\", item.price));\n    0",
    )
    .replacen(
        "@id(",
        "@id(\"p.item\")\nrecord Item {\n    @id(\"p.item.price\")\n    price: f64,\n}\n\n@id(",
        1,
    );
    prints(&field, 0, "2.00\n");
}

/// Every finite `f64` prints its digits, and NaN and the infinities have a text
/// (#3032; from 2^63 on each failed with `semaprax.convert.v1`).
#[test]
fn a_float_of_any_size_has_a_text_on_every_engine() {
    let source = printing(
        "    let big = 1.0e20;\n    println(string_format(\"[{:.2}] [{:.0}] [{}]\", big, -big, big));\n    \
         println(string_format(\"[{:>24.1}] [{:<23.0}] [{:024.0}]\", big, big, -big));\n    \
         let edge = 9223372036854775808.0;\n    \
         println(string_from_f64(edge) + \" \" + string_from_f64(-edge));\n    \
         println(string_format(\"{:.1} {:.9}\", 9007199254740992.0, 9007199254740991.0));\n    \
         println(string_format(\"{:.0}\", 1.7976931348623157e308));\n    \
         let nan = f64_sqrt(-1.0);\n    let up = 1.0 / 0.0;\n    \
         println(string_format(\"{:.2} {:.0} {}\", nan, up, -up));\n    \
         println(string_format(\"[{:>5.1}] [{:<4}] [{:06.2}]\", nan, up, -up));\n    0",
    );
    canonical(&source);
    let largest = "17976931348623157081452742373170435679807056752584499659891747\
                   68031572607800285387605895586327668781715404589535143824642343\
                   21326889464182768467546703537516986049910576551282076245490090\
                   38932894407586850845513394230458323690322294816580855933212334\
                   8274797826204144723168738177180919299881250404026184124858368";
    prints(
        &source,
        0,
        &format!(
            "[100000000000000000000.00] [-100000000000000000000] [1e+20]\n\
             [ 100000000000000000000.0] [100000000000000000000  ] [-00100000000000000000000]\n\
             9.223372036854776e+18 -9.223372036854776e+18\n\
             9007199254740992.0 9007199254740991.000000000\n{largest}\n\
             NaN inf -inf\n[  NaN] [inf ] [-00inf]\n"
        ),
    );
}

/// The text is the decimal number nearest to the exact value, and a tie goes to
/// the even digit, as Python prints it. `0.615`, `1.005` and `2.675` name
/// an `f64` a little smaller, though `0.615 * 100.0` is `61.5`; `f64_round_to`
/// agrees.
#[test]
fn a_tie_rounds_to_the_even_digit_on_every_engine() {
    let source = printing(
        "    println(string_format(\"{:.0} {:.0} {:.0} {:.0}\", 0.5, 1.5, 2.5, -2.5));\n    \
         println(string_format(\"{:.1} {:.1} {:.2} {:.2}\", 0.25, -0.75, 0.125, 0.375));\n    \
         println(string_format(\"{:.2} {:.2} {:.0}\", 0.615, 2.675, 4503599627370497.5));\n    \
         println(string_format(\"{:.2} {:.1} {:.3} {:.9}\", 1.005, -0.15, 1.0005, 0.0000000005));\n    \
         println(string_format(\"{:.0} {:.0}\", 0.49999999999999994, 0.5000000000000001));\n    \
         let sum = 0.615;\n    \
         println(string_format(\"{:.3} {:.3}\", f64_round_to(sum, 2), f64_round_to(2.675, 2)));\n    \
         println(f64_fixed_text(0.1, 100000000000000000.0));\n    \
         println(string_format(\"{:.0} {:.0} {:.17} {:.2}\", 3.5, 1000000000000001.5, 0.499996185302734375, 34.625));\n    \
         println(string_format(\"{:.2} {:.0}\", f64_round_to(0.125, 2), f64_round_to(-3.5, 0)));\n    \
         println(string_format(\"{:.2} {:.0} {:.2} {:07.2} {:>6.1}\", -0.0, -0.5, 0.0, -0.001, f64_round_to(-0.04, 1)));\n    0",
    );
    prints(
        &source,
        0,
        "0 2 2 -2\n0.2 -0.8 0.12 0.38\n0.61 2.67 4503599627370498\n\
         1.00 -0.1 1.000 0.000000001\n0 1\n0.610 2.670\n0.10000000000000001\n\
         4 1000000000000002 0.49999618530273438 34.62\n0.12 -4\n-0.00 -0 0.00 -000.00   -0.0\n",
    );
}

#[test]
fn eprintln_writes_lines_to_standard_error_on_every_engine() {
    let source = main_with(
        "process.stderr.write, process.stdout.write",
        "",
        "    let name = \"é\";\n    eprintln(\"warn \" + string_from_str(string_as_str(name)));\n    println(\"out\");\n    \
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
    // Output effects are implied in source, and explicit in the graph.
    let implied = printing("    eprintln(\"x\");\n    0");
    let explicit = canonical(&implied);
    assert!(
        explicit.contains("permit { process.stderr.write, process.stdout.write }"),
        "{explicit}"
    );
    assert!(
        explicit.contains("uses { process.stderr.write, process.stdout.write }"),
        "{explicit}"
    );
    let missing = printing("    let input = stdin_read();\n    0");
    assert!(codes(&missing).iter().any(|code| code == "SPX-E102"));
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
    super::toolkit_refuses(&source);
    super::default_prints(&source, 0, "423\n");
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
            "shortest text",
        ),
        ("    eprintln(4, 5);\n    0", "eprintln", "standard error"),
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

#[test]
fn a_local_before_a_block_remains_visible_only_in_its_enclosing_scope() {
    let source = printing(
        r#"    let text = "a";
    { 0 };
    { for c in text { 0 } 0 };
    0"#,
    );
    canonical(&source);
    let hidden = source.replace("let text = \"a\";", "{ let text = \"a\"; 0 };");
    assert!(codes(&hidden).iter().any(|code| code == "SPX-T202"));
}

/// `[]` is a list where a row, an argument or a pushed value shows its type.
#[test]
fn an_empty_list_takes_the_type_of_its_place() {
    let source = main_with(
        "process.stdout.write",
        "@id(\"p.size\")\nfn size(items: borrow Vec<f64>, more: own Vec<string>) -> usize\n{\n    \
         vec_len<f64>(items) + vec_len<string>(more)\n}\n",
        "    let fixed: Vec<Vec<i64>> = [[], [2, 3], []];\n    \
         let mut grid: Vec<Vec<i64>> = [];\n    for row in fixed { grid.push(row); }\n    grid.push([]);\n    \
         grid.push([4]);\n    let shown = [[1.5], []];\n    \
         println(\"{grid.len()} {shown.len()}\");\n    let sizes = (size([], []), size([1.0], []));\n    println(\"{sizes.0} {sizes.1}\");\n    \
         for row in grid { print(\"{row.len()} \"); }\n    println(\"\");\n    0",
    );
    canonical(&source);
    default_prints(&source, 0, "5 2\n0 1\n0 2 0 0 1 \n");
}

/// `1e21` is a floating-point number, with or without a sign.
#[test]
fn an_exponent_makes_a_number_with_a_point() {
    let source =
        printing("    let (a, b, c, d) = (1e3, 2E-3, 1e21, 5e+0f64);\n    println(\"{a} {b} {c} {d}\");\n    println(1e2 + 0.5);\n    0");
    assert!(canonical(&source).contains("1000.0"));
    prints(&source, 0, "1000.0 0.002 1e+21 5.0\n100.5\n");
}

/// A missing key says what is missing on both engines.
#[test]
fn a_missing_key_is_named_as_one() {
    let source = printing(
        "    let mut m = map_new<string, i64>(4usize);\n    m[\"a\"] = 1;\n    println(m[\"b\"]);\n    0",
    );
    for native in engines() {
        let (status, stdout, stderr) = run(&source, native);
        assert_eq!((status, stdout.as_str()), (Some(1), ""), "{stderr}");
        assert!(stderr.contains("the map has no such key"), "{stderr}");
    }
}

/// An ordinary long loop runs without `--max-steps`.
#[test]
fn a_million_calls_fit_the_default_budget() {
    let source = main_with(
        "process.stdout.write",
        "@id(\"p.go\")\nfn go(n: i64, sum: i64) -> i64\n{\n    \
         if n == 0 { sum } else { go(n - 1, sum + n) }\n}\n",
        "    println(go(1000000, 0));\n    0",
    );
    assert_eq!(
        run(&source, false),
        (Some(0), "500000500000\n".to_owned(), String::new())
    );
}

/// `grid[i]` as a value is a copy of the row, its length is read in place, and a
/// change of a row replaces it.
#[test]
fn a_row_of_a_nested_list_is_an_ordinary_value() {
    let source = main_with(
        "process.stdout.write",
        "@id(\"p.total\")\nfn total(items: borrow Vec<i64>) -> i64\n{\n    let mut sum = 0;\n    \
         for item in items { sum += item; }\n    sum\n}\n",
        "    let mut grid: Vec<Vec<i64>> = [[3, 1], [], [2]];\n    \
         println(\"{grid[0].len()} {grid[1].is_empty()} {total(grid[0])}\");\n    \
         let row = grid[0];\n    grid[0].push(5);\n    grid[0].sort();\n    grid[1].push(9);\n    \
         grid[2].pop();\n    println(\"{row.len()} {row[0]} {grid[0][0]} {grid[0].len()}\");\n    \
         println(\"{grid[1][0]} {grid[2].len()}\");\n    println(grid[1] == [9]);\n    \
         for item in grid[0] { print(\"{item} \"); }\n    println(\"\");\n    0",
    );
    let text = canonical(&source);
    assert!(
        text.contains("vec_row_len<Vec<i64>>(grid, 0usize)"),
        "{text}"
    );
    default_prints(&source, 0, "2 true 4\n2 3 1 3\n9 0\ntrue\n1 3 5 \n");
}

/// A text field makes this an owned row. Its numeric field is read in place
/// even when evaluating the index changes a previous operand (#3196).
#[test]
fn a_row_index_write_keeps_the_left_operand_in_a_hot_loop() {
    let source = r#"module test.index;
@id("r") record Row { @id("r.n") n: i64, @id("r.s") s: string, }
@id("app.main")
fn main() -> i64 {
    let rows: Vec<Row> = [Row { n: 1, s: "a" }];
    let mut x = 1;
    let mut hits = 0;
    let mut sum = 0;
    let mut i = 0;
    while i < 20 {
        x = 1;
        if x == rows[{ x = 2; 0usize }].n { hits += 1; }
        sum += x + rows[{ x = 3; 0usize }].n;
        i += 1;
        0
    }
    hits * 1000 + sum * 10 + x
}
"#;
    let text = canonical(source);
    assert_eq!(text.matches("vec_field<Row>").count(), 2, "{text}");
    // All twenty comparisons succeed, each sum adds 2 + 1 and x ends at 3.
    default_prints(source, 20_603, "");
}

/// The same for a row that is a record with a text.
#[test]
fn a_record_of_a_list_is_an_ordinary_value() {
    let source = main_with(
        "process.stdout.write",
        "@id(\"p.P\")\nrecord P { name: string, n: i64 }\n@id(\"p.show\")\n\
         fn show(p: borrow P) -> string\n{\n    f\"{p.name}{p.n}\"\n}\n",
        "    let mut ps: Vec<P> = [P { name: \"a\", n: 1 }, P { name: \"b\", n: 2 }];\n    \
         let first = ps[0];\n    ps[0] = ps[1] with { n: 7 };\n    \
         println(\"{first.name} {show(ps[0])} {show(first)} {ps[1].n}\");\n    0",
    );
    canonical(&source);
    default_prints(&source, 0, "a b7 a1 2\n");
}

/// `f"…"` is `string_format("…")` wherever a text is made.
#[test]
fn a_prefixed_text_takes_its_values() {
    let source = printing(
        "    let n = 4;\n    let p = 3.14159;\n    let mut names: Vec<string> = [f\"w{n}\"];\n    \
         names.push(f\"p{n + 1}\");\n    let mut all = f\"{names[0]}, {names[1]}\";\n    \
         all += f\" {p:.2}\";\n    println(all);\n    println(f\"{n}é{n}\");\n    \
         println(f\"plain {{n}}\");\n    let f = 2;\n    println(f\"{f}\");\n    0",
    );
    let text = canonical(&source);
    assert!(
        !text.contains("f\"") || text.contains("string_format("),
        "{text}"
    );
    default_prints(&source, 0, "w4, p5 3.14\n4é4\nplain {n}\n2\n");
}

/// `for row in grid` visits copies of the rows, forward, backward and with
/// their positions.
#[test]
fn a_loop_visits_the_rows_of_a_nested_list() {
    let source = main_with(
        "process.stdout.write",
        "@id(\"p.sum\")\nfn sum(grid: borrow Vec<Vec<i64>>) -> i64\n{\n    let mut all = 0;\n    \
         for row in grid { for x in row { if x == 9 { continue; } all += x; } }\n    all\n}\n",
        "    let grid = [[1, 2], [], [9, 4]];\n    println(sum(grid));\n    \
         for (i, row) in grid.enumerate() { println(\"{i}: {row.len()}\"); }\n    \
         for row in grid.rev() { if row.is_empty() { break; } println(row[0]); }\n    \
         let mut count = 0;\n    for _ in grid { count += 1; }\n    println(count);\n    0",
    );
    let text = canonical(&source);
    assert!(text.contains("= vec_clone_at<Vec<i64>>(grid, "), "{text}");
    default_prints(&source, 0, "7\n0: 2\n1: 0\n2: 2\n9\n3\n");
}

/// A vector in a row of a list is read where it stands in a larger value.
#[test]
fn a_vector_in_a_row_of_a_list_is_read_in_a_value() {
    let source = main_with(
        "process.stdout.write",
        "@id(\"p.T\")\nrecord T { @id(\"p.T.name\") name: string, @id(\"p.T.points\") points: Vec<i64> }\n@id(\"p.sum\")\n\
         fn sum(items: borrow Vec<i64>) -> i64\n{\n    let mut all = 0;\n    \
         for item in items { all += item; }\n    all\n}\n",
        "    let mut ts: Vec<T> = [T { name: \"a\", points: [1, 2] }, T { name: \"b\", points: [] }];\n    \
         println(\"{ts[0].points[1]} {ts[0].points.len()} {ts[1].points.is_empty()}\");\n    \
         let kept = ts[0].points;\n    ts[1].points.push(7);\n    ts[0] = T { name: \"c\", points: [5] };\n    \
         println(\"{sum(kept)} {ts[0].name} {sum(ts[1].points)}\");\n    \
         for item in ts[0].points { println(item); }\n    let mut grid = [[1], [2]];\n    \
         grid[1] = grid[0];\n    grid[0] = [];\n    println(\"{grid[0].len()} {grid[1][0]}\");\n    0",
    );
    canonical(&source);
    default_prints(&source, 0, "2 2 true\n3 c 7\n5\n0 1\n");
}

/// `rows.sort_by("n")` sorts upwards.
#[test]
fn a_sort_key_without_an_order_sorts_upwards() {
    let source = main_with(
        "process.stdout.write",
        "@id(\"p.Q\")\nrecord Q { name: string, n: i64 }\n",
        "    let mut qs: Vec<Q> = [Q { name: \"b\", n: 1 }, Q { name: \"a\", n: 2 }];\n    \
         qs.sort_by(\"name\");\n    println(qs[0].name);\n    qs.sort_by(\"n:desc,name\");\n    \
         println(qs[0].n);\n    0",
    );
    assert!(canonical(&source).contains("\"n:desc,name:asc\""));
    default_prints(&source, 0, "a\n2\n");
}

/// A list prints as its literal, whatever its elements are.
#[test]
fn a_list_prints_as_its_literal() {
    let source = printing(
        "    let names = [\"a\", \"b, \\\"c\\\"\"];\n    println([1, 2, -3]);\n    println(names);\n    \
         let half = [0.5, 2.0];\n    println(\"{half} {half.len()}\");\n    println([true]);\n    \
         let none: Vec<i64> = [];\n    println(f\"{none}\");\n    println(['x', 'é']);\n    0",
    );
    canonical(&source);
    default_prints(
        &source,
        0,
        "[1, 2, -3]\n[\"a\", \"b, \\\"c\\\"\"]\n[0.5, 2.0] 2\n[true]\n[]\n[x, é]\n",
    );
}

/// A list literal of variant cases shows its element, a generic result the type
/// of the list it came from, and a character changes its case.
#[test]
fn a_literal_and_a_call_show_their_types() {
    let source = main_with(
        "process.stdout.write",
        "@id(\"p.Shape\")\nvariant Shape { Circle { r: f64 }, Square { side: f64 } }\n@id(\"p.area\")\n\
         fn area(shape: Shape) -> f64\n{\n    match shape {\n        \
         Shape::Circle { r } => 3.0 * r * r,\n        Shape::Square { side } => side * side,\n    }\n}\n\
         @id(\"p.last\")\nfn last<T>(items: borrow Vec<T>) -> T\n{\n    items[items.len() - 1]\n}\n",
        "    let shapes = [Shape::Circle { r: 1.0 }, Shape::Square { side: 2.5 }];\n    \
         for shape in shapes { println(area(shape)); }\n    println(last([1.5, 0.5]));\n    \
         let word = \"aZé1\";\n    for c in word { print(c.to_uppercase()); }\n    \
         for c in word { print(c.to_lowercase()); }\n    println(\"\");\n    0",
    );
    canonical(&source);
    default_prints(&source, 0, "3.0\n6.25\n0.5\nAZé1azé1\n");
}

/// `{}`, `Map::new()`, `Vec::new()`, `String::new()` and `{"a": 1}`.
#[test]
fn collections_begin_as_other_languages_write_them() {
    let source = printing(
        "    let mut counts: Map<string, i64> = {};\n    \
         for w in \"the cat the dog\".split(\" \") { counts[w] = counts.get(w).unwrap_or(0) + 1; }\n    \
         println(\"{counts[\\\"the\\\"]} {counts.len()}\");\n    \
         let ages = {\"ann\": 31, \"bob\": 27, \"ann\": 32};\n    \
         println(ages[\"ann\"]);\n    println(ages.get(\"cy\").unwrap_or(-1));\n    \
         let names = {1: \"one\", 2: \"two\"};\n    println(names[2]);\n    \
         let mut seen: Map<i64, bool> = Map::new();\n    seen[4] = true;\n    println(seen[4]);\n    \
         let mut list: Vec<i64> = Vec::new();\n    list.push(3);\n    println(list);\n    \
         let mut text = String::new();\n    text += \"ab\";\n    println(text);\n    0",
    );
    let text = canonical(&source);
    assert!(!text.contains("::new"), "{text}");
    default_prints(&source, 0, "2 3\n32\n-1\ntwo\ntrue\n[3]\nab\n");
}

/// `is_some` and its relatives read a call, a name and a map entry.
#[test]
fn an_outcome_is_tested_where_it_stands() {
    let source = main_with(
        "process.stdout.write",
        "@id(\"p.find\")\nfn find(v: borrow Vec<i64>, k: i64) -> Option<usize>\n{\n    \
         for (i, x) in v.iter().enumerate() { if x == k { return Some(i); } }\n    None\n}\n\
         @id(\"p.word\")\nfn word(n: i64) -> Result<string, string>\n{\n    \
         if n > 0 { Ok(\"yes\") } else { Err(\"no\") }\n}\n",
        "    let v = [4, 5];\n    println(find(v, 5).is_some());\n    println(find(v, 9).is_none());\n    \
         println(word(1).is_ok());\n    let w = word(0);\n    println(w.is_err());\n    \
         println(match own w { Ok(t) => t, Err(e) => e });\n    let m = {\"a\": 1};\n    \
         println(m.get(\"b\").is_none());\n    0",
    );
    canonical(&source);
    default_prints(&source, 0, "true\ntrue\ntrue\ntrue\nno\ntrue\n");
}

#[test]
fn a_nested_list_prints_as_its_literal() {
    let source = printing(
        "    let grid = [[1, 2], [3]];\n    println(grid);\n    \
         let parts: Vec<Vec<f64>> = [[], [1.5]];\n    println(\"{parts}\");\n    0",
    );
    canonical(&source);
    default_prints(&source, 0, "[[1, 2], [3]]\n[[], [1.5]]\n");
}

/// A pattern of a declared variant shows the types of the names it binds.
#[test]
fn a_payload_of_a_declared_case_has_its_type() {
    let source = main_with(
        "process.stdout.write",
        "@id(\"p.S\")\nvariant S { @id(\"p.S.A\") A { @id(\"p.S.A.r\") r: f64, @id(\"p.S.A.c\") c: char }, \
         @id(\"p.S.B\") B { @id(\"p.S.B.n\") n: usize } }\n\
         @id(\"p.f\")\nfn f(s: S) -> i64\n{\n    match s {\n        \
         S::A { r, c } => r as i64 + c as i64,\n        S::B { n: size } => size as i64,\n    }\n}\n",
        "    println(f(S::A { r: 2.5, c: 'a' }));\n    println(f(S::B { n: 7usize }));\n    0",
    );
    canonical(&source);
    default_prints(&source, 0, "99\n7\n");
}

/// Behind `if … { return …; }` an entry, a cell, a field of a row and a `pop`
/// are written as before it.
#[test]
fn a_collection_changes_behind_a_guard_that_returns() {
    let source = main_with(
        "process.stdout.write",
        "@id(\"p.i\")\nrecord Item { @id(\"p.i.n\") name: string, @id(\"p.i.q\") qty: i64 }\n\
         @id(\"p.changed\")\nfn changed(x: i64) -> i64\n{\n    if x > 5 { return x; }\n    \
         let mut seen = {\"a\": 1};\n    let mut grid = [[1, 2], [3]];\n    \
         let mut rows = [Item { name: \"k\", qty: 1 }];\n    let mut list = [4, 5];\n    \
         seen[\"b\"] = x;\n    grid[0][1] = x;\n    rows[0].qty = x;\n    \
         let last = list.pop().unwrap();\n    \
         seen[\"b\"] * 1000 + grid[0][1] * 100 + rows[0].qty * 10 + last - list[0]\n}\n",
        "    println(changed(9));\n    println(changed(3));\n    0",
    );
    canonical(&source);
    default_prints(&source, 0, "9\n3331\n");
}

/// A function may build its result in a local of its own name, and another may
/// keep the result under that name.
#[test]
fn a_call_keeps_its_result_beside_a_local_of_its_name() {
    let source = main_with(
        "process.stdout.write",
        "@id(\"p.names\")\nfn names() -> Vec<string>\n{\n    let mut names = [\"a\"];\n    \
         names.push(\"b\");\n    names\n}\n",
        "    let names = names();\n    for name in names { println(name); }\n    println(names[1]);\n    0",
    );
    canonical(&source);
    default_prints(&source, 0, "a\nb\nb\n");
}

/// The payload of an `Option` or a `Result` prints where the source shows its
/// type, and the next arm that binds the same name does not take that type.
#[test]
fn a_payload_of_an_option_prints() {
    let source = main_with(
        "process.stdout.write",
        "@id(\"p.half\")\nfn half(n: i64) -> Option<f64>\n{\n    \
         if n > 0 { Some(n as f64 / 2.0) } else { None }\n}\n\
         @id(\"p.mark\")\nfn mark(n: i64) -> Result<char, i64>\n{\n    \
         if n > 0 { Ok('y') } else { Err(n) }\n}\n",
        "    let mut marks: Vec<Option<char>> = [None; 2];\n    marks[0] = Some('x');\n    \
         match half(5) { Some(x) => println(\"half {}\", x), None => println(\"none\"), }\n    \
         match marks[0] { Some(x) => println(\"mark {}\", x), None => println(\"none\"), }\n    \
         for n in 0..2 {\n        match mark(n) {\n            Ok(x) => println(\"ok {}\", x),\n            \
         Err(x) => println(\"err {}\", x),\n        }\n    }\n    0",
    );
    canonical(&source);
    default_prints(&source, 0, "half 2.5\nmark x\nerr 0\nok y\n");
}

/// Only a name visible at the call can shadow a captured print (#3181).
#[test]
fn captured_print_names_outside_the_call_keep_the_field() {
    for (module, unrelated) in [
        ("println", ""),
        ("scope.println", ""),
        (
            "scope",
            "@id(\"other\") fn other() -> i64 { let println = 2; println }",
        ),
        (
            "scope",
            "@id(\"other\") fn other(println: i64) -> i64 { println }",
        ),
        (
            "scope",
            "@id(\"row\") record Row { @id(\"row.line\") println: i64, }",
        ),
    ] {
        let source = format!(
            "module {module};\n{unrelated}\n@id(\"main\") fn main() -> i64 {{
    let n = 7;
    println(\"{{n}}\");
    0
}}\n"
        );
        let explicit = canonical(&source);
        let written = semaprax::formatted(&source, Path::new("everyday.spx")).unwrap();
        assert_eq!(canonical(&written), explicit, "{written}");
        let program = parse(&source, Path::new("everyday.spx")).unwrap();
        let json = graph::to_json(&program).unwrap();
        assert!(json.contains("\"template\":\"{}\""), "{source}\n{json}");
        let expected = (Some(0), "7\n".to_owned(), String::new());
        assert_eq!(run(&source, false), expected, "{source}");
        assert_eq!(run(&explicit, false), expected, "{explicit}");
    }
    let missing = "module println; fn main() -> i64 { println(\"{missing}\"); 0 }";
    assert_eq!(codes(missing), ["SPX-T204"]);
}

#[test]
fn captured_print_names_in_module_paths_keep_each_output_channel() {
    let source = r#"module print.eprint.eprintln.println.string_format;
@id("main") fn main() -> i64 {
    let n = 7;
    print("a{n}");
    println("b{n}");
    eprint("c{n}");
    eprintln("d{n}");
    println(string_format("e{n}"));
    0
}
"#;
    canonical(source);
    let expected = (Some(0), "a7b7\ne7\n".to_owned(), "c7d7\n".to_owned());
    for native in engines() {
        assert_eq!(run(source, native), expected);
    }
    if command_available("node") {
        for outcome in main_calls(source) {
            assert_eq!(outcome["kind"], "success", "{outcome}");
            assert_eq!(outcome["value"], "0");
            assert_eq!(outcome["stdout"], expected.1);
            assert_eq!(outcome["stderr"], expected.2);
        }
    }
}

#[test]
fn captured_print_names_declared_as_functions_keep_literal_arguments() {
    for name in ["print", "println"] {
        let source = format!(
            "module test.{name};
@id(\"user.line\") fn {name}(text: string) -> i64 {{ string_len_chars(text) }}
@id(\"main\") fn main() -> i64 {{
    let n = 7;
    n + {name}(\"{{n}}\")
}}
"
        );
        canonical(&source);
        let program = parse(&source, Path::new("everyday.spx")).unwrap();
        assert!(program.permits.is_empty());
        let json = graph::to_json(&program).unwrap();
        assert!(!json.contains("\"kind\":\"literal_format\""), "{json}");
        // The user function receives all three characters of "{n}".
        assert_eq!(run(&source, false), (Some(0), "10\n".into(), String::new()));
    }
}

/// A comma between comparisons belongs to the format call. A comma in
/// actual type arguments stays inside the callee (#3184).
#[test]
fn captured_print_fields_between_comparisons_keep_their_order() {
    let source = r#"module order;
permit { process.stdout.write }
@id("order.first") fn first<T, U>(left: T, right: U) -> T { left }
@id("order.main")
fn main() -> i64 uses { process.stdout.write } {
    let a = 1;
    let b = 0;
    let n = 7;
    println("{} {n} {}", 0 < a, b > (0));
    println("{} {n} {}", b < a, b > (0));
    println("{} {n} {}", first<i64, bool>(a, true), b);
    0
}
"#;
    let spelled = source
        .replace("{} {n} {}", "{} {} {}")
        .replace("< a, b >", "< a, n, b >")
        .replace("true), b", "true), n, b");
    assert_eq!(canonical(source), canonical(&spelled));
    default_prints(source, 0, "true 7 false\ntrue 7 false\n1 7 0\n");
    assert_eq!(codes(&source.replacen("{n}", "{missing}", 1)), ["SPX-T204"]);
}

/// Capture precedes constant lowering and needs to distinguish a grouped
/// name from a grouped value and a completed call (#3184).
#[test]
fn captured_print_fields_between_comparisons_before_constant_lowering() {
    let source = r#"module boundaries;
permit { process.stdout.write }
@id("order.high") const HIGH: i64 = 1;
@id("order.low") const LOW: i64 = 0;
@id("order.zero") fn zero() -> i64 { 0 }
@id("order.first") fn first<T, U>(left: T, right: U) -> T { left }
@id("order.main")
fn main() -> i64 uses { process.stdout.write } {
    let A = 1;
    let B = 0;
    let n = 7;
    let x = 0;
    println("{} {n} {}", x < HIGH, LOW > (0));
    println("{} {n} {}", (0) < A, B > (0));
    println("{} {n} {}", zero() < A, B > (0));
    println("{} {n} {}", (first)<i64, bool>(1, true), x);
    0
}
"#;
    let spelled = source
        .replace("{} {n} {}", "{} {} {}")
        .replace("HIGH, LOW >", "HIGH, n, LOW >")
        .replace("A, B >", "A, n, B >")
        .replace("true), x", "true), n, x");
    assert_eq!(canonical(source), canonical(&spelled));
    assert_eq!(
        run(source, false),
        (
            Some(0),
            "true 7 false\ntrue 7 false\ntrue 7 false\n1 7 0\n".into(),
            String::new()
        )
    );
}

/// Scalar ordinals count combining marks separately and never index a byte
/// inside a character. A caller can use the original owner after either form.
#[test]
fn scalar_ordinals_keep_byte_boundaries_and_borrow_the_text() {
    let source = printing(
        r#"    let s = "Aé🙂éé";
    let view = string_as_str(s);
    println("{} {} {} {}", s.scalar_at(2), view.scalar_at(4), string_scalar_at(s, 6), string_scalar_at(s, 0));
    println("{} {} {} {}", view.byte_offset(3), s.byte_offset(6), s.byte_offset(7), string_byte_offset("aé€🙂", 4));
    println("{} {} {} {}", s.find_scalar('é', 2), view.find_scalar('é', 1), string_find_scalar(s, 'é', 6), s.find_scalar('X', 0));
    let end = 9223372036854775807;
    println("{} {} {} {}", s.scalar_at(-1), s.byte_offset(-1), s.find_scalar('A', -1), s.scalar_at(end));
    println("{} {} {} {}", s.byte_offset(end), s.find_scalar('é', end), "".byte_offset(0), "".scalar_at(0));
    println(s);
    0"#,
    );
    let full = canonical(&source);
    let path = Path::new("everyday.spx");
    let short = semaprax::formatted(&source, path).unwrap();
    for op in [
        "string_scalar_at",
        "string_byte_offset",
        "string_find_scalar",
    ] {
        assert_eq!(full.matches(&format!("fn {op}(")).count(), 1);
        assert!(short.contains(&format!("{op}(")), "{short}");
        assert!(!short.contains(&format!("fn {op}(")), "{short}");
    }
    assert_eq!(canonical(&short), full);
    default_prints(
        &source,
        0,
        "128578 769 -1 65\n7 12 -1 10\n5 1 -1 -1\n-1 -1 -1 -1\n-1 -1 0 -1\nAé🙂éé\n",
    );
}

#[test]
fn scalar_ordinals_reject_wrong_types_and_keep_local_declarations() {
    let wrong = printing("    string_scalar_at(\"é\", false)");
    assert_eq!(codes(&wrong), ["SPX-T205"]);
    let own = r#"module custom;
@id("custom.scalar")
fn string_scalar_at(s: borrow str, index: i64) -> i64 { index + 10 }
@id("custom.main")
fn main() -> i64 { "A".scalar_at(2) }
"#;
    let full = canonical(own);
    assert_eq!(full.matches("fn string_scalar_at(").count(), 1);
    assert_eq!(run(own, false), (Some(0), "12\n".into(), String::new()));
}

#[test]
fn scalar_substring_and_char_at_or_clip_and_preserve_borrows() {
    let source = printing(
        r#"    let text = "Aé🙂éZ";
    let view = string_as_str(text);
    let fallback = "missing🙂";
    let low = -9223372036854775808;
    let high = 9223372036854775807;
    println("{}|{}|{}", text.substring(1, 4), string_substring(view, -4, 2), view.substring(4, high));
    println("{}|{}|{}", text.substring(3, 2), text.substring(high, high), string_substring("", low, high));
    println("{}|{}|{}", text.char_at_or(2, fallback), string_char_at_or(view, 4, fallback), view.char_at_or(5, fallback));
    println("{}|{}|{}", text.char_at_or(-1, fallback), text.char_at_or(high, fallback), "".char_at_or(0, fallback));
    println("{}|{}|{}", text.substring(1, 5), view.substring(1, 6), text.substring(6, 8));
    println("{}|{}", text.substring(low, high), text);
    0"#,
    );
    let full = canonical(&source);
    let short = semaprax::formatted(&source, Path::new("everyday.spx")).unwrap();
    for op in ["string_substring", "string_char_at_or"] {
        assert_eq!(full.matches(&format!("fn {op}(")).count(), 1);
        assert!(!short.contains(&format!("fn {op}(")), "{short}");
        assert!(short.contains(&format!("{op}(")), "{short}");
    }
    assert_eq!(canonical(&short), full);
    default_prints(
        &source,
        0,
        "é🙂e|Aé|́Z\n||\n🙂|́|Z\nmissing🙂|missing🙂|missing🙂\né🙂é|é🙂éZ|\nAé🙂éZ|Aé🙂éZ\n",
    );
}

#[test]
fn scalar_substring_and_char_at_or_reject_wrong_types() {
    for bad in [
        "    let part = string_substring(\"é\", false, 1); 0",
        "    let part = string_substring(\"é\", 0, false); 0",
        "    let part = string_char_at_or(\"é\", false, \"x\"); 0",
        "    let part = string_char_at_or(\"é\", 0, 7); 0",
    ] {
        assert_eq!(codes(&printing(bad)), ["SPX-T205"], "{bad}");
    }
}

#[test]
fn strip_prefix_and_suffix_preserve_unicode_and_borrowed_inputs() {
    let source = printing(
        r#"    let text = "é🙂é🙂";
    let view = string_as_str(text);
    let prefix = "é🙂";
    let suffix = "🙂";
    let longer = "é🙂é🙂extra";
    println("{}|{}", text.strip_prefix(prefix), string_strip_prefix(view, "é"));
    println("{}|{}", view.strip_suffix(suffix), string_strip_suffix(text, "é🙂"));
    println("{}|{}", text.strip_prefix("🙂"), text.strip_suffix("é"));
    println("{}|{}", text.strip_prefix(""), text.strip_suffix(""));
    println("{}|{}", text.strip_prefix(longer), string_strip_suffix(view, longer));
    println("{}|{}", "é".strip_suffix("x"), text);
    0"#,
    );
    let full = canonical(&source);
    let short = semaprax::formatted(&source, Path::new("everyday.spx")).unwrap();
    for op in ["string_strip_prefix", "string_strip_suffix"] {
        assert_eq!(full.matches(&format!("fn {op}(")).count(), 1);
        assert!(!short.contains(&format!("fn {op}(")), "{short}");
        assert!(short.contains(&format!("{op}(")), "{short}");
    }
    assert_eq!(canonical(&short), full);
    default_prints(
        &source,
        0,
        "é🙂|🙂é🙂\né🙂é|é🙂\né🙂é🙂|é🙂é🙂\né🙂é🙂|é🙂é🙂\né🙂é🙂|é🙂é🙂\né|é🙂é🙂\n",
    );
}

#[test]
fn strip_prefix_and_suffix_reject_wrong_types() {
    for bad in [
        "    let part = string_strip_prefix(\"é\", 7); 0",
        "    let part = string_strip_suffix(false, \"é\"); 0",
    ] {
        assert_eq!(codes(&printing(bad)), ["SPX-T205"], "{bad}");
    }
}
