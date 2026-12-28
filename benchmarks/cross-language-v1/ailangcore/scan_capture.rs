//! Emit one checked native scan fixture on stdout, using the existing library.
use semaprax::{check, codegen, format, graph};
use std::io;

fn main() {
    let source = io::read_to_string(io::stdin()).unwrap();
    let program = check(&source, "scan.spx").unwrap();
    let canonical = format::canonical(&program);
    let second = check(&canonical, "scan.spx").unwrap();
    assert_eq!(format::canonical(&second), canonical);
    assert_eq!(
        graph::to_json(&program).unwrap(),
        graph::to_json(&second).unwrap()
    );
    print!("{}", codegen::emit_c(&program).unwrap());
}
