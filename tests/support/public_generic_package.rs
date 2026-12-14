//! Generated consumer files, host field names, and pinned TypeScript tooling.
use semaprax::{
    public_generic_abi::compiler_endpoint::AdmittedPublicGenericEndpointV1,
    public_generic_consumer::{
        rust_calling::{OwnedByteField, RecordShape},
        typescript_calling::generate_typescript_calling_consumer,
    },
    wasm::PublicGenericWasmProviderArtifactV1,
};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

pub(crate) fn exact_tsc_version(stdout: &[u8]) -> bool {
    std::str::from_utf8(stdout).is_ok_and(|text| text.trim() == "Version 5.8.3")
}

pub(crate) fn checked_tsc(candidate: &Path) -> Result<PathBuf, String> {
    // Resolve before the generated package changes the compiler's cwd.
    let resolved = candidate
        .canonicalize()
        .map_err(|error| format!("{}: {error}", candidate.display()))?;
    let version = Command::new(&resolved)
        .arg("--version")
        .output()
        .map_err(|error| format!("{}: {error}", resolved.display()))?;
    if !version.status.success() || !exact_tsc_version(&version.stdout) {
        return Err(format!(
            "{} requires exactly TypeScript 5.8.3, got {:?}",
            resolved.display(),
            String::from_utf8_lossy(&version.stdout)
        ));
    }
    Ok(resolved)
}

#[test]
fn typescript_pin_matches_the_complete_version() {
    assert!(exact_tsc_version(b"Version 5.8.3\r\n"));
    assert!(checked_tsc(Path::new("missing-pinned-tsc")).is_err());
    assert!(!exact_tsc_version(b"Version 5.8.30\n"));
    assert!(!exact_tsc_version(b"Version 5.9.0\n"));
}

/// A configured compiler must pass the exact pin. Only search when neither
/// environment variable selected a compiler.
pub(crate) fn required_tsc() -> Result<PathBuf, String> {
    if let Some(explicit) = env::var_os("SPX_PG_TSC").or_else(|| env::var_os("TSC")) {
        return checked_tsc(Path::new(&explicit));
    }
    search_tsc().ok_or_else(|| "generated consumer requires tsc 5.8.3 (SPX_PG_TSC or TSC)".into())
}

pub(crate) fn search_tsc() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(path) = env::var_os("PATH") {
        for directory in env::split_paths(&path) {
            if cfg!(windows) {
                candidates.push(directory.join("tsc.cmd"));
                candidates.push(directory.join("tsc.exe"));
            }
            candidates.push(directory.join("tsc"));
        }
    }
    if let Some(home) = env::var_os("HOME") {
        let home = PathBuf::from(home);
        candidates.push(home.join("Library/pnpm/tsc"));
        candidates.push(home.join(".local/share/pnpm/tsc"));
    }
    candidates
        .iter()
        .find_map(|candidate| checked_tsc(candidate).ok())
}

pub(crate) fn write_generated_package(root: &Path, files: &[(String, String)]) {
    for (relative, contents) in files {
        let path = root.join(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(&path, contents).unwrap();
    }
}

pub(crate) fn write_provider_package(
    package: &Path,
    endpoint: &AdmittedPublicGenericEndpointV1,
    artifact: &PublicGenericWasmProviderArtifactV1,
) -> RecordShape {
    assert_eq!(artifact.descriptor_bytes(), endpoint.descriptor_bytes());
    let shape = |paths: &[String]| {
        RecordShape::new(paths.iter().cloned().map(OwnedByteField::new).collect())
    };
    let input = shape(&endpoint.descriptor().input_facts().owned_leaves);
    let output = shape(&endpoint.descriptor().result_facts().owned_leaves);
    let consumer = generate_typescript_calling_consumer(
        artifact.descriptor_bytes(),
        artifact.binding(),
        &input,
        &output,
    )
    .unwrap();
    write_generated_package(package, consumer.files());
    input
}

pub(crate) fn field_name(path: &str) -> String {
    use std::fmt::Write;
    let mut name = String::with_capacity("field_".len() + 2 * path.len());
    name.push_str("field_");
    for byte in path.bytes() {
        write!(name, "{byte:02x}").unwrap();
    }
    name
}

pub(crate) fn input_names(input: &RecordShape) -> Vec<String> {
    input
        .fields
        .iter()
        .map(|leaf| field_name(&leaf.identity))
        .collect()
}
