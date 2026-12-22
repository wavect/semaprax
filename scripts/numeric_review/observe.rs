//! Private fixture helper. Operates in a fresh directory populated by review.py.
use semaprax::{codegen, format, graph, hir, interpreter, parse, verify, wasm};
use std::fs;
use std::path::Path;

fn checked(source: &str) -> semaprax::ast::Program {
    let program = parse(source, "cases.spx").expect("parse");
    let diagnostics = verify::verify(&program);
    assert!(
        diagnostics.iter().all(|d| !d.severity.is_error()),
        "verification failed: {diagnostics:?}"
    );
    hir::resolve(&program).expect("resolve");
    program
}

fn main() {
    let ids = std::env::args().skip(1).collect::<Vec<_>>();
    assert!((1..=32).contains(&ids.len()));
    let source = fs::read_to_string("input.spx").unwrap();
    let original = checked(&source);
    let canonical = format::canonical(&original);
    let program = checked(&canonical);
    assert_eq!(format::canonical(&program), canonical);
    assert_eq!(graph::revision(&original), graph::revision(&program));
    let graph = graph::to_json(&program).expect("semantic graph");
    assert_eq!(graph::to_json(&original).unwrap(), graph);
    fs::write("graph.json", graph).unwrap();
    let path = Path::new("cases.spx");
    fs::write(path, &canonical).unwrap();
    fs::write("generated.c", codegen::emit_c(&program).expect("native C")).unwrap();
    wasm::build_web_with_scalar_exports(&program, Path::new("web"), &ids).expect("Core Wasm");
    for (i, id) in ids.into_iter().enumerate() {
        let run =
            interpreter::interpret(path, &id, &[], &interpreter::InterpreterOptions::default())
                .expect("interpret");
        interpreter::verify_envelope_against_source(&run.envelope, path).expect("source binding");
        fs::write(format!("observation-{i}.json"), run.envelope).unwrap();
    }
    assert_eq!(fs::read_to_string(path).unwrap(), canonical);
}
