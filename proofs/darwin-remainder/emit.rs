//! Emit unchanged C for an independently checked, canonical module.
use semaprax::{codegen, format, graph, hir, interpreter, parse, verify};
use std::fs;

fn main() {
    let source = fs::read_to_string("remainder.spx").unwrap();
    let program = parse(&source, "remainder.spx").unwrap();
    assert!(verify::verify(&program).is_empty());
    hir::resolve(&program).unwrap();
    assert_eq!(format::canonical(&program), source);
    let doc = graph::to_json(&program).unwrap();
    fs::write("graph.json", doc).unwrap();
    fs::write("generated.c", codegen::emit_c(&program).unwrap()).unwrap();
    let path = std::path::Path::new("remainder.spx");
    let args: Vec<_> = std::env::args().skip(1).collect();
    assert!(args.len() <= 242 && args.len() % 2 == 0);
    for (i, pair) in args.chunks_exact(2).enumerate() {
        let run = interpreter::interpret(
            path,
            "lib.remainder",
            pair,
            &interpreter::InterpreterOptions::default(),
        )
        .unwrap();
        interpreter::verify_envelope_against_source(&run.envelope, path).unwrap();
        fs::write(format!("case-{i}.json"), run.envelope).unwrap();
    }
    assert_eq!(fs::read_to_string(path).unwrap(), source);
}
