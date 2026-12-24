//! Range `for`, compound assignment, and loop bodies without a final value.
//!
//! All three are parse-level sugar. The sugared corpus and its hand-written
//! `while` control share one result on the interpreter, native C, and Core Wasm.

use crate::backend_tools::command_available;
use std::path::Path;

use semaprax::{format, graph, hir, parse, verify};

const SUGAR: &str = r#"module test.range_for;

@id("range.record")
record Tally {
    @id("range.record.hits")
    hits: i64,
}

@id("range.divisor")
fn divisor(value: i64) -> i64
{
    for i in 2..value {
        if value % i == 0 {
            return i;
        }
    }
    value
}

@id("range.side")
fn side(value: i64) -> i64
{
    value + 1
}

@id("range.mix")
fn mix(limit: i64) -> i64
{
    let mut tally = Tally { hits: 0 };
    let mut total = 0;
    for i in 0..limit {
        if i % 2 == 0 {
            continue;
        }
        if i > 7 {
            break;
        }
        for j in i..limit - 1 {
            total += i * j;
            side(j);
        }
    }
    for i in 5..2 {
        total = i;
    }
    for i in 9223372036854775805..9223372036854775807 {
        tally.hits += i - 9223372036854775800;
    }
    total -= 3 - 1;
    total * 100 + tally.hits
}

@id("range.vector")
fn vector() -> i64
{
    let mut values = vec_with_capacity<i64>(3usize);
    values = vec_push<i64>(values, 5);
    values = vec_push<i64>(values, 7);
    let mut sum = 0;
    for i in 0usize..vec_len<i64>(values) {
        sum += vec_get<i64>(values, i);
    }
    sum
}

@id("main")
fn main() -> i64
{
    mix(10) + divisor(91) + vector()
}
"#;

// i=1: 1*(1+..+8)=36; i=3: 3*(3+..+8)=99; i=5: 5*(5+..+8)=130; i=7: 7*(7+8)=105.
const RESULT: i64 = (36 + 99 + 130 + 105 - 2) * 100 + 11 + 7 + 12;

fn program(source: &str) -> semaprax::ast::Program {
    parse(source, Path::new("range-for.spx")).unwrap()
}

fn main_body(body: &str) -> String {
    format!("module t;\n@id(\"main\")\nfn main() -> i64\n{{\n{body}\n}}\n")
}

