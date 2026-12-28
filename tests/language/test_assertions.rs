//! `assert(condition);` and `assert_eq(a, b);` end a test function early.

use crate::backend_tools::command_available;
use std::path::Path;

use semaprax::{format, graph, parse, verify};

/// `main` packs each function's result into one decimal digit.
const SUGAR: &str = r#"module test.assertions;

@id("twice")
fn twice(n: i64) -> i64
{
    n * 2
}

@id("passes")
fn test_passes() -> i64
{
    let text = string_concat("a", "b");
    assert(twice(2) == 4 && !(twice(1) == 3));
    assert_eq(twice(2), 4);
    assert_eq(text, "ab");
    let counts = map_new(4usize);
    assert_eq(map_len<string, i64>(counts), 0usize);
    0
}

@id("second")
fn test_second() -> i64
{
    assert(true);
    assert_eq(twice(2), 5);
    assert(false);
    0
}

@id("looping")
fn test_looping() -> i64
{
    for i in 0..5 {
        assert(i >= 0);
        if i > 1 {
            assert_eq(twice(i), 2);
        }
    }
    assert(false);
    0
}

@id("no_result")
fn test_no_result()
{
    assert(twice(3) == 6);
    assert(twice(3) == 7);
}

@id("main")
fn main() -> i64
{
    test_passes() + test_second() * 10 + test_looping() * 100 + test_no_result() * 1000
}
"#;
const EXPECTED: &str = "2220";

fn program(source: &str) -> semaprax::ast::Program {
    parse(source, Path::new("assertions.spx")).unwrap_or_else(|error| panic!("{error}\n{source}"))
}

#[test]
fn test_assertions_have_the_same_canonical_text_and_graph() {
    let sugar = program(SUGAR);
    let errors = verify::verify(&sugar);
    assert!(errors.is_empty(), "{errors:?}");
    let canonical = format::canonical(&sugar);
    assert!(!canonical.contains("assert("), "{canonical}");
    assert!(!canonical.contains("assert_eq"), "{canonical}");
    let explicit = program(&canonical);
    assert_eq!(format::canonical(&explicit), canonical);
    assert_eq!(
        graph::to_json(&sugar).unwrap(),
        graph::to_json(&explicit).unwrap()
    );

    let assertions = "assert(true);\n    assert_eq(twice(2), 5);\n    assert(false);";
    assert_eq!(SUGAR.matches(assertions).count(), 1);
    let written = SUGAR.replace(
        assertions,
        "if !true { return 1; }\n    if twice(2) != 5 { return 2; }\n    if !false { return 3; }",
    );
    assert_eq!(format::canonical(&program(&written)), canonical);
}

#[test]
fn test_assertions_return_their_position_on_the_interpreter_and_native_c() {
    for native in [false, true] {
        if native && !command_available("clang") {
            continue;
        }
        let output = crate::probes::run_cli(SUGAR, "assertions", native);
        assert!(
            output.status.success(),
            "native={native}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), EXPECTED);
    }
}

const NODE_RUNNER: &str = r#"import { readFile } from "node:fs/promises";
const bytes = await readFile(process.argv[2]);
const { instance } = await WebAssembly.instantiate(bytes, { env: {
  spx_add: (a, b) => a + b,
  spx_sub: (a, b) => a - b,
  spx_mul: (a, b) => a * b,
  spx_div: (a, b) => a / b,
  spx_rem: (a, b) => a % b,
  spx_neg: (a) => -a,
  spx_contract_fail: () => { throw new Error("contract"); },
}});
console.log(String(instance.exports.semaprax_main()));
"#;

#[test]
fn test_assertions_return_their_position_on_wasm() {
    if !command_available("node") {
        return;
    }
    let mut scalar = SUGAR.to_owned();
    for owned in [
        "    let text = string_concat(\"a\", \"b\");\n",
        "    assert_eq(text, \"ab\");\n",
        "    let counts = map_new(4usize);\n",
        "    assert_eq(map_len<string, i64>(counts), 0usize);\n",
    ] {
        assert_eq!(scalar.matches(owned).count(), 1, "{owned}");
        scalar = scalar.replace(owned, "");
    }
    let bytes = semaprax::wasm::emit_module(&program(&scalar)).unwrap();
    let output = crate::node_probe::run_node_probe(&bytes, NODE_RUNNER, &[]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), EXPECTED);
}

