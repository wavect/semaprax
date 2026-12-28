//! `const NAME: T = value;` and functions without a result type.

use crate::backend_tools::command_available;
use std::path::Path;

use semaprax::{format, graph, parse, verify};

const SUGAR: &str = r#"module test.declarations;

@id("limits.minute")
const MINUTE: i64 = 60;

@id("limits.hour")
const HOUR: i64 = (MINUTE + 0) * MINUTE; // seconds

@id("limits.count")
const COUNT: i64 = 3;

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
    match n { 0 => 1, _ => 2, };
}

@id("decl.branches")
fn branches(n: i64)
    requires (Cell { MINUTE: n }).MINUTE >= 0
{
    let mut seen = 0;
    if n == 0 { touch(n); } else if n == 1 { seen += n; }
}

@id("decl.leave")
fn leave(n: i64)
{
    let seen = n;
    return;
}

@id("decl.either")
fn either(n: i64) { if n > 2 { return; } else { return; } }

@id("decl.empty")
fn empty() {}

@id("main")
fn main() -> i64
{
    let mut total = 0;
    for i in 0..COUNT {
        touch(i);
        total += MINUTE;
    }
    for i in COUNT..=COUNT {
        total += i - COUNT;
    }
    unit(4);
    branches(0);
    leave(1);
    either(3);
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

/// The help of a refused pattern names this form, and it compares.
#[test]
fn a_guard_may_end_with_a_constant() {
    let source = module(
        "const LIMIT: i64 = 3;\n@id(\"is\")\nfn is(n: i64) -> i64\n    requires match n { value if value == LIMIT => true, _ => n == 5 }\n{\n    match n { value if value == LIMIT => 1, _ => 2, }\n}",
        "    is(3) * 10 + is(5)",
    );
    let output = crate::probes::run_cli(&source, "constant-guard", false);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "12");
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
            limit,
            "    match 3 { 1 | LIMIT => 1, _ => 0, }",
            "is not a pattern",
        ),
        (
            limit,
            "    match 3 { 1 => { 1 } LIMIT => 1, _ => 0, }",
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

/// A called function could use the constant, which would never end, and every
/// use would call it again. An equal function shows both.
#[test]
fn a_constant_value_calls_nothing_but_earlier_constants() {
    let five = "@id(\"five\")\nfn five() -> i64 { 5 }";
    let cycle = "@id(\"five\")\nfn five() -> i64 { A + 1 }";
    for (declarations, called) in [
        (format!("{five}\nconst A: i64 = five();"), "five"),
        (format!("const A: i64 = five();\n{cycle}"), "five"),
        (format!("const A: i64 = 1 + (2 * five());\n{five}"), "five"),
        ("const A: i64 = pick<i64>(4);".to_owned(), "pick"),
        (
            "const A: i64 = string_len(\"abc\");".to_owned(),
            "string_len",
        ),
        ("const A: i64 = \"abc\".len();".to_owned(), "len"),
        ("const A: i64 = B();\nconst B: i64 = 1;".to_owned(), "B"),
        ("const A: i64 = A();".to_owned(), "A"),
    ] {
        let source = module(&declarations, "    A");
        let diagnostic = parse(&source, Path::new("decl.spx")).expect_err(&declarations);
        assert_eq!(diagnostic.code, "SPX-P106", "{diagnostic}");
        assert_eq!(
            diagnostic.message,
            format!("constant `A` cannot call `{called}`")
        );
        let help = diagnostic.help.as_deref().unwrap_or_default();
        assert!(help.contains("fn A() -> "), "{diagnostic}");
    }
    let admitted = "const A: i64 = 2;\nconst B: i64 = (A() + A) * (3 - 1);\nconst C: bool = B > (A) && A < (B);\nconst D: f64 = 1.5 * (2.0);";
    let source = module(admitted, "    if C && D > 2.0 { B } else { 0 }");
    let output = crate::probes::run_cli(&source, "constant-operators", false);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "8");
}

/// A forgotten result type is an error whenever the last item is a value, also
/// in one branch. A final `;` discards the value on purpose.
#[test]
fn a_value_still_needs_its_result_type() {
    let parsed = |body: &str| {
        let declarations = format!(
            "@id(\"s\")\nfn some(v: i64) -> Option<i64> {{ Some(v) }}\n@id(\"f\")\nfn f(a: i64)\n{{\n    let o = some(a);\n    {body}\n}}"
        );
        parse(&module(&declarations, "    f(1)"), Path::new("decl.spx"))
    };
    for value in [
        "a + 1",
        "if a < 0 { 0 - a } else { a }",
        "if a < 0 { 0 - a }",
        "if a < 0 { let b = a; } else { a }",
        "if a < 0 { if a < 5 { a } }",
        "if a < 0 { return; } if a > 5 { 1 } else { 2 }",
        "if let Some(v) = o { v } else { 2 }",
        "if let Some(v) = o { v }",
        "if let Some(v) = o { let b = v; } else if a > 1 { 1 } else { 2 }",
        "{ a }",
    ] {
        let diagnostic = parsed(value).expect_err(value);
        assert_eq!(diagnostic.code, "SPX-P106", "{value}: {diagnostic}");
        assert_eq!(diagnostic.message, "expected `->` before return type");
        assert!(diagnostic.help.is_some(), "{value}: {diagnostic}");
    }
    for discarded in [
        "match a { 0 => 1, _ => 2, }",
        "match match a { 0 => 1, _ => 2, } { 1 => 3, _ => 4, }",
        "if a < 0 { 0 - a } else { a };",
        "if a < 0 { 0 - a };",
        "match a { 0 => 1, _ => 2, };",
        "if let Some(v) = o { v } else { 2 };",
        "if a < 0 { let b = a; }",
        "for i in 0..a { i }",
    ] {
        let program = parsed(discarded).expect(discarded);
        assert!(verify::verify(&program).is_empty(), "{discarded}");
    }
}

#[test]
fn a_function_without_a_result_returns_no_value() {
    for body in [
        "return 5;",
        "if a > 3 { return 5; }",
        "return 0;",
        "for i in 0..a { return i; }",
    ] {
        let source = module(
            &format!("@id(\"f\")\nfn f(a: i64)\n{{\n    {body}\n}}"),
            "    f(1)",
        );
        let diagnostic = parse(&source, Path::new("decl.spx")).expect_err(body);
        assert_eq!(diagnostic.code, "SPX-P106", "{body}: {diagnostic}");
        assert!(
            diagnostic.message.contains("cannot return a value"),
            "{body}: {diagnostic}"
        );
    }
}
