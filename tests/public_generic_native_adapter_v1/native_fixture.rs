//! Shared host tools for the native adapter's external consumer tests.
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use semaprax::public_generic_abi::native::binding::NativeProviderBindingV1;
use semaprax::public_generic_abi::native::template::render_reference_provider;

pub(crate) fn tool(variable: &str, fallback: &str) -> PathBuf {
    env::var_os(variable).map_or_else(|| PathBuf::from(fallback), PathBuf::from)
}

pub(crate) fn run(command: &mut Command, label: &str) -> Output {
    command
        .output()
        .unwrap_or_else(|error| panic!("run {label}: {error}"))
}

/// Compile the reference provider once for consumers sharing this workspace.
pub(crate) fn compile_provider_object(
    root: &Path,
    descriptor_bytes: &[u8],
    binding: &NativeProviderBindingV1,
    clang: &Path,
) -> PathBuf {
    let provider_source = render_reference_provider(descriptor_bytes, binding);
    let source_path = root.join("provider.c");
    fs::write(&source_path, &provider_source).unwrap();
    let object_path = root.join("provider.o");
    let compiled = run(
        Command::new(clang)
            .current_dir(root)
            .args(["-std=c11", "-O1", "-Wall", "-Wextra", "-Werror", "-c"])
            .arg(&source_path)
            .arg("-o")
            .arg(&object_path),
        "compile provider.c",
    );
    assert!(
        compiled.status.success(),
        "compiling the native provider failed: {}",
        String::from_utf8_lossy(&compiled.stderr)
    );
    assert!(object_path.is_file());
    object_path
}

/// Reserve a run directory for tests that retain evidence or explicitly
/// check its removal. Some also use its basename for external build outputs.
pub(crate) fn evidence_dir(label: &str) -> PathBuf {
    crate::temp_dir::reserve_in(&env::temp_dir(), &run_label(label))
}

pub(crate) fn run_label(label: &str) -> String {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    format!("{label}-{stamp}")
}

pub(crate) fn generated_cargo(root: &Path, target: &Path) -> Command {
    let mut command = Command::new(env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
    command
        .current_dir(root)
        .env("CARGO_TARGET_DIR", target)
        .env("CARGO_BUILD_JOBS", "1")
        .env("CARGO_INCREMENTAL", "0")
        .env("RUSTFLAGS", "-C debuginfo=0 -D warnings")
        .env_remove("RUSTC_WRAPPER")
        .env_remove("RUSTC_WORKSPACE_WRAPPER");
    command
}

pub(crate) const LOCK_ARGS: [&str; 2] = ["generate-lockfile", "--offline"];

pub(crate) fn lock_generated(root: &Path, target: &Path) {
    let output = run(
        generated_cargo(root, target).args(LOCK_ARGS),
        "offline consumer lock",
    );
    assert!(
        output.status.success(),
        "offline consumer lock in {}: stdout={} stderr={}{}",
        root.display(),
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
        LOCK_HINT
    );
    assert!(
        root.join("Cargo.lock").is_file(),
        "cargo generate-lockfile must produce Cargo.lock"
    );
}

pub(crate) const LOCK_HINT: &str = "\nCheck the generated consumer cache with `cargo fetch --offline --locked --manifest-path scripts/fixtures/generated-rust-consumer/Cargo.toml` from the repository root.";

/// Keep the generated test intact and attach the corpus-specific cases to it.
pub(crate) fn write_rust_round_trip(root: &Path, files: &[(String, String)], appendix: &str) {
    use std::io::Write;
    const TEST: &str = "tests/round_trip.rs";
    assert_eq!(
        files.iter().filter(|(name, _)| name == TEST).count(),
        1,
        "generated package must contain exactly one round-trip test"
    );
    crate::public_generic_package::write_generated_package(root, files);
    std::fs::OpenOptions::new()
        .append(true)
        .open(root.join(TEST))
        .unwrap()
        .write_all(appendix.as_bytes())
        .unwrap();
}

#[test]
fn round_trip_appendix_preserves_the_generated_source_and_other_files() {
    let root = crate::temp_dir::TempDir::new("round-trip-appendix");
    let files = [
        ("tests/round_trip.rs".into(), "original\n".into()),
        ("src/lib.rs".into(), "library".into()),
    ];
    write_rust_round_trip(&root, &files, "additional\n");
    assert_eq!(
        fs::read(root.join("tests/round_trip.rs")).unwrap(),
        b"original\nadditional\n"
    );
    assert_eq!(fs::read(root.join("src/lib.rs")).unwrap(), b"library");
}

#[test]
#[should_panic(expected = "generated package must contain exactly one round-trip test")]
fn missing_round_trip_file_cannot_silently_omit_the_appendix() {
    let root = crate::temp_dir::TempDir::new("missing-round-trip");
    write_rust_round_trip(&root, &[], "additional\n");
}
