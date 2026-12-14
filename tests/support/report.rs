//! Independent test-side checks for report bytes and edited envelopes.
//! Each suite supplies its own protocol domain and golden values.
#[path = "report_digest.rs"]
mod report_digest;
pub(crate) use report_digest::domain_digest;

use sha2::{Digest as _, Sha256};
use std::process::Command;

pub(crate) fn cli(args: &[&str]) -> (i32, String, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .args(args)
        .output()
        .expect("semaprax binary");
    (
        output.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    format!(
        "sha256:{:x}",
        semaprax::digest_hex::LowerHex(hasher.finalize())
    )
}

/// Preserve the payload verbatim, including hostile JSON such as duplicate
/// keys. Recompute the outer fields so verification reaches the inner checks.
pub(crate) fn remint_digest(domain: &[u8], tampered_envelope: &str) -> String {
    let payload = payload(tampered_envelope);
    let (prefix, _) = tampered_envelope
        .split_once("\"digest\":")
        .expect("digest member");
    remint_after_prefix(prefix, domain, payload)
}

pub(crate) fn payload(envelope: &str) -> &str {
    envelope
        .split_once(r#""payload":"#)
        .expect("payload member")
        .1
        .strip_suffix('}')
        .expect("envelope closing brace")
}

pub(crate) fn remint_after_prefix(
    prefix: impl std::fmt::Display,
    domain: &[u8],
    payload: &str,
) -> String {
    format!(
        "{prefix}\"digest\":{},\"bytes\":{},\"payload\":{}}}",
        semaprax::diagnostic::quote_json(&domain_digest(domain, payload.as_bytes())),
        payload.len(),
        payload
    )
}
