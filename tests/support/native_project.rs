//! Publish a generated Rust package through the unpublished CLI.
use std::path::Path;
use std::process::{Command, Output};
use std::sync::{Mutex, MutexGuard};

/// Keep real compiler and archiver publication sequences disjoint inside
/// each harness. A rename comparison can hold the guard across both builds.
pub(crate) fn publication_guard() -> MutexGuard<'static, ()> {
    static PUBLICATION: Mutex<()> = Mutex::new(());
    PUBLICATION
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub(crate) fn build_rust(root: &Path, output: impl AsRef<Path>) -> Output {
    let mut command = Command::new(crate::full_toolchain::binary());
    crate::native_tools::bind_project_tools(&mut command);
    command
        .current_dir(root)
        .args([
            "build",
            "--manifest-path",
            "semaprax.toml",
            "--target",
            "rust",
            "-o",
        ])
        .arg(output.as_ref())
        .output()
        .expect("run native Rust package build")
}
