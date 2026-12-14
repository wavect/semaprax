//! Canonical JSON rendering and domain-separated SHA-256 digests. These bytes
//! are bound into cache keys, evidence keys, frozen plans and the v2 rendered
//! digest, so every consumer must compute them from this one implementation.

use serde_json::Value;
use sha2::{Digest, Sha256};

/// Canonical rendering: sorted keys, no whitespace.
pub fn canonical(value: &Value) -> String {
    String::from_utf8(canonical_bytes(value)).expect("serialized JSON is UTF-8")
}

/// Also used by authenticated owned-frame checkpoints and journal rows.
/// This writer only renders values. Each reader owns its wire validation.
pub(crate) fn canonical_bytes(value: &Value) -> Vec<u8> {
    let mut out = Vec::new();
    render(value, &mut out);
    out
}

fn render(value: &Value, out: &mut Vec<u8>) {
    match value {
        Value::Array(values) => {
            out.push(b'[');
            for (index, item) in values.iter().enumerate() {
                if index > 0 {
                    out.push(b',');
                }
                render(item, out);
            }
            out.push(b']');
        }
        Value::Object(object) => {
            out.push(b'{');
            // Downstream users can enable serde_json's insertion-ordered maps.
            if object.keys().is_sorted() {
                render_members(object.iter(), out);
            } else {
                let mut entries: Vec<_> = object.iter().collect();
                entries.sort_unstable_by_key(|(key, _)| *key);
                render_members(entries.into_iter(), out);
            }
            out.push(b'}');
        }
        scalar => serde_json::to_writer(out, scalar).expect("a JSON value serializes into a Vec"),
    }
}

fn render_members<'a>(entries: impl Iterator<Item = (&'a String, &'a Value)>, out: &mut Vec<u8>) {
    for (index, (key, value)) in entries.enumerate() {
        if index > 0 {
            out.push(b',');
        }
        serde_json::to_writer(&mut *out, key).expect("a JSON key serializes into a Vec");
        out.push(b':');
        render(value, out);
    }
}

/// `sha256:<64 hex>` over `domain` + NUL + canonical JSON.
pub fn digest(domain: &str, value: &Value) -> String {
    sha256_labeled(domain, &canonical_bytes(value))
}

/// Same domain separation over raw bytes.
pub fn sha256_labeled(domain: &str, bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(domain.as_bytes());
    h.update([0u8]);
    h.update(bytes);
    hex_digest(&h.finalize())
}

/// Plain `sha256:<hex>` of bytes.
pub fn sha256_plain(bytes: &[u8]) -> String {
    hex_digest(&Sha256::digest(bytes))
}

fn hex_digest(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut text = String::with_capacity("sha256:".len() + bytes.len() * 2);
    text.push_str("sha256:");
    for &byte in bytes {
        text.push(char::from(HEX[usize::from(byte >> 4)]));
        text.push(char::from(HEX[usize::from(byte & 0x0f)]));
    }
    text
}
