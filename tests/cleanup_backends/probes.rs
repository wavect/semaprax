use crate::temp_dir::TempDir;
use std::process::{Command, Output};

pub(super) fn command_available(name: &str) -> bool {
    Command::new(name).arg("--version").output().is_ok()
}

pub(super) fn run_node_probe(bytes: &[u8], script: &str, args: &[String]) -> Output {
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

pub(super) fn check_variant_tags(generated: &str, probe: &str, label: &str) {
    crate::native_probe::with_native_probe(generated, probe, label, |executable, optimization| {
        let executed = Command::new(executable).output().unwrap();
        assert!(
            executed.status.success(),
            "{label} failed at {optimization}: {} {}",
            executed.status,
            String::from_utf8_lossy(&executed.stderr)
        );
        let invalid = Command::new(executable)
            .arg("invalid-tag")
            .output()
            .unwrap();
        let stderr = String::from_utf8_lossy(&invalid.stderr);
        assert!(
            !invalid.status.success() && stderr.contains("invalid variant tag"),
            "{label} invalid tag at {optimization}: {} {stderr}",
            invalid.status
        );
    });
}

pub(super) fn interpret_source(
    source: &str,
    function: &str,
    label: &str,
) -> semaprax::interpreter::Interpretation {
    use semaprax::interpreter::{interpret, InterpreterOptions};
    let dir = TempDir::new("interpreter-probe");
    let path = dir.join("program.spx");
    std::fs::write(&path, source).unwrap();
    interpret(&path, function, &[], &InterpreterOptions::default())
        .unwrap_or_else(|diagnostics| panic!("interpreter rejected {label}: {diagnostics:?}"))
}
