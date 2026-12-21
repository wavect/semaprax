//! Private comparison helper. Publish nothing until the Project recheck succeeds.
use semaprax::{codegen, project, wasm};
use std::path::Path;

fn main() {
    let (native, core) =
        project::with_authenticated_project(Path::new("app/semaprax.toml"), |snapshot| {
            snapshot.check()?;
            let entry = snapshot.entry_program();
            Ok((
                codegen::emit_hir_c(entry).map_err(|error| vec![error])?,
                wasm::emit_resolved_module(entry).map_err(|error| vec![error])?,
            ))
        })
        .expect("verified Project entry");
    std::fs::write("entry.c", native).unwrap();
    std::fs::write("entry.wasm", core).unwrap();
}
