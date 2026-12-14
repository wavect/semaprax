//! Statement `if`: `if <condition> { <statements> }` with optional `else if`
//! and `else` branches in statement position, including `while` and `for`
//! bodies.
//!
//! It is parse-level sugar for the value discard
//! `let _if<n> = if <condition> { <statements>; 0 } else { 0 };`, so the
//! sugared corpus and its canonical spelling share one normalized tree, one graph, and one
//! result on the reference interpreter, native C, and Core Wasm. A statement
//! `if` that ends a block that needs a value keeps the diagnostics the value
//! grammar always produced.

use crate::backend_tools::command_available;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

use semaprax::interpreter::{self, InterpreterOptions};
use semaprax::{format, graph, hir, parse, verify};
use serde_json::Value;

#[path = "statement_if/scalar_expression.rs"]
mod scalar_expression;

#[path = "statement_if/guard_return.rs"]
mod guard_return;

#[path = "statement_if/exit_guard_semicolon.rs"]
mod exit_guard_semicolon;

static NEXT_ID: AtomicU64 = AtomicU64::new(0);

/// Copy-scalar statement `if`s in straight-line code and `while` bodies; the
/// Core Wasm profile admits all of it.
const SUGAR: &str = r#"module test.statement_if;

@id("stmt.tally")
fn tally(limit: i64) -> i64
{
    let mut evens = 0;
    let mut marks = 0;
    let mut i = 0;
    while i < limit {
        if i % 2 == 0 { evens = evens + 1; }
        if i == 3 { marks = marks + 100; } else if i == 5 { marks = marks + 1000; } else { marks = marks + 1; }
        if i > 7 {
            marks = marks + 5;
            if marks > 1110 { marks = marks - 1; }
        }
        i = i + 1;
        i < limit
    }
    evens * 10000 + marks
}

@id("stmt.clamp")
fn clamp(value: i64) -> i64
{
    let mut level = value;
    if level < 0 { level = 0; };
    if level > 100 { level = 100; } else { }
    if level == 50 { 7 } else { 8 }
    let _if1 = 2;
    if level == 42 { level = level * _if1; }
    level
}

@id("main")
fn main() -> i64
{
    tally(10) + clamp(-5) + clamp(500) + clamp(42)
}
"#;

/// Canonical source retains statement spelling and explicit branch values.
const CANONICAL: &str = r#"module test.statement_if;

@id("stmt.tally")
fn tally(limit: i64) -> i64
{
    let mut evens = 0;
    let mut marks = 0;
    let mut i = 0;
    while i < limit {
        if i % 2 == 0 { evens = evens + 1; }
        if i == 3 { marks = marks + 100; } else if i == 5 { marks = marks + 1000; } else { marks = marks + 1; }
        if i > 7 { marks = marks + 5; if marks > 1110 { marks = marks - 1; } }
        i = i + 1;
        i < limit
    }
    evens * 10000 + marks
}

@id("stmt.clamp")
fn clamp(value: i64) -> i64
{
    let mut level = value;
    if level < 0 { level = 0; }
    if level > 100 { level = 100; } else { }
    if level == 50 { 7 } else { 8 }
    let _if1 = 2;
    if level == 42 { level = level * _if1; }
    level
}

@id("main")
fn main() -> i64
{
    tally(10) + clamp(-5) + clamp(500) + clamp(42)
}
"#;

/// Explicitly authored old value-discard spelling remains a control for the
/// same runtime semantics, with its own canonical source revision.
const LOWERED: &str = r#"module test.statement_if;

@id("stmt.tally")
fn tally(limit: i64) -> i64
{
    let mut evens = 0;
    let mut marks = 0;
    let mut i = 0;
    while i < limit {
        let _if2 = if i % 2 == 0 { evens = evens + 1; 0 } else { 0 };
        let _if3 = if i == 3 { marks = marks + 100; 0 } else { if i == 5 { marks = marks + 1000; 0 } else { marks = marks + 1; 0 } };
        let _if5 = if i > 7 { marks = marks + 5; let _if4 = if marks > 1110 { marks = marks - 1; 0 } else { 0 }; 0 } else { 0 };
        i = i + 1;
        i < limit
    }
    evens * 10000 + marks
}

