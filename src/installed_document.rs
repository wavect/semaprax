//! Shared wire format for installed guidance, diagnostic and fix-plan documents.
//! Callers own the schema, domain, byte limit and diagnostic vocabulary.

use crate::digest_hex::payload_digest;
use crate::model_routing::engine::json;
use serde_json::{json, Value};

pub(crate) fn compiler(commit: Option<&str>) -> Result<Value, ()> {
    let commit = validated_commit(commit)?;
    Ok(json!({
        "binary_identity_claimed": false,
        "build_commit": commit,
        "package": env!("CARGO_PKG_NAME"),
        "version": env!("CARGO_PKG_VERSION"),
    }))
}

fn validated_commit(commit: Option<&str>) -> Result<Option<&str>, ()> {
    match commit {
        None => Ok(None),
        Some(value)
            if value.len() == 40
                && value
                    .bytes()
                    .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) =>
        {
            Ok(Some(value))
        }
        Some(_) => Err(()),
    }
}

pub(crate) fn canonical(value: &Value) -> String {
    let mut line = json::canonical(value);
    line.push('\n');
    line
}

/// Diagnostics and fix plans previously reparsed their generated payloads.
/// Retain the decoder's container bound without building a second value tree.
pub(crate) fn replayable_payload(value: &Value) -> Result<String, ()> {
    let line = canonical(value);
    crate::json_depth::check_wire_nesting(&line, 127).map_err(|_| ())?;
    Ok(line)
}

/// Hash the complete canonical payload line. Only the envelope has a newline
/// on the wire, so embed the payload without its final LF.
pub(crate) fn envelope(
    schema: &str,
    domain: &[u8],
    payload: String,
    limit: usize,
) -> Option<(String, String)> {
    let digest = payload_digest(domain, payload.as_bytes());
    let payload = payload.strip_suffix('\n').expect("canonical payload line");
    let schema = serde_json::to_string(schema).expect("a schema string serializes as JSON");
    let parts = [
        r#"{"digest":""#,
        &digest,
        r#"","payload":"#,
        payload,
        r#","schema":"#,
        &schema,
        "}\n",
    ];
    if parts.iter().map(|part| part.len()).sum::<usize>() > limit {
        return None;
    }
    Some((parts.concat(), digest))
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    #[test]
    fn exact_limit_includes_the_envelope_lf_and_digest_includes_the_payload_lf() {
        let domain = b"installed-test\0";
        let schema = "a\"雪";
        let value = json!({"z":[{},false],"a":"\n\u{0}💡"});
        let line = canonical(&value);
        assert_eq!(line, "{\"a\":\"\\n\\u0000💡\",\"z\":[{},false]}\n");
        let mut h = Sha256::new();
        h.update(domain);
        h.update((line.len() as u64).to_le_bytes());
        h.update(line.as_bytes());
        let expected = format!("sha256:{:x}", crate::digest_hex::LowerHex(h.finalize()));
        let wire = format!(
            "{}\n",
            json!({"digest":expected,"payload":{"a":"\n\u{0}💡","z":[{},false]},"schema":schema})
        );
        assert_eq!(envelope(schema, domain, line.clone(), wire.len() - 1), None);
        assert_eq!(
            envelope(schema, domain, line, wire.len()),
            Some((wire, expected))
        );
    }

    #[test]
    fn generated_payloads_keep_the_previous_parser_depth_boundary() {
        let mut value = json!("}\\\"[");
        for _ in 0..130 {
            let previous = serde_json::from_str::<Value>(&canonical(&value));
            assert_eq!(replayable_payload(&value).is_ok(), previous.is_ok());
            value = Value::Array(vec![value]);
        }
    }
}
