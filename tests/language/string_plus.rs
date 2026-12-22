//! String `+` and `+=`: parse-level spelling of `string_concat`.

use crate::backend_tools::command_available;
use std::path::Path;

use semaprax::{format, graph, parse, verify};

const PLUS: &str = r#"module test.string_plus;

@id("plus.label")
fn label(count: i64) -> string
{
    "n=" + string_from_i64(count)
}

@id("plus.join")
fn join(left: string, right: string) -> string
{
    left + right
}

@id("main")
fn main() -> i64
{
    let mut line = "";
    for i in 0..3 {
        line += string_from_i64(i) + ",";
    }
    let add = fn(line: i64) -> i64 { line + 1 };
    let copy: string = label(7) + ";" + line;
    let text = join(copy, "!" + "?");
    if text == "n=7;0,1,2,!?" { add(41) } else { 0 }
}
"#;

fn program(source: &str) -> semaprax::ast::Program {
    parse(source, Path::new("plus.spx")).unwrap()
}

fn body(statements: &str) -> String {
    format!("module test.s;\n@id(\"main\")\nfn main() -> i64\n{{\n{statements}\n}}\n")
}

fn codes(source: &str) -> Vec<String> {
    verify::verify(&program(source))
        .into_iter()
        .filter(|item| item.severity.is_error())
        .map(|item| item.code.to_string())
        .collect()
}

#[test]
fn string_plus_is_the_explicit_call() {
    let plus = program(PLUS);
    let errors = verify::verify(&plus);
    assert!(errors.is_empty(), "{errors:?}");
    let canonical = format::canonical(&plus);
    for explicit in [
        "string_concat(\"n=\", string_from_i64(count))",
        "string_concat(left, right)",
        "line = string_concat(line, string_concat(string_from_i64(i), \",\"));",
        "string_concat(string_concat(label(7), \";\"), line)",
        "line + 1",
    ] {
        assert!(canonical.contains(explicit), "{explicit}\n{canonical}");
    }
    let explicit = program(&canonical);
    assert_eq!(format::canonical(&explicit), canonical);
    assert_eq!(
        graph::to_json(&plus).unwrap(),
        graph::to_json(&explicit).unwrap()
    );
}

#[test]
fn string_plus_runs_on_the_interpreter_and_native_c() {
    let run = |native| {
        let output = crate::probes::run_cli(PLUS, "string-plus", native);
        assert!(
            output.status.success(),
            "native={native}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).trim().to_owned()
    };
    assert_eq!(run(false), "42");
    if command_available("clang") {
        assert_eq!(run(true), "42");
    }
}

/// A name is a string only where that declaration is in scope.
#[test]
fn numeric_names_beside_string_names_keep_their_addition() {
    let source = body(
        "    let a = if 1 == 1 { let s = \"a\"; string_len(s) } else { 0 };\n    let s = 4;\n    a + s + 1",
    );
    assert!(codes(&source).is_empty());
    assert!(format::canonical(&program(&source)).contains("a + s + 1"));
    let effects = "module test.s;\npermit { process.stdout.write }\n@id(\"f\")\nfn f(s: string) -> i64\n    uses { process.stdout.write }\n{\n    string_len(s + \"b\")\n}\n@id(\"main\")\nfn main() -> i64\n{\n    let s = 1;\n    s + 1\n}\n";
    let canonical = format::canonical(&program(effects));
    assert!(canonical.contains("string_concat(s, \"b\")"), "{canonical}");
    assert!(canonical.contains("s + 1"), "{canonical}");
}

#[test]
fn string_plus_stays_closed_for_numbers_other_operators_and_contracts() {
    for expression in ["\"a\" + 1", "1 + \"a\"", "\"a\" - \"b\"", "\"a\" * 3"] {
        let source = body(&format!("    let x = {expression};\n    0"));
        assert!(
            codes(&source).iter().any(|code| code == "SPX-T250"),
            "{expression}: {:?}",
            codes(&source)
        );
    }
    let contract = "module test.s;\n@id(\"f\")\nfn f(a: string) -> i64\n    requires a + a == \"xx\"\n{\n    1\n}\n@id(\"main\")\nfn main() -> i64\n{\n    0\n}\n";
    assert!(codes(contract).iter().any(|code| code == "SPX-T250"));
}

/// Concatenation consumes named operands exactly as the call does.
#[test]
fn string_plus_consumes_its_operands() {
    let source = body(
        "    let a = \"x\";\n    let b = \"y\";\n    let c = a + b;\n    string_len(c) + string_len(a)",
    );
    assert_eq!(codes(&source), ["SPX-O101"]);
}
