//! Runs the built `semaprax` for documentation that quotes it.

use std::path::Path;
use std::process::{Command, Output};

pub(super) fn semaprax(directory: &Path, arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .args(arguments)
        .current_dir(directory)
        .output()
        .expect("run semaprax")
}

/// The stdout of a command that must succeed.
pub(super) fn stdout(directory: &Path, arguments: &[&str]) -> String {
    let output = semaprax(directory, arguments);
    assert!(
        output.status.success(),
        "semaprax {arguments:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).expect("UTF-8 output")
}
