use std::path::Path;
use std::process::Command;

/// Check a separate consumer against the same dependency versions as the compiler.
/// Cargo can adapt the copied lockfile to the fixture's own root package offline.
pub(super) fn check(directory: &Path) -> Command {
    let compiler_lock = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.lock");
    std::fs::copy(compiler_lock, directory.join("Cargo.lock")).expect("seed consumer lockfile");
    let mut command = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
    command
        .args(["check", "--offline", "--manifest-path"])
        .arg(directory.join("Cargo.toml"));
    command
}
