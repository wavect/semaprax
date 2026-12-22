//! `loop`, `if let`, integer range patterns, and radix or grouped integers.
//!
//! Every spelling is parse-level sugar, so the canonical text is the explicit
//! form and both engines agree with it.

use crate::backend_tools::command_available;
use std::path::Path;

use semaprax::{format, graph, parse, verify};

const SUGAR: &str = r#"module test.pattern_sugar;

@id("sugar.first")
fn first(limit: i64) -> i64
{
    let mut i = 1;
    loop {
        if i * i > limit {
            return i;
        }
        i += 1;
    }
    0
}

@id("sugar.grade")
fn grade(score: i64) -> i64
{
    match score { -9223372036854775808..=-100 => 9, -5..=-1 => 1, 0..10 => 2, 10..=20 if score % 2 == 0 => 3, 21 | 22 => 4, _ => 5, }
}

@id("sugar.width")
fn width(value: u8) -> i64
{
    match value { 0x00u8..=0x7fu8 => 1, _ => 2, }
}

@id("sugar.pick")
fn pick(left: Option<i64>, right: Option<i64>) -> i64
{
    if let Some(v) = left { v } else if let Some(w) = right { let k = w + 1; k * 2 } else { 7 }
}

@id("sugar.absent")
fn absent(value: Option<i64>) -> i64
{
    if let None = value { 1 } else { 0 }
}

@id("main")
fn main() -> i64
{
    let none: Option<i64> = None;
    let mut total = 0;
    for i in 0..4 {
        let item: Option<i64> = Some(i);
        if let Some(v) = item {
            total += v;
        }
    }
    let mut n = 0;
    loop {
        n += 1;
        if n < 3 { continue; }
        break;
    }
    let grades = grade(-5) + grade(-1) * 10 + grade(9) * 100 + grade(20) * 1_000 + grade(11) * 10_000 + grade(22) * 100_000;
    let picks = pick(Some2(4), none) + pick(none, Some2(4)) + pick(none, none);
    let absents = absent(none) * 10 + absent(Some2(1));
    let bases = 0xff + 0o17 + 0b1010 + first(50);
    if grades == 453211 && picks == 21 && absents == 10 && bases == 288 && width(127u8) + width(128u8) == 3 { total * 10 + n } else { 0 }
}

@id("sugar.some")
fn Some2(value: i64) -> Option<i64>
{
    Some(value)
}
"#;

const RESULT: &str = "63";

fn program(source: &str) -> semaprax::ast::Program {
    parse(source, Path::new("sugar.spx")).unwrap()
}

fn body(statements: &str) -> String {
    format!("module test.s;\n@id(\"main\")\nfn main() -> i64\n{{\n{statements}\n}}\n")
}

fn refused(statements: &str) -> semaprax::diagnostic::Diagnostic {
    parse(&body(statements), Path::new("sugar.spx")).expect_err(statements)
}

fn run(source: &str, native: bool) -> String {
    let output = crate::probes::run_cli(source, "pattern-sugar", native);
    assert!(
        output.status.success(),
        "native={native}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

#[test]
fn sugar_normalizes_to_a_stable_explicit_form() {
    let sugar = program(SUGAR);
    let errors = verify::verify(&sugar);
    assert!(errors.is_empty(), "{errors:?}");
    let canonical = format::canonical(&sugar);
    for explicit in [
        "while true",
        "Option::Some { value: v } =>",
        "* 100000",
        "255 + 15 + 10",
    ] {
        assert!(canonical.contains(explicit), "{explicit}\n{canonical}");
    }
    for spelled in ["if let", "loop {", "..=", "0..10", "0x", "1_000"] {
        assert!(!canonical.contains(spelled), "{spelled}\n{canonical}");
    }
    let explicit = program(&canonical);
    assert_eq!(format::canonical(&explicit), canonical);
    assert_eq!(
        graph::to_json(&sugar).unwrap(),
        graph::to_json(&explicit).unwrap()
    );
}

#[test]
fn sugar_runs_on_the_interpreter_and_native_c() {
    assert_eq!(run(SUGAR, false), RESULT);
    if command_available("clang") {
        assert_eq!(run(SUGAR, true), RESULT);
    }
}

#[test]
fn radix_and_grouped_integers_keep_the_plain_bounds() {
    for (spelled, plain) in [
        ("0x7fff_ffff_ffff_ffff", "9223372036854775807"),
        ("-0x8000_0000_0000_0000", "-9223372036854775808"),
        ("1_000_000", "1000000"),
    ] {
        assert_eq!(
            format::canonical(&program(&body(&format!("    {spelled}")))),
            format::canonical(&program(&body(&format!("    {plain}")))),
        );
    }
    for (literal, code) in [
        ("0x8000000000000000", "SPX-P003"),
        ("0x100u8", "SPX-P003"),
        ("0b102", "SPX-P003"),
        ("0x", "SPX-P003"),
        ("0xfg", "SPX-P003"),
        ("1__0", "SPX-P003"),
        ("1_", "SPX-P003"),
        ("1_000.5", "SPX-P003"),
        ("0x1_0000_0000_0000_0000usize", "SPX-T260"),
        ("0xffff_ffff_ffff_ffff_ffff_ffff_ffff_ffff_f", "SPX-P003"),
    ] {
        assert_eq!(refused(&format!("    {literal}")).code, code, "{literal}");
    }
}

#[test]
fn range_patterns_refuse_empty_mixed_and_open_ranges() {
    for range in ["5..=1", "3..3", "0..=5u8", "0..=n", "'a'..='z'", "0.."] {
        let diagnostic = refused(&format!(
            "    let n = 2;\n    match n {{ {range} => 1, _ => 0, }}"
        ));
        assert_eq!(diagnostic.code, "SPX-P206", "{range}: {diagnostic}");
    }
}

#[test]
fn a_missing_if_let_value_is_never_invented() {
    for tail in [
        "if let Some(v) = o { v }",
        "if let Some(v) = o { let k = v; } else { 0 }",
        "if let Some(v) = o { v } else if let Some(w) = o { w }",
    ] {
        let source = format!("    let o: Option<i64> = Some(1);\n    {tail}");
        assert_eq!(refused(&source).code, "SPX-P203", "{tail}");
    }
    let initializer =
        "    let o: Option<i64> = Some(1);\n    let x = if let Some(v) = o { v };\n    x";
    assert_eq!(refused(initializer).code, "SPX-P203");
}

/// An operator after a value `if let` continues it, as after a value `if`.
#[test]
fn an_operator_continues_a_final_if_let() {
    let source =
        body("    let o: Option<i64> = Some(4);\n    if let Some(v) = o { v } else { 2 } - 3");
    assert!(format::canonical(&program(&source)).contains(" - 3"));
    assert_eq!(run(&source, false), "1");
    if command_available("clang") {
        assert_eq!(run(&source, true), "1");
    }
}
