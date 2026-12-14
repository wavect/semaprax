//! Hash the exact sequence of bytes chosen by the test protocol.
use sha2::{Digest as _, Sha256};

pub(crate) fn hash_parts(parts: &[&[u8]]) -> [u8; 32] {
    let mut hasher = Sha256::new();
    for part in parts {
        hasher.update(part);
    }
    hasher.finalize().into()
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
