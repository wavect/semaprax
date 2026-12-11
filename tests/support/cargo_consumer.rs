use std::ffi::OsStr;
use std::path::Path;
use std::process::Command;

/// Version of the first matching package in the lockfile compiled into a client fixture.
#[allow(
    dead_code,
    reason = "only exact-version consumer fixtures inspect the lockfile"
)]
pub(super) fn locked_version(name: &str) -> &'static str {
    let selected = format!("name = \"{name}\"");
    include_str!("../../Cargo.lock")
        .split("[[package]]")
        .find(|package| package.lines().any(|line| line == selected))
        .unwrap_or_else(|| panic!("{name} is absent from Cargo.lock"))
        .lines()
        .find_map(|line| {
            line.strip_prefix("version = \"")
                .and_then(|value| value.strip_suffix('"'))
        })
        .unwrap_or_else(|| panic!("{name} has no version in Cargo.lock"))
}

/// Preserve versions already selected by the compiler's lockfile, including yanked releases.
pub(super) fn seed_lockfile(directory: &Path) {
    let compiler_lock = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.lock");
    std::fs::copy(compiler_lock, directory.join("Cargo.lock")).expect("seed consumer lockfile");
}

/// Adapt the compiler lockfile to a generated consumer without rebuilding
/// or discarding versions that Cargo can only reuse from the lockfile.
#[allow(
    dead_code,
    reason = "only some generated client fixtures adapt the lock with Cargo metadata"
)]
pub(super) fn adapt_lockfile_with_cargo(directory: &Path, cargo: impl AsRef<OsStr>) -> Command {
    seed_lockfile(directory);
    let mut command = Command::new(cargo);
    command
        .args([
            "metadata",
            "--format-version",
            "1",
            "--offline",
            "--manifest-path",
        ])
        .arg(directory.join("Cargo.toml"));
    command
}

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
    seed_lockfile(directory);
    let mut command = Command::new(cargo);
    command
        .args(["check", "--offline", "--manifest-path"])
        .arg(directory.join("Cargo.toml"));
    command
}
