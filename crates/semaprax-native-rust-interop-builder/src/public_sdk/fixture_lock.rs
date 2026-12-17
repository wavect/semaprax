//! Offline dependency resolution for generated fixture crates.

use std::ffi::OsStr;
use std::path::Path;
use std::process::{Command, Output};

/// Write `root/Cargo.lock` for a generated fixture without network access.
///
/// The fixture starts from the workspace lock, and Cargo adapts that copy to
/// the fixture's own package. Versions the workspace already selected are
/// kept, so the fixture resolves the same way after one of them is yanked. A
/// fresh `cargo generate-lockfile --offline` refuses a yanked version even
/// when the offline cache holds it.
pub(crate) fn resolve_offline(cargo: impl AsRef<OsStr>, root: &Path) -> Output {
    let workspace_lock = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Cargo.lock");
    std::fs::copy(workspace_lock, root.join("Cargo.lock"))
        .expect("seed the fixture from the workspace lock");
    Command::new(cargo)
        .args([
            "metadata",
            "--format-version",
            "1",
            "--offline",
            "--manifest-path",
        ])
        .arg(root.join("Cargo.toml"))
        .output()
        .expect("run cargo metadata")
}
