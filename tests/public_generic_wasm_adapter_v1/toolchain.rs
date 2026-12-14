//! Local tool discovery and package I/O shared by the adapter probes.
pub(super) use crate::public_generic_package::write_generated_package;
use crate::public_generic_package::{checked_tsc, search_tsc};
use sha2::{Digest, Sha256};
use std::env;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

pub(super) fn node_available() -> bool {
    Command::new("node")
        .arg("--version")
        .output()
        .is_ok_and(|output| output.status.success())
}

/// Optional probes may fall back to another pinned installation.
pub(super) fn locate_tsc() -> Option<PathBuf> {
    env::var_os("SPX_PG_TSC")
        .and_then(|path| checked_tsc(Path::new(&path)).ok())
        .or_else(search_tsc)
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
