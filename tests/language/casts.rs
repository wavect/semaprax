//! `value as T` spells the checked conversion functions.

use crate::backend_tools::command_available;
use std::path::Path;

use semaprax::{format, graph, parse, verify};

const SUGAR: &str = r#"module test.casts;

@id("half")
fn half(n: i64) -> f64
{
    n as f64 / 2.0
}

@id("mean")
fn mean(values: borrow Vec<i64>) -> f64
{
    let mut total = 0;
    for i in 0usize..vec_len<i64>(values) {
        total += values[i] + i as i64;
    }
    total as f64 / vec_len<i64>(values) as f64
}

@id("main")
fn main() -> i64
{
    let n = 7;
    let byte = 65u8;
    let narrow = 5i32;
    let values = [1, 2, 6];
    let floor = half(n) as i64;
    let root = f64_sqrt(16.0) as i64;
    let letter = if byte as char == 'A' && (n + 59) as char == 'B' { 1 } else { 0 };
    let index = n - 5;
    let same = n as i64;
    let sum = mean(values) as i64;
    let negative = -n as f64;
    floor + root * 10 + letter * 100 + values[index as usize] * 1000 + (narrow as i64 + same) * 10000
        + byte as i64 * 1000000 + sum + (negative as i64 + 8) + (n * 2 as u8 as i64)
}
"#;

fn program(source: &str) -> semaprax::ast::Program {
    parse(source, Path::new("casts.spx")).unwrap_or_else(|error| panic!("{error}\n{source}"))
}

fn body(statements: &str) -> String {
    format!("module test.c;\n@id(\"main\")\nfn main() -> i64\n{{\n    {statements}\n}}\n")
}

#[test]
fn casts_have_the_same_canonical_text_and_graph() {
    let sugar = program(SUGAR);
    let errors = verify::verify(&sugar);
    assert!(errors.is_empty(), "{errors:?}");
    let canonical = format::canonical(&sugar);
    for explicit in [
        "f64_from_i64(n) / 2.0",
        "f64_from_i64(total) / f64_from_i64(i64_from_usize(vec_len<i64>(values)))",
        "char_from_u8(byte)",
        "char_from_i64(n + 59)",
        "usize_from_i64(index)",
        "f64_from_i64(-n)",
        "let same = n;",
        "n * i64_from_u8(u8_from_i64(2))",
    ] {
        assert!(canonical.contains(explicit), "{explicit}\n{canonical}");
    }
    assert!(!canonical.contains(" as "), "{canonical}");
    let explicit = program(&canonical);
    assert_eq!(format::canonical(&explicit), canonical);
    assert_eq!(
        graph::to_json(&sugar).unwrap(),
        graph::to_json(&explicit).unwrap()
    );
}

fn run(source: &str, native: bool) -> std::process::Output {
    crate::probes::run_cli(source, "casts", native)
}

