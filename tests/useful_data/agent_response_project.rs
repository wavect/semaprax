//! The offline agent-response example carried end to end.
//!
//! `examples/agent-response-project` is the first example project that takes a
//! bundled `[dependencies]` edge on a standard-library package, so this module
//! proves the whole closure - the project plus the vendored
//! `std.data.json.doc` source - checks, formats canonically, and returns `0`
//! from both its entry and its conformance module on the interpreter, on
//! native C11 at `-O0` and `-O2`, and on Core Wasm under Node.
//!
//! [Bounded JSON Scanner v1] owns the JSON contract the project consumes.
//!
//! [Bounded JSON Scanner v1]: ../../docs/BOUNDED-JSON-SCANNER-V1.md

use std::path::{Path, PathBuf};

use semaprax::{format, parse, project};

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/agent-response-project")
}

/// Every module of the example is canonical, so `semaprax fmt --check` over the
/// project cannot start passing because a source drifted out of the gate.
#[test]
fn every_module_is_canonical() {
    for source in [
        "src/app.spx",
        "src/report.spx",
        "src/scan.spx",
        "src/tests.spx",
        "src/verdict.spx",
    ] {
        let path = fixture().join(source);
        let text = std::fs::read_to_string(&path).unwrap();
        let program = parse(&text, &path).unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(
            format::canonical(&program),
            text,
            "{source} is not canonical"
        );
    }
}

/// The manifest takes the bundled standard dependency, and the workspace the
/// compiler authenticates carries that package's immutable source rather than
/// anything the project vendored by hand.
#[test]
fn the_project_links_the_bundled_json_document_layer() {
    project::with_authenticated_project(&fixture().join("semaprax.toml"), |snapshot| {
        snapshot.check()?;
        assert!(snapshot
            .workspace_manifest()
            .contains("dependencies/std.data.json.doc/0.1.0/doc.spx"));
        let public = snapshot.retain_revision();
        let ids = public
            .public_api_program()
            .functions
            .iter()
            .map(|function| function.id.clone())
            .collect::<Vec<_>>();
        for selected in snapshot.manifest().web_exports() {
            assert!(
                ids.iter().any(|id| id.as_str() == selected.as_str()),
                "missing selected export root {selected}"
            );
            assert!(snapshot.semantic_graph().contains(selected));
        }
        Ok(())
    })
    .unwrap();
}

/// Entry and conformance both return `0` on all three execution lanes.
#[test]
fn entry_and_conformance_return_zero_on_interpreter_native_and_wasm() {
    crate::backend::check_byte_project(&fixture());
}
