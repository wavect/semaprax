//! Process environment for generated native programs launched by the CLI.

use std::path::Path;
use std::process::Command;

/// Pass only names validated by `granted_run`. Other launchers pass no names.
/// Keep raw values so the generated runtime still diagnoses invalid UTF-8.
pub(super) fn command(path: &Path, names: &[String]) -> Command {
    let mut child = Command::new(path);
    child.env_clear();
    #[cfg(windows)]
    if let Some(root) = std::env::var_os("SystemRoot") {
        child.env("SystemRoot", root);
    }
    for name in names {
        if let Some(value) = std::env::var_os(name) {
            child.env(name, value);
        }
    }
    child
}

#[cfg(test)]
#[path = "native_child/tests.rs"]
mod tests;