#[test]
fn casts_run_on_the_interpreter_and_native_c() {
    // 3 + 40 + 100 + 6000 + 120000 + 65000000 + 4 + 1 + 14
    let expected = "65126162";
    for native in [false, true] {
        if native && !command_available("clang") {
            continue;
        }
        let output = run(SUGAR, native);
        assert!(
            output.status.success(),
            "native={native}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), expected);
    }
}

/// A value outside the target type fails; it never wraps.
#[test]
fn casts_out_of_range_fail_checked() {
    for statements in [
        "let n = 256;\n    n as u8 as i64",
        "let n = -1;\n    n as usize as i64",
        "let n = 10000000000000000000.0;\n    n as i64",
        "let n = 55296;\n    if n as char == 'a' { 1 } else { 0 }",
    ] {
        let source = body(statements);
        assert!(verify::verify(&program(&source)).is_empty(), "{source}");
        for native in [false, true] {
            if native && !command_available("clang") {
                continue;
            }
            assert!(
                !run(&source, native).status.success(),
                "native={native}\n{source}"
            );
        }
    }
}

#[test]
fn casts_need_a_declared_type_and_a_known_conversion() {
    assert!(semaprax::check(&body("let c = 'a'; c as i64"), "casts.spx").is_ok());
    for (statements, message) in [
        ("let c = 'a';\n    c as f64", "from `char` to `f64`"),
        ("let b = true;\n    b as i64", "from `bool` to `i64`"),
        ("let n = 1;\n    n as i32", "from `i64` to `i32`"),
        ("let n = 1;\n    n as string", "is not a numeric conversion"),
        (
            "let x = match 1 { 1 => 1, _ => 2, };\n    x as f64;\n    0",
            "is not declared here",
        ),
    ] {
        let diagnostic = parse(&body(statements), Path::new("casts.spx")).expect_err(statements);
        assert_eq!(diagnostic.code, "SPX-P106", "{diagnostic}");
        assert!(diagnostic.message.contains(message), "{diagnostic}");
        assert!(diagnostic.help.is_some(), "{diagnostic}");
    }
}

/// Loop items, `Some` payloads and tuple elements have a type the source
/// spells (#2955).
#[test]
fn casts_read_items_payloads_and_tuple_elements() {
    let source = "module test.items;\n@id(\"i.found\")\nfn found(n: i64) -> Option<i64>\n{\n    if n > 0 { Some(n) } else { None }\n}\n@id(\"i.mean\")\nfn mean(values: borrow Vec<i64>) -> f64\n{\n    let mut sum = 0.0;\n    for x in values {\n        sum += x as f64;\n    }\n    sum / vec_len<i64>(values) as f64\n}\n@id(\"main\")\nfn main() -> i64\n{\n    let t = (3, 2.5);\n    let kept: Option<i64> = Some(4);\n    let v = [1, 2, 6];\n    let mut total = mean(v) as i64;\n    if let Some(x) = found(5) {\n        total += (x as f64 * 2.0) as i64;\n    }\n    if let Some(y) = kept {\n        total += y as usize as i64 * 100;\n    }\n    total + (t.0 as f64 * t.1) as i64 * 1000\n}\n";
    let sugar = program(source);
    let errors = verify::verify(&sugar);
    assert!(errors.is_empty(), "{errors:?}");
    let text = format::canonical(&sugar);
    let explicit = program(&text);
    assert_eq!(format::canonical(&explicit), text);
    assert_eq!(
        graph::to_json(&sugar).unwrap(),
        graph::to_json(&explicit).unwrap()
    );
    for native in [false, true] {
        if native && !command_available("clang") {
            continue;
        }
        let output = run(source, native);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "native={native}: {stderr}");
        assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "7413");
    }
    // An outer name of another type is not the payload.
    let other = body(
        "let x = 1.5;\n    let o: Option<bool> = Some(true);\n    if let Some(x) = o { x as i64 } else { 0 }",
    );
    let refused = parse(&other, Path::new("casts.spx")).unwrap_err();
    assert!(refused.message.contains("from `bool`"), "{refused}");
}

/// Compiler functions with a declared scalar result and the binders of
/// vector loops are declared types too.
const DECLARED: &str = r#"module test.declared;

@id("rows")
record Row {
    @id("rows.price")
    price: i64,
}

@id("main")
fn main() -> i64
{
    let mut grid = vec_with_capacity<Vec<i64>>(1usize);
    grid = vec_push<Vec<i64>>(grid, vec_of<i64>(3, 4));
    let width = vec_row_len<Vec<i64>>(grid, 0usize) as i64;
    let cell = vec_cell<Vec<i64>>(grid, 0usize, 1usize) as usize;
    let rows = vec_of<Row>(Row { price: 5 }, Row { price: 7 });
    let mut total = 0;
    for borrow row at index in rows {
        total += row.price * 10 + index as i64;
    }
    let sizes = vec_of<usize>(2usize, 6usize);
    for size in sizes {
        total += size as i64;
    }
    let mut counts = map_new(2usize);
    counts = map_add(counts, "a", 9);
    let count = map_get_or(counts, "a", 0) as usize;
    let text = str"z";
    let code = str_char_at(text, 0usize) == 'z';
    total + width * 1000 + cell as i64 * 10000 + count as i64 * 100000 + if code { 1 } else { 0 }
}
"#;

