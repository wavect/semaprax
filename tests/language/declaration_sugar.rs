//! `const NAME: T = value;` and functions without a result type.

use crate::backend_tools::command_available;
use std::path::Path;

use semaprax::{format, graph, parse, verify};

const SUGAR: &str = r#"module test.declarations;

@id("limits.minute")
const MINUTE: i64 = 60;

@id("limits.hour")
const HOUR: i64 = (MINUTE + 0) * MINUTE; // seconds

@id("limits.label")
const LABEL: string = "total";

@id("cell")
record Cell {
    @id("cell.minute")
    MINUTE: i64,
}

@id("decl.touch")
fn touch(n: i64)
    requires n >= 0
{
    if n == 0 {
        return;
    }
    let twice = n * 2;
}

@id("decl.unit")
fn unit(n: i64) -> ()
{
    match n { 0 => 1, _ => 2, }
}

@id("decl.empty")
fn empty() {}

@id("main")
fn main() -> i64
{
    let mut total = 0;
    for i in 0..3 {
        touch(i);
        total += MINUTE;
    }
    unit(4);
    empty();
    let cell = Cell { MINUTE: HOUR };
    if LABEL + "!" == "total!" && total < HOUR { cell.MINUTE + MINUTE() } else { 0 }
}
"#;

fn program(source: &str) -> semaprax::ast::Program {
    parse(source, Path::new("decl.spx")).unwrap()
}

fn module(declarations: &str, statements: &str) -> String {
    format!(
        "module test.d;\n{declarations}\n@id(\"main\")\nfn main() -> i64\n{{\n{statements}\n}}\n"
    )
}

#[test]
fn declarations_normalize_to_ordinary_functions() {
    let sugar = program(SUGAR);
    let errors = verify::verify(&sugar);
    assert!(errors.is_empty(), "{errors:?}");
    let canonical = format::canonical(&sugar);
    for explicit in [
        "@id(\"limits.hour\")\nfn HOUR() -> i64\n{\n    (MINUTE() + 0) * MINUTE()\n}",
        "fn LABEL() -> string\n{\n    \"total\"\n}",
        "fn touch(n: i64) -> i64\n    requires n >= 0\n",
        "fn unit(n: i64) -> i64\n",
        "fn empty() -> i64\n{\n    0\n}",
        "Cell { MINUTE: HOUR() }",
        "cell.MINUTE + MINUTE()",
    ] {
        assert!(canonical.contains(explicit), "{explicit}\n{canonical}");
    }
    let explicit = program(&canonical);
    assert_eq!(format::canonical(&explicit), canonical);
    assert_eq!(
        graph::to_json(&sugar).unwrap(),
        graph::to_json(&explicit).unwrap()
    );
}

#[test]
fn declarations_run_on_the_interpreter_and_native_c() {
    let run = |native| {
        let output = crate::probes::run_cli(SUGAR, "declaration-sugar", native);
        assert!(
            output.status.success(),
            "native={native}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).trim().to_owned()
    };
    assert_eq!(run(false), "3660");
    if command_available("clang") {
        assert_eq!(run(true), "3660");
    }
}

#[test]
fn main_may_omit_its_result() {
    let source = "module test.m;\n@id(\"main\")\nfn main()\n{\n    let x = 1;\n}\n";
    let output = crate::probes::run_cli(source, "valueless-main", false);
    assert!(output.status.success());
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "0");
}

/// A constant never turns into a silent binding or call of something else.
#[test]
fn constants_refuse_reuse_patterns_and_forward_references() {
    let limit = "const LIMIT: i64 = 3;";
    for (declarations, statements, message) in [
        (limit, "    let LIMIT = 4;\n    0", "already a constant"),
        (
            limit,
            "    for LIMIT in 0..2 { }\n    0",
            "already a constant",
        ),
        (
            limit,
            "    let f = fn(LIMIT: i64) -> i64 { 1 };\n    0",
            "already a constant",
        ),
        (
            limit,
            "    match 3 { LIMIT => 1, _ => 0, }",
            "is not a pattern",
        ),
        (
            "const A: i64 = B;\nconst B: i64 = 1;",
            "    A",
            "before its declaration",
        ),
        ("const A: i64 = A;", "    A", "before its declaration"),
        ("const A: i64 = ;", "    0", "expected a constant value"),
        (
            "const A: i64 = { 1 };",
            "    0",
            "expected a constant value",
        ),
    ] {
        let diagnostic =
            parse(&module(declarations, statements), Path::new("decl.spx")).expect_err(statements);
        assert_eq!(diagnostic.code, "SPX-P106", "{diagnostic}");
        assert!(diagnostic.message.contains(message), "{diagnostic}");
        assert!(diagnostic.help.is_some(), "{diagnostic}");
    }
}

/// A forgotten result type is still an error when the body has a value.
#[test]
fn a_value_still_needs_its_result_type() {
    let source = module("@id(\"f\")\nfn f(a: i64)\n{\n    a + 1\n}", "    f(1)");
    let diagnostic = parse(&source, Path::new("decl.spx")).unwrap_err();
    assert_eq!(diagnostic.code, "SPX-P106");
    assert_eq!(diagnostic.message, "expected `->` before return type");
}