@id("stmt.clamp")
fn clamp(value: i64) -> i64
{
    let mut level = value;
    let _if6 = if level < 0 { level = 0; 0 } else { 0 };
    let _if7 = if level > 100 { level = 100; 0 } else { 0 };
    let _if8 = if level == 50 { 7 } else { 8 };
    let _if1 = 2;
    let _if9 = if level == 42 { level = level * _if1; 0 } else { 0 };
    level
}

@id("main")
fn main() -> i64
{
    tally(10) + clamp(-5) + clamp(500) + clamp(42)
}
"#;

/// tally(10): five even `i`; marks 100 (i=3) + 1000 (i=5) + 8 ones + 5 + 5,
/// minus 1 at i=8 and i=9 once past 1110 = 1116. clamp: 0, 100, 84.
const MAIN_RESULT: i64 = 50_000 + 1_116 + 100 + 84;

/// A statement `if` in a `for` body over an immutable `Vec<i64>`.
const FOR_BODY: &str = r#"module test.statement_if_for;

@id("main")
fn main() -> i64
{
    let mut building = vec_with_capacity<i64>(4usize);
    building = vec_push<i64>(building, 10);
    building = vec_push<i64>(building, 33);
    building = vec_push<i64>(building, 7);
    let values = building;
    let mut odd = 0;
    let mut big = 0;
    for item in values {
        if item % 2 == 1 { odd = odd + 1; }
        if item > 9 { big = big + item; } else if item > 5 { big = big + 1; }
        0
    }
    odd * 1000 + big
}
"#;

#[test]
fn literal_if_values_verify_in_a_large_scope_without_changing_owners() {
    let mut source = String::from(
        "module test.literal_ifs;\n@id(\"main\")\nfn main() -> i64 {\nlet text = \"still live\";\n",
    );
    for index in 0..1000 {
        source.push_str(&format!("let n{index} = if true {{ 1 }} else {{ 2 }};\n"));
    }
    source.push_str("string_len(text)\n}\n");
    let program = parse(&source, Path::new("literal-ifs.spx")).unwrap();
    assert!(verify::verify(&program).is_empty());
    let canonical = format::canonical(&program);
    let round = parse(&canonical, Path::new("literal-ifs.spx")).unwrap();
    assert!(verify::verify(&round).is_empty());
    assert_eq!(graph::revision(&program), graph::revision(&round));
}

#[test]
fn literal_if_keeps_condition_and_branch_type_diagnostic_locations() {
    for (body, code) in [
        ("if 1 { 1 } else { 2 }", "SPX-T210"),
        ("if true { 1 } else { false }", "SPX-T211"),
    ] {
        let source = format!(
            "module test.literal_if_error;\n@id(\"main\")\nfn main() -> i64 {{ {body} }}\n"
        );
        let path = Path::new("literal-if-error.spx");
        let program = parse(&source, path).unwrap();
        let semaprax::ast::ExprKind::Block { tail, .. } = &program.functions[0].body.kind else {
            panic!("function body must be a block");
        };
        let semaprax::ast::ExprKind::If { condition, .. } = &tail.kind else {
            panic!("tail must be an if");
        };
        let diagnostics = verify::verify(&program);
        assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
        assert_eq!(diagnostics[0].code, code);
        assert_eq!(diagnostics[0].path.as_deref(), path.to_str());
        assert_eq!(
            diagnostics[0].span,
            Some(if code == "SPX-T210" {
                condition.span
            } else {
                tail.span
            })
        );
    }
}

