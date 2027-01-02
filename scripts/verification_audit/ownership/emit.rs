//! Emit the exact C11 program used by the ownership trace probe. The host
//! observes allocation and release calls without editing generated code.
#![forbid(unsafe_code)]

use std::path::Path;

fn main() {
    let source = std::fs::read_to_string("fixture.spx").expect("read staged fixture");
    let program = semaprax::parse(&source, Path::new("fixture.spx")).expect("parse fixture");
    let diagnostics = semaprax::verify::verify(&program);
    assert!(
        diagnostics.iter().all(|d| !d.severity.is_error()),
        "{diagnostics:?}"
    );
    let generated = semaprax::codegen::emit_c(&program).expect("emit C11");
    print!("{generated}");
}
