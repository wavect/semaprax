use std::ffi::OsStr;
use std::path::Path;
use std::process::Command;

/// Check a separate consumer against the same dependency versions as the compiler.
/// Cargo can adapt the copied lockfile to the fixture's own root package offline.
#[allow(
    dead_code,
    reason = "the generated workflow fixtures select Cargo explicitly"
)]
pub(super) fn check(directory: &Path) -> Command {
    check_with_cargo(
        directory,
        std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()),
    )
}

pub(super) fn check_with_cargo(directory: &Path, cargo: impl AsRef<OsStr>) -> Command {
    let compiler_lock = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.lock");
    std::fs::copy(compiler_lock, directory.join("Cargo.lock")).expect("seed consumer lockfile");
    let mut command = Command::new(cargo);
    command
        .args(["check", "--offline", "--manifest-path"])
        .arg(directory.join("Cargo.toml"));
    command
}
