//! Exercise the production C emitter, with no edits to generated code.
use semaprax::{codegen, format, graph, hir, parse, verify};
use std::fs;

fn main() {
    let source = fs::read_to_string("source.spx").unwrap();
    let program = parse(&source, "source.spx").unwrap();
    assert!(verify::verify(&program).is_empty());
    hir::validate(&hir::resolve(&program).unwrap()).unwrap();
    assert_eq!(format::canonical(&program), source);
    fs::write("graph.json", graph::to_json(&program).unwrap()).unwrap();
    fs::write("generated.c", codegen::emit_c(&program).unwrap()).unwrap();
}
