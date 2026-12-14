use crate::backend_tools::command_available;
use std::path::Path;

use semaprax::{codegen, format, graph, parse, verify};

const CLASSES: &str = r#"module test.classes;

@id("demo.point")
class Point {
    @id("demo.point.x")
    x: i64,
    @id("demo.point.tag")
    tag: bool,

    @id("demo.point.get")
    fn get(self: Point) -> i64
{
        self.x
    }

    @id("demo.point.combine")
    fn combine(self: Point, other: Point) -> i64
{
        if self.tag && other.tag { self.x + other.x } else { self.x - other.x }
    }
}

@id("app.main")
fn main() -> i64
{
    let left = Point { x: 20, tag: true };
    let right = Point { x: 22, tag: true };
    let mixed = Point { x: 50, tag: false };
    if left.get() == 20 && left.combine(right) == 42 && left.combine(mixed) == -30 { 42 } else { 1 }
}
"#;

const INHERITANCE: &str = r#"module test.inheritance;

@id("demo.a")
class A { @id("demo.a.x") x: i64, }

@id("demo.b")
class B : A { @id("demo.b.y") y: i64, }

@id("app.main")
fn main() -> i64 { 0 }
"#;

fn parse_ok(source: &str) -> semaprax::ast::Program {
    parse(source, Path::new("classes.spx")).expect("class program must parse")
}

#[test]
fn class_programs_round_trip_canonically() {
    let program = parse_ok(CLASSES);
    assert!(verify::verify(&program).is_empty());
    let canonical = format::canonical(&program);
    assert_eq!(canonical, CLASSES);
    let reparsed = parse(&canonical, Path::new("classes-canonical.spx")).unwrap();
    assert_eq!(format::canonical(&reparsed), canonical);
}

#[test]
fn class_graph_json_exposes_deterministic_class_nodes() {
    let program = parse_ok(CLASSES);
    let json = graph::to_json(&program).unwrap();
    assert!(json.contains("\"kind\":\"class\""), "{json}");
    assert!(json.contains("\"id\":\"demo.point\""));
    assert!(json.contains("\"id\":\"demo.point.get\""));
    assert!(json.contains("\"id\":\"demo.point.x\""));
    // Non-class graphs stay untouched by the additive class projection.
    let scalar = parse(
        "module t;\n@id(\"t.main\") fn main() -> i64 { 0 }\n",
        Path::new("scalar.spx"),
    )
    .unwrap();
    let scalar_json = graph::to_json(&scalar).unwrap();
    assert!(!scalar_json.contains("\"kind\":\"class\""));
}

#[test]
fn native_class_methods_execute_identically_at_o0_and_o2() {
    if !command_available("clang") {
        return;
    }
    let program = parse_ok(CLASSES);
    let generated = codegen::emit_c(&program).unwrap();
    crate::probes::assert_native_main_exit_at_o0_o2(&generated, "class", 42);
}

#[test]
fn wasm_class_programs_match_native_results_in_node() {
    if !command_available("node") {
        return;
    }
    let program = parse_ok(CLASSES);
    let result = crate::probes::verify_web(&program, &[]);
    assert!(
        result.status.success(),
        "node failed: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&result.stdout).trim(), "42");
}

#[test]
fn inheritance_syntax_is_admitted_and_verifies_cleanly() {
    // Class Inheritance v1 admits `class Child : Parent`; the previously
    // rejected syntax now parses, round-trips canonically, and verifies.
    let program = parse(INHERITANCE, Path::new("inheritance.spx")).expect("must parse");
    assert!(verify::verify(&program).is_empty());
    let canonical = format::canonical(&program);
    assert!(canonical.contains("class B : A"), "{canonical}");
    let reparsed = parse(&canonical, Path::new("inheritance-canonical.spx")).unwrap();
    assert_eq!(format::canonical(&reparsed), canonical);
}