#[test]
fn casts_of_compiler_results_and_loop_binders_run() {
    let sugar = program(DECLARED);
    let errors = verify::verify(&sugar);
    assert!(errors.is_empty(), "{errors:?}");
    let canonical = format::canonical(&sugar);
    assert!(!canonical.contains(" as "), "{canonical}");
    assert_eq!(
        graph::to_json(&sugar).unwrap(),
        graph::to_json(&program(&canonical)).unwrap()
    );
    let interpreted = run(DECLARED, false);
    assert!(interpreted.status.success(), "{interpreted:?}");
    assert_eq!(
        String::from_utf8_lossy(&interpreted.stdout).trim(),
        "942130"
    );
    if command_available("clang") {
        let native = run(DECLARED, true);
        assert!(native.status.success(), "{native:?}");
        assert_eq!(native.stdout, interpreted.stdout);
    }
}

#[test]
fn casts_of_undeclared_binders_stay_refused() {
    for statements in [
        "let o: Result<i64, i64> = Ok(1);\n    match o { Ok(v) => v as usize, Err(e) => 0usize, };\n    0",
        "let m = map_new<i64, string>(1usize);\n    map_get_or<i64, string>(m, 1, \"a\") as i64",
        "let names = vec_of<string>(\"a\");\n    let mut t = 0;\n    for name in names { t += name as i64; }\n    t",
    ] {
        let error = parse(&body(statements), Path::new("casts.spx")).unwrap_err();
        assert_eq!(error.code, "SPX-P106", "{statements}");
    }
}

const FIELDS: &str = r#"module test.f;

@id("f.at")
record At { x: i64, y: f64, k: usize }

@id("f.sale")
record Sale { @id("f.sale.item") item: string, @id("f.sale.count") count: i64 }

@id("main")
fn main() -> i64
{
    let points: Vec<At> = [At { x: 2, y: 2.5, k: 1usize }, At { x: 0, y: 0.25, k: 2usize }];
    let weights: Vec<i64> = [10, 20, 30];
    let mut total = 0;
    for p in points {
        let part = p.x as f64 * p.y;
        total += part as i64 + weights[p.x] + weights[p.k];
    }
    let sales: Vec<Sale> = [Sale { item: "pen", count: 1 }, Sale { item: "ink", count: 2 }];
    let ranked = vec_sort_by<Sale>(sales, "count:desc");
    for sale in ranked {
        let half = sale.count as f64 / 2.0;
        total += (half * 1000.0) as i64 + weights[sale.count];
        let name = string_from_str(string_as_str(sale.item));
        total += string_len(name) * 10000;
    }
    let one = Sale { item: "cup", count: 1 };
    total + weights[one.count] * 1000000
}
"#;

/// The records of a file declare the types of their fields (#3036).
#[test]
fn a_record_field_has_its_declared_type() {
    let sugar = program(FIELDS);
    let errors: Vec<_> = verify::verify(&sugar)
        .into_iter()
        .filter(|item| item.severity.is_error())
        .collect();
    assert!(errors.is_empty(), "{errors:?}");
    let canonical = format::canonical(&sugar);
    for explicit in [
        "f64_from_i64(p.x) * p.y",
        "vec_get<i64>(weights, usize_from_i64(p.x))",
        "vec_get<i64>(weights, p.k)",
        "f64_from_i64(sale.count)",
        "vec_get<i64>(weights, usize_from_i64(one.count))",
        "string_from_str(sale.item)",
    ] {
        assert!(canonical.contains(explicit), "{explicit}\n{canonical}");
    }
    assert_eq!(format::canonical(&program(&canonical)), canonical);
    // 5 + 30 + 20, 0 + 10 + 30, 1000 + 30, 500 + 20, two names of three bytes,
    // and 20 million.
    for native in [false, true] {
        if native && !command_available("clang") {
            continue;
        }
        let output = run(FIELDS, native);
        assert!(
            output.status.success(),
            "native={native}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&output.stdout).trim(),
            "20061645",
            "native={native}"
        );
    }
}