#[test]
fn test_assertions_are_refused_where_they_have_no_meaning() {
    let ordinary = |statement: &str| {
        format!("module test.a;\n@id(\"main\")\nfn main() -> i64\n{{\n    {statement}\n    0\n}}\n")
    };
    let test = |statement: &str| ordinary(statement).replace("fn main", "fn test_main");
    for (source, message, help) in [
        (
            ordinary("assert(1 == 1);"),
            "statement of test functions",
            "`requires condition`",
        ),
        (
            ordinary("assert_eq(1, 1);"),
            "statement of test functions",
            "`ensures condition`",
        ),
        (
            test("assert(1 == 1);").replace("test_main()", "test_main(n: i64)"),
            "statement of test functions",
            "fn test_<name>() -> i64",
        ),
        (test("assert!(1 == 1);"), "not a macro", "without `!`"),
        (test("assert_eq!(1, 1);"), "not a macro", "without `!`"),
        (
            test("assert(1 == 1, \"one\");"),
            "takes one condition",
            "without a message",
        ),
        (test("assert_eq(1);"), "takes two values", "assert_eq(a, b)"),
        (
            test("assert_eq(1, 1, \"one\");"),
            "takes two values",
            "without a message",
        ),
        (
            test("assert();"),
            "takes one condition",
            "assert(condition)",
        ),
        (test("assert(1 == 1)"), "without a value", "end it with `;`"),
    ] {
        let diagnostic = parse(&source, Path::new("assertions.spx")).expect_err(&source);
        assert_eq!(diagnostic.code, "SPX-P106", "{diagnostic}");
        assert!(diagnostic.message.contains(message), "{diagnostic}");
        assert!(
            diagnostic.help.as_deref().unwrap_or("").contains(help),
            "{diagnostic}"
        );
    }
}

/// A file that declares the name keeps its own function.
#[test]
fn test_assertions_leave_a_declared_function_alone() {
    let source = "module test.a;\n@id(\"assert\")\nfn assert(ok: bool) -> i64\n{\n    if ok { 7 } else { 8 }\n}\n@id(\"main\")\nfn main() -> i64\n{\n    let _ = assert(true);\n    assert(false);\n    assert(true)\n}\n";
    let program = program(source);
    assert!(verify::verify(&program).is_empty());
    assert!(format::canonical(&program).contains("assert(false)"));
}

#[test]
fn test_assertions_split_comparisons_and_keep_generic_calls() {
    let source = r#"module test.bounds;
@id("order.zero") fn zero() -> i64 { 0 }
@id("order.first") fn first<T, U>(left: T, right: U) -> T { left }
@id("order.case")
fn test_order() -> i64 {
    let A = 1;
    let B = 0;
    let rows: Vec<Vec<i64>> = [[1]];
    assert_eq(0 < A, A > (0));
    assert_eq((0) < A, A > (0));
    assert_eq(zero() < A, A > (0));
    assert_eq((first)<i64, bool>(1, true), 1);
    assert_eq(vec_len<Vec<i64>>(rows), 1usize);
    assert_eq(zero() < A, B > (0));
    0
}
@id("app.main") fn main() -> i64 { test_order() }
"#;
    let sugar = program(source);
    let diagnostics = verify::verify(&sugar);
    assert!(
        diagnostics.iter().all(|d| !d.severity.is_error()),
        "{diagnostics:?}"
    );
    let canonical = format::canonical(&sugar);
    let explicit = program(&canonical);
    assert_eq!(format::canonical(&explicit), canonical);
    assert_eq!(
        graph::to_json(&sugar).unwrap(),
        graph::to_json(&explicit).unwrap()
    );
    let output = crate::probes::run_cli(source, "assert_order", false);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "6");

    let extra = source.replace("0 < A, A > (0)", "0 < A, A > (0), false");
    let diagnostic = parse(&extra, Path::new("assertions.spx")).unwrap_err();
    assert_eq!(diagnostic.code, "SPX-P106", "{diagnostic}");
    assert!(diagnostic.message.contains("takes two values"));
}

#[test]
fn test_assertions_keep_the_comma_after_a_nested_type() {
    // The parser must forward both types to the verifier, even when the
    // generic profile refuses the first type as a substitution (SPX-T225).
    let source = r#"module test.types;
@id("order.second") fn second<T, U>(x: T, y: U) -> U { y }
@id("order.case")
fn test_types() -> i64 {
    let x = Option<i64>::Some { value: 1 };
    assert_eq(second<Option<i64>, bool>(x, true), true);
    0
}
@id("app.main") fn main() -> i64 { test_types() }
"#;
    let written = source.replace(
        "assert_eq(second<Option<i64>, bool>(x, true), true);",
        "if second<Option<i64>, bool>(x, true) != true { return 1; }",
    );
    let sugar = program(source);
    assert_eq!(
        format::canonical(&sugar),
        format::canonical(&program(&written))
    );
    let diagnostics = verify::verify(&sugar);
    assert!(
        diagnostics.iter().any(|d| d.code == "SPX-T225"),
        "{diagnostics:?}"
    );
}
