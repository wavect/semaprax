use std::process::{Command, Output};

#[path = "../../tests/support/temp_dir.rs"]
mod temp_dir;

/// Preserve the script's argv order and keep all files alive until Node exits.
pub(crate) fn run_node(script: &str, modules: impl IntoIterator<Item = Vec<u8>>) -> Output {
    let dir = temp_dir::TempDir::new("component-node");
    let script_path = dir.path().join("check.mjs");
    std::fs::write(&script_path, script).unwrap();
    let mut node = Command::new("node");
    node.arg(script_path);
    for (index, bytes) in modules.into_iter().enumerate() {
        let path = dir.join(format!("{index}.wasm"));
        std::fs::write(&path, bytes).unwrap();
        node.arg(path);
    }
    node.output()
        .expect("Node is required by the existing Wasm gate")
}
