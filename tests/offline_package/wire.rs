//! Independent wire mutations for the offline package protocols.
use crate::report_support;

pub(super) fn remint(schema: &str, domain: &[u8], payload: &str) -> String {
    report_support::remint_after_prefix(format_args!(r#"{{"schema":"{schema}","#), domain, payload)
}

pub(super) fn assert_ordered(haystack: &str, needles: &[&str]) {
    let mut offset = 0;
    for needle in needles {
        let found = haystack[offset..]
            .find(needle)
            .unwrap_or_else(|| panic!("missing ordered fragment {needle}"));
        offset += found + needle.len();
    }
}

#[test]
fn remint_keeps_duplicate_keys_whitespace_and_utf8_byte_lengths() {
    let raw = r#"{"é":1, "é":2,"payload":[0,1]}"#;
    let envelope = remint("wire-test", b"wire-test\0", raw);
    assert_eq!(
        envelope,
        r#"{"schema":"wire-test","digest":"sha256:4f49c0d47c01ec6e34e5d6b005a925b0e9f7e73ab8fa488c66da2e0a8e8c676b","bytes":32,"payload":{"é":1, "é":2,"payload":[0,1]}}"#
    );
    assert_eq!(report_support::payload(&envelope), raw);
    assert_eq!(
        report_support::remint_digest(b"wire-test\0", &envelope),
        envelope
    );
}
