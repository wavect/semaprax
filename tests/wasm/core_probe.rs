//! Node is required for these Core Wasm assertions. Each caller checks its
//! own artifact inventory and retains the directory on failure.
use std::io::Write as _;
use std::path::Path;
use std::process::Command;

pub(super) fn write_new(path: &Path, bytes: &[u8]) {
    std::fs::File::create_new(path)
        .unwrap()
        .write_all(bytes)
        .unwrap();
}

pub(super) fn run_assertions(script: &str, input: &Path) {
    let result = Command::new("node")
        .args(["--input-type=module", "--eval", script])
        .arg(input)
        .output()
        .expect("Node is required for Core Wasm assertions");
    assert!(
        result.status.success(),
        "{} stdout={} stderr={}",
        input.display(),
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
    assert!(result.stdout.is_empty());
    assert!(result.stderr.is_empty());
}