#[test]
fn statementful_literal_tail_branches_still_join_owner_availability() {
    let source = "module test.branch_owner; @id(\"main\") fn main() -> i64 { let text = \"x\"; let selected = if true { let consumed = string_concat(text, \"y\"); 1 } else { 2 }; string_len(text) }\n";
    let program = parse(source, Path::new("branch-owner.spx")).unwrap();
    let diagnostics = verify::verify(&program);
    assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
    assert_eq!(diagnostics[0].code, "SPX-O107");
    assert_eq!(diagnostics[0].path.as_deref(), Some("branch-owner.spx"));
    let start = source.rfind("text").unwrap();
    let span = diagnostics[0].span.unwrap();
    assert_eq!((span.start, span.end), (start, start + 4));
}

fn write_source(stem: &str, source: &str) -> std::path::PathBuf {
    let directory = std::env::temp_dir().join(format!(
        "semaprax-statement-if-{}-{stem}-{}",
        std::process::id(),
        NEXT_ID.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join("main.spx");
    std::fs::write(&path, source).unwrap();
    path
}

fn run(source: &str, native: bool) -> String {
    let path = write_source(if native { "native" } else { "run" }, source);
    let mut command = Command::new(env!("CARGO_BIN_EXE_semaprax"));
    command.arg("run").arg(&path);
    if native {
        command.arg("--native");
    }
    let output = command.output().unwrap();
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
    assert!(
        output.status.success(),
        "native={native}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

fn rejection(source: &str) -> semaprax::diagnostic::Diagnostic {
    parse(source, Path::new("statement-if.spx")).unwrap_err()
}

#[test]
fn statement_if_canonical_source_preserves_the_verified_value_discard() {
    let sugar = parse(SUGAR, Path::new("statement-if.spx")).unwrap();
    assert!(verify::verify(&sugar).is_empty());
    assert_eq!(format::canonical(&sugar), CANONICAL);
    let canonical = parse(CANONICAL, Path::new("statement-if.spx")).unwrap();
    assert_eq!(format::canonical(&canonical), CANONICAL);
    assert_eq!(graph::revision(&sugar), graph::revision(&canonical));
    let json = graph::to_json(&sugar).unwrap();
    assert_eq!(json, graph::to_json(&canonical).unwrap());
    let document: Value = serde_json::from_str(&json).unwrap();
    let mut pending = vec![&document];
    let mut ifs = 0;
    while let Some(node) = pending.pop() {
        match node {
            Value::Object(map) => {
                if map.get("kind").and_then(Value::as_str) == Some("if") {
                    ifs += 1;
                }
                pending.extend(map.values());
            }
            Value::Array(items) => pending.extend(items),
            _ => {}
        }
    }
    // Eight discarded `if`s plus the nested `else if`.
    assert_eq!(ifs, 9, "if nodes in the graph");
    hir::validate(&hir::resolve(&sugar).unwrap()).unwrap();
}

#[test]
fn statement_if_runs_identically_on_the_interpreter_and_native_c() {
    let path = write_source("interpret", SUGAR);
    let result = interpreter::interpret(&path, "main", &[], &InterpreterOptions::default())
        .unwrap_or_else(|errors| panic!("{errors:?}"));
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
    let envelope: Value = serde_json::from_str(&result.envelope).unwrap();
    assert_eq!(
        envelope["payload"]["outcome"]["value"],
        MAIN_RESULT.to_string()
    );
    assert_eq!(run(SUGAR, false), MAIN_RESULT.to_string());
    assert_eq!(run(FOR_BODY, false), "2044");
    assert_eq!(run(LOWERED, false), MAIN_RESULT.to_string());
    if command_available("clang") {
        assert_eq!(run(SUGAR, true), MAIN_RESULT.to_string());
        assert_eq!(run(FOR_BODY, true), "2044");
    }
}

const NODE_RUNNER: &str = r#"import { readFile } from "node:fs/promises";
const bytes = await readFile(process.argv[2]);
const SPX_MIN = -(2n ** 63n), SPX_MAX = 2n ** 63n - 1n;
const bounded = (value) => {
  if (value < SPX_MIN || value > SPX_MAX) throw new RangeError("checked failure");
  return value;
};
const { instance } = await WebAssembly.instantiate(bytes, { env: {
  spx_add: (a, b) => bounded(a + b),
  spx_sub: (a, b) => bounded(a - b),
  spx_mul: (a, b) => bounded(a * b),
  spx_div: (a, b) => { if (b === 0n || (a === SPX_MIN && b === -1n)) throw new RangeError("division"); return a / b; },
  spx_rem: (a, b) => { if (b === 0n || (a === SPX_MIN && b === -1n)) throw new RangeError("remainder"); return a % b; },
  spx_neg: (a) => bounded(-a),
  spx_contract_fail: () => { throw new Error("contract"); },
}});
console.log(String(instance.exports.semaprax_main()));
"#;

#[test]
fn statement_if_runs_on_core_wasm() {
    if !command_available("node") {
        return;
    }
    let program = parse(SUGAR, Path::new("statement-if.spx")).unwrap();
    let bytes = semaprax::wasm::emit_module(&program).unwrap();
    let canonical = parse(CANONICAL, Path::new("statement-if.spx")).unwrap();
    assert_eq!(bytes, semaprax::wasm::emit_module(&canonical).unwrap());
    let lowered = parse(LOWERED, Path::new("statement-if.spx")).unwrap();
    assert_eq!(bytes, semaprax::wasm::emit_module(&lowered).unwrap());
    let path = write_source("wasm", SUGAR);
    let directory = path.parent().unwrap();
    std::fs::write(directory.join("program.wasm"), bytes).unwrap();
    std::fs::write(directory.join("runner.mjs"), NODE_RUNNER).unwrap();
    let output = Command::new("node")
        .arg(directory.join("runner.mjs"))
        .arg(directory.join("program.wasm"))
        .output()
        .unwrap();
    let _ = std::fs::remove_dir_all(directory);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        MAIN_RESULT.to_string()
    );
}

#[test]
fn a_statement_if_cannot_end_a_block_that_needs_a_value() {
    let diagnostic = rejection(
        "module t;\n@id(\"main\")\nfn main() -> i64\n{\n    let mut x = 0;\n    if x == 0 { x = 1; }\n}\n",
    );
    assert_eq!(diagnostic.code, "SPX-P203");
    assert!(
        diagnostic
            .help
            .as_deref()
            .is_some_and(|help| help.contains("statement `if` yields no value")),
        "{diagnostic}"
    );
    // A valued `if` without `else` at the tail keeps its missing-else rule.
    let diagnostic =
        rejection("module t;\n@id(\"main\")\nfn main() -> i64\n{\n    if true { 42 }\n}\n");
    assert_eq!(diagnostic.code, "SPX-P104");
    assert_eq!(diagnostic.message, "expected `else`");
}

#[test]
fn statement_if_keeps_the_statement_rules_inside_its_branches() {
    // An expression statement stays refused inside a branch.
    let diagnostic = rejection(
        "module t;\n@id(\"main\")\nfn main() -> i64\n{\n    let x = 0;\n    if x == 0 { string_len(\"a\"); }\n    x\n}\n",
    );
    assert_eq!(diagnostic.code, "SPX-P106");
    // An intermediate valued scalar if is a checked scalar discard.
    let program = semaprax::check(
        "module t; @id(\"main\") fn main()->i64 { let x=0; if x==0 { true } else { false }; x }",
        "statement-if.spx",
    )
    .unwrap();
    let canonical = format::canonical(&program);
    assert_eq!(
        canonical,
        format::canonical(&parse(&canonical, "statement-if.spx").unwrap())
    );
    // The branches of a statement `if` are checked like any value `if`.
    let program = parse(
        "module t;\n@id(\"main\")\nfn main() -> i64\n{\n    let x = 0;\n    if x { }\n    x\n}\n",
        Path::new("statement-if.spx"),
    )
    .unwrap();
    let diagnostics = verify::verify(&program);
    assert!(
        diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == "SPX-T210"),
        "{diagnostics:?}"
    );
}

#[test]
fn a_branch_value_is_discarded_by_its_own_binding() {
    let source = "module t;\n\n@id(\"main\")\nfn main() -> i64\n{\n    let mut x = 1;\n    if x == 1 { x = 2; x == 2 }\n    x\n}\n";
    let program = parse(source, Path::new("statement-if.spx")).unwrap();
    assert!(verify::verify(&program).is_empty());
    assert!(format::canonical(&program).contains("if x == 1 { x = 2; x == 2 }"));
    assert_eq!(run(source, false), "2");
}

#[test]
fn statement_if_provenance_preserves_authored_names_and_explicit_zero_branches() {
    let source = r#"module test.statement_if_provenance;
@id("main") fn main()->i64 {
 let _if1=if true {0}else{0};
 let _if2=3;
 let mut x=0;
 if true {x=x+1;0}else{0}
 if true {x=x+1;}else{0}
 if true {x=x+1;}
 let value=if false {1}else{2};
 x+value+_if1+_if2
}
"#;
    let parsed = semaprax::check(source, "statement-if-provenance.spx").unwrap();
    let canonical = format::canonical(&parsed);
    assert!(canonical.contains("let _if1 = if true { 0 } else { 0 };"));
    assert!(canonical.contains("if true { x = x + 1; 0 } else { 0 }"));
    assert!(canonical.contains("if true { x = x + 1; } else { 0 }"));
    assert!(canonical.contains("if true { x = x + 1; }\n"));
    assert!(!canonical.contains("let _if3"));
    let round = semaprax::check(&canonical, "statement-if-provenance.spx").unwrap();
    assert_eq!(format::canonical(&round), canonical);
    assert_eq!(
        graph::to_json(&parsed).unwrap(),
        graph::to_json(&round).unwrap()
    );
    assert_eq!(run(source, false), "8");
    if command_available("clang") {
        assert_eq!(run(source, true), "8");
    }
    if command_available("node") {
        let path = write_source("provenance-wasm", source);
        let directory = path.parent().unwrap();
        std::fs::write(
            directory.join("program.wasm"),
            semaprax::wasm::emit_module(&parsed).unwrap(),
        )
        .unwrap();
        std::fs::write(directory.join("runner.mjs"), NODE_RUNNER).unwrap();
        let output = Command::new("node")
            .arg(directory.join("runner.mjs"))
            .arg(directory.join("program.wasm"))
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "8");
        std::fs::remove_dir_all(directory).unwrap();
    }
}

#[test]
fn altered_normalization_never_hides_an_authored_else_value() {
    let mut program = parse(
        "module t; @id(\"main\") fn main()->i64 {if true {let x=1;} 0}",
        "statement-if-altered.spx",
    )
    .unwrap();
    let semaprax::ast::ExprKind::Block { statements, .. } = &mut program.functions[0].body.kind
    else {
        unreachable!()
    };
    let semaprax::ast::Statement::Let { value, .. } = &mut statements[0] else {
        unreachable!()
    };
    let semaprax::ast::ExprKind::If { else_branch, .. } = &mut value.kind else {
        unreachable!()
    };
    let semaprax::ast::ExprKind::Block { tail, .. } = &mut else_branch.kind else {
        unreachable!()
    };
    tail.kind = semaprax::ast::ExprKind::Int(17);
    let canonical = format::canonical(&program);
    assert!(canonical.contains("let _if1 = if true { let x = 1; 0 } else { 17 };"));
    semaprax::check(&canonical, "statement-if-altered.spx").unwrap();
}
