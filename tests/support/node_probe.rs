use crate::temp_dir::TempDir;
use std::process::{Command, Output};

pub(crate) fn run_node_probe(bytes: &[u8], script: &str, args: &[String]) -> Output {
    let dir = TempDir::new("node-probe");
    let module = dir.join("probe.wasm");
    let runner = dir.join("probe.mjs");
    std::fs::write(&module, bytes).unwrap();
    std::fs::write(&runner, script).unwrap();
    Command::new("node")
        .arg(runner)
        .arg(module)
        .args(args)
        .output()
        .unwrap()
}
