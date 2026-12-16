//! Hash the exact sequence of bytes chosen by the test protocol.
use sha2::{Digest as _, Sha256};

pub(crate) fn hash_parts(parts: &[&[u8]]) -> [u8; 32] {
    let mut hasher = Sha256::new();
    for part in parts {
        hasher.update(part);
    }
    hasher.finalize().into()
}

/// Lower-case hex SHA-256 of `bytes`, without a prefix.
#[allow(
    dead_code,
    reason = "harnesses that load this file through report_digest never hash raw bytes"
)]
pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    hex_text("", Sha256::digest(bytes).into())
}

/// Keep the oracle independent of the compiler's digest formatting.
pub(crate) fn sha256_text(bytes: [u8; 32]) -> String {
    hex_text("sha256:", bytes)
}

pub(crate) fn hex_text(prefix: &str, bytes: [u8; 32]) -> String {
    use std::fmt::Write as _;
    let mut text = String::with_capacity(prefix.len() + 64);
    text.push_str(prefix);
    for byte in bytes {
        write!(text, "{byte:02x}").unwrap();
    }
    text
}
