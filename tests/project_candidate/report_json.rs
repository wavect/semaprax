//! Independent candidate report encoding for replay and tampering tests.
use crate::report_digest::domain_digest;
use serde_json::Value;

pub(super) fn canonical(mut value: Value) -> String {
    value.sort_all_objects();
    let mut text = serde_json::to_string(&value).unwrap();
    text.push('\n');
    text
}

pub(super) fn canonical_bytes(value: Value) -> Vec<u8> {
    canonical(value).into_bytes()
}

/// Recompute the outer digest so verification must inspect the changed payload.
pub(super) fn remint(mut value: Value, field: &str, domain: &[u8]) -> (String, String) {
    value.as_object_mut().unwrap().remove(field);
    let digest = domain_digest(domain, &canonical_bytes(value.clone()));
    value[field] = Value::String(digest.clone());
    (canonical(value), digest)
}

#[test]
fn remint_hashes_the_sorted_utf8_payload_without_the_old_digest() {
    // Independent SHA-256 vector over the domain, LE u64 byte length and 33 payload bytes.
    let payload = serde_json::json!({"z":"λ", "archive_digest":"stale", "a":[{"z":2,"b":1},0]});
    let (text, digest) = remint(
        payload,
        "archive_digest",
        b"semaprax.project-candidate-archive.payload.v1\0",
    );
    assert_eq!(
        digest,
        "sha256:a49c69ca5cfe98ebf6fd1bd51eebb8d359c56ac362c3229b2f957e2a90956555"
    );
    assert_eq!(
        text,
        format!("{{\"a\":[{{\"b\":1,\"z\":2}},0],\"archive_digest\":\"{digest}\",\"z\":\"λ\"}}\n")
    );
}
