//! Independent length-framed SHA-256 reference for report tests.
#[path = "sha256.rs"]
pub(crate) mod sha256;
pub(crate) use sha256::sha256_text;

pub(crate) fn domain_digest(domain: &[u8], bytes: &[u8]) -> String {
    let length = (bytes.len() as u64).to_le_bytes();
    sha256_text(sha256::hash_parts(&[domain, &length, bytes]))
}
