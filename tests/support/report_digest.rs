//! Independent length-framed SHA-256 reference for report tests.
use sha2::{Digest as _, Sha256};

pub(crate) fn domain_digest(domain: &[u8], bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(domain);
    hasher.update((bytes.len() as u64).to_le_bytes());
    hasher.update(bytes);
    sha256_text(hasher.finalize().into())
}

/// Keep the oracle independent of the compiler's digest formatting.
pub(crate) fn sha256_text(bytes: [u8; 32]) -> String {
    use std::fmt::Write as _;
    let mut text = String::with_capacity(71);
    text.push_str("sha256:");
    for byte in bytes {
        write!(text, "{byte:02x}").unwrap();
    }
    text
}