fn run(source: &str, native: bool) -> String {
    let output = crate::probes::run_cli(source, "range-for", native);
    assert!(
        output.status.success(),
        "native={native}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

#[test]
fn range_for_verifies_and_keeps_its_canonical_spelling() {
    let sugar = program(SUGAR);
    assert!(verify::verify(&sugar).is_empty());
    hir::validate(&hir::resolve(&sugar).unwrap()).unwrap();
    let canonical = format::canonical(&sugar);
    for kept in [
        "for i in 2..value {",
        "for i in 0..limit {",
        "for j in i..limit - 1 {",
        "for i in 0usize..vec_len<i64>(values) {",
        "total = total - (3 - 1);",
        "tally.hits = tally.hits + (i - 9223372036854775800);",
    ] {
        assert!(canonical.contains(kept), "{kept}\n{canonical}");
    }
    assert!(!canonical.contains("_if"), "{canonical}");
    let again = program(&canonical);
    assert_eq!(format::canonical(&again), canonical);
    assert_eq!(
        graph::to_json(&sugar).unwrap(),
        graph::to_json(&again).unwrap()
    );
}

#[test]
fn range_for_runs_identically_on_the_interpreter_and_native_c() {
    assert_eq!(run(SUGAR, false), RESULT.to_string());
    if command_available("clang") {
        assert_eq!(run(SUGAR, true), RESULT.to_string());
    }
}

#[test]
fn range_for_is_the_hand_written_while_on_core_wasm() {
    let sugar = program(&main_body(
        "    let mut t = 0;\n    for i in 0..10 {\n        if i % 3 == 0 {\n            continue;\n        }\n        t += i;\n    }\n    t",
    ));
    let control = program(&main_body(
        "    let mut t = 0;\n    let mut _if1 = 0;\n    let _if2 = 10;\n    while _if1 < _if2 {\n        let i = _if1;\n        _if1 = _if1 + 1;\n        if i % 3 == 0 {\n            continue;\n        }\n        t = t + i;\n        0\n    }\n    t",
    ));
    let bytes = semaprax::wasm::emit_module(&sugar).unwrap();
    assert_eq!(bytes, semaprax::wasm::emit_module(&control).unwrap());
    if command_available("node") {
        let output =
            crate::node_probe::run_node_probe(&bytes, super::statement_if::NODE_RUNNER, &[]);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "27");
    }
}

/// Bounds run once, in order, and before the body.
#[test]
fn range_bounds_are_evaluated_once() {
    let source = "    let mut limit = 3;\n    let mut runs = 0;\n    for i in 0..limit {\n        limit += 1;\n        runs += 1;\n    }\n    runs * 10 + limit";
    assert_eq!(run(&main_body(source), false), "36");
}

#[test]
fn comments_stay_with_the_range_loop_items() {
    let source = "module t;\n\n@id(\"main\")\nfn main() -> i64\n{\n    let mut t = 0;\n    // leads\n    for i in 0..3 {\n        // inside\n        t = t + i;\n        // closing\n        0\n    }\n    // after\n    t\n}\n";
    let (_, comments) = semaprax::lexer::lex_with_comments(source, "range-for.spx").unwrap();
    assert_eq!(
        format::comments::canonical_with_comments(&program(source), &comments),
        source
    );
}

#[test]
fn a_changed_normal_form_prints_its_ordinary_statements() {
    use semaprax::ast::{ExprKind, Statement};
    let mut changed = program(&main_body("    for i in 0..3 {\n    }\n    1"));
    let ExprKind::Block { statements, .. } = &mut changed.functions[0].body.kind else {
        panic!("function body");
    };
    let Statement::While { body, .. } = &mut statements[2] else {
        panic!("normalized loop");
    };
    let ExprKind::Block { statements, .. } = &mut body.kind else {
        panic!("loop body");
    };
    let Statement::Assign { value, .. } = &mut statements[1] else {
        panic!("counter step");
    };
    let ExprKind::Binary { right, .. } = &mut value.kind else {
        panic!("step value");
    };
    right.kind = ExprKind::Int(2);
    let canonical = format::canonical(&changed);
    assert!(canonical.contains("_if1 = _if1 + 2;"), "{canonical}");
    assert!(!canonical.contains("for i"), "{canonical}");
}

#[test]
fn unsupported_ranges_and_operators_stay_located_diagnostics() {
    for limit in ["9223372036854775807", "2147483647i32", "255u8"] {
        let inclusive = parse(
            &main_body(&format!("    for i in 0..={limit} {{\n    }}\n    1")),
            Path::new("t.spx"),
        )
        .unwrap_err();
        assert_eq!(inclusive.code, "SPX-P105");
        assert!(inclusive.help.as_deref().unwrap().contains("`while` loop"));
    }
    // Bounds of different types are refused where the range was written.
    let mixed = program(&main_body(
        "    let mut t = 0;\n    for i in 0i32..3usize {\n        t += 1;\n    }\n    t",
    ));
    let errors = verify::verify(&mixed);
    assert!(!errors.is_empty());
    assert!(
        errors
            .iter()
            .all(|error| error.span.is_some_and(|span| span.line == 6)),
        "{errors:?}"
    );
    // Compound assignment keeps the immutability rule.
    let immutable = program(&main_body("    let x = 1;\n    x += 1;\n    x"));
    assert!(verify::verify(&immutable)
        .iter()
        .any(|error| error.code == "SPX-U101"));
}

#[test]
fn an_inclusive_range_is_the_exclusive_range_past_its_limit() {
    let source = main_body(
        "    let n = 4;\n    let mut t = 0;\n    for i in 1..=n {\n        t += i;\n    }\n    for i in 1..=3 {\n        t = t * 10 + i;\n    }\n    for i in 250u8..=254u8 {\n        t += i64_from_u8(i);\n    }\n    for i in 3..=2 {\n        t = 0;\n    }\n    for i in -2..=-1 {\n        t += i;\n    }\n    t",
    );
    let sugar = program(&source);
    let errors = verify::verify(&sugar);
    assert!(errors.is_empty(), "{errors:?}");
    let canonical = format::canonical(&sugar);
    for header in ["in 1..n + 1 {", "in 1..4 {", "in 250u8..255u8 {"] {
        assert!(canonical.contains(header), "{header}\n{canonical}");
    }
    let explicit = program(&canonical);
    assert_eq!(format::canonical(&explicit), canonical);
    assert_eq!(
        graph::to_json(&sugar).unwrap(),
        graph::to_json(&explicit).unwrap()
    );
    // 10, then 10123, then + 1260, then - 3.
    assert_eq!(run(&source, false), "11380");
    if command_available("clang") {
        assert_eq!(run(&source, true), "11380");
    }
}

/// A limit at the top of its type fails checked; it never wraps to an empty loop.
#[test]
fn an_inclusive_limit_at_the_maximum_fails_checked() {
    let source = main_body(
        "    let n = 9223372036854775807;\n    for i in 1..=n {\n        break;\n    }\n    1",
    );
    assert!(verify::verify(&program(&source)).is_empty());
    for native in [false, true] {
        if native && !command_available("clang") {
            continue;
        }
        let output = crate::probes::run_cli(&source, "range-for-maximum", native);
        assert!(!output.status.success(), "native={native}");
    }
}

/// `MIN + 1` prints as the literal it reads back as (#2953).
#[test]
fn an_inclusive_range_can_end_at_the_smallest_value() {
    for (range, one) in [
        ("-9223372036854775808..=-9223372036854775808", "1"),
        ("-2147483648i32..=-2147483648i32", "1"),
        ("-2147483647i32..=-2147483648i32", "0"),
    ] {
        let source = main_body(&format!(
            "    let mut t = 0;\n    for i in {range} {{\n        t += 1;\n    }}\n    t"
        ));
        let first = program(&source);
        let text = format::canonical(&first);
        let again = program(&text);
        assert_eq!(format::canonical(&again), text);
        assert_eq!(
            graph::to_json(&first).unwrap(),
            graph::to_json(&again).unwrap()
        );
        assert_eq!(run(&source, false), one);
        if command_available("clang") {
            assert_eq!(run(&source, true), one);
        }
    }
}
