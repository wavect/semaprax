//! Local tool discovery and package I/O shared by the adapter probes.
use sha2::{Digest, Sha256};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

pub(super) fn node_available() -> bool {
    Command::new("node")
        .arg("--version")
        .output()
        .is_ok_and(|output| output.status.success())
}

fn exact_tsc_version(stdout: &[u8]) -> bool {
    std::str::from_utf8(stdout).is_ok_and(|text| text.trim() == "Version 5.8.3")
}

fn checked_tsc(candidate: &Path) -> Result<PathBuf, String> {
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

pub(super) fn required_tsc() -> PathBuf {
    if let Some(explicit) = env::var_os("SPX_PG_TSC").or_else(|| env::var_os("TSC")) {
        return checked_tsc(Path::new(&explicit))
            .expect("explicit TypeScript compiler must be the pinned 5.8.3 image");
    }
    search_tsc().expect("generated compiled-provider consumer requires pinned TypeScript 5.8.3")
}

/// Optional probes may fall back to another pinned installation.
pub(super) fn locate_tsc() -> Option<PathBuf> {
    env::var_os("SPX_PG_TSC")
        .and_then(|path| checked_tsc(Path::new(&path)).ok())
        .or_else(search_tsc)
}

fn search_tsc() -> Option<PathBuf> {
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

pub(super) fn write_generated_package(root: &Path, files: &[(String, String)]) {
    for (relative, contents) in files {
        let path = root.join(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(&path, contents).unwrap();
    }
}

pub(super) fn run(command: &mut Command, label: &str) -> Output {
    command
        .output()
        .unwrap_or_else(|error| panic!("run {label}: {error}"))
}

/// This generator's own module-artifact-identity convention, restated in
/// Rust exactly as `descriptor.ts`'s generated `computeModuleArtifactDigest`
/// restates it in TypeScript: domain-separated SHA-256 over `len(bytes) as
/// u64 little-endian || bytes`, rendered as `sha256:<hex>`. Deliberately
/// independent of `public_generic_abi::digest` (`pub(crate)`, unreachable
/// from this integration-test crate, and not the convention this generator
/// uses -- see `typescript_calling.rs`'s own module documentation).
pub(super) fn module_artifact_digest(wasm_bytes: &[u8]) -> String {
    const DOMAIN: &[u8] = b"semaprax.public-generic-typescript-wasm-consumer.v1.module-artifact\0";
    let mut hasher = Sha256::new();
    hasher.update(DOMAIN);
    hasher.update((wasm_bytes.len() as u64).to_le_bytes());
    hasher.update(wasm_bytes);
    format!(
        "sha256:{:x}",
        semaprax::digest_hex::LowerHex(hasher.finalize())
    )
}
