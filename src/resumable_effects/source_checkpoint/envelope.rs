//! Common wire framing. The caller selects the version independently of the
//! untrusted bytes. Each lane still validates its own program and continuation.
use super::{
    keys, required_str, scope_json, validate_scope_field, SourceCheckpointError as Error,
    SourceCheckpointKey, SourceCheckpointScope, MAX_CHECKPOINT_BYTES,
    SOURCE_RESUMABLE_CHECKPOINT_SCHEMA, SOURCE_RESUMABLE_CHECKPOINT_SCHEMA_V2,
    SOURCE_RESUMABLE_CHECKPOINT_SCHEMA_V3, SOURCE_RESUMABLE_CHECKPOINT_SCHEMA_V4,
    SOURCE_RESUMABLE_CHECKPOINT_SCHEMA_V5, SOURCE_RESUMABLE_CHECKPOINT_SCHEMA_V6,
    SOURCE_RESUMABLE_CHECKPOINT_SCHEMA_V7,
};
use serde_json::{json, Value};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Envelope {
    V1,
    V2,
    V3,
    V4,
    V5,
    V6,
    V7,
}

impl Envelope {
    fn schema(self) -> &'static str {
        match self {
            Self::V1 => SOURCE_RESUMABLE_CHECKPOINT_SCHEMA,
            Self::V2 => SOURCE_RESUMABLE_CHECKPOINT_SCHEMA_V2,
            Self::V3 => SOURCE_RESUMABLE_CHECKPOINT_SCHEMA_V3,
            Self::V4 => SOURCE_RESUMABLE_CHECKPOINT_SCHEMA_V4,
            Self::V5 => SOURCE_RESUMABLE_CHECKPOINT_SCHEMA_V5,
            Self::V6 => SOURCE_RESUMABLE_CHECKPOINT_SCHEMA_V6,
            Self::V7 => SOURCE_RESUMABLE_CHECKPOINT_SCHEMA_V7,
        }
    }

    fn domain(self) -> &'static [u8] {
        match self {
            Self::V1 => b"semaprax.source-resumable-checkpoint-authentication.v1\0",
            Self::V2 => b"semaprax.source-resumable-checkpoint-authentication.v2\0",
            Self::V3 => b"semaprax.source-resumable-checkpoint-authentication.v3\0",
            Self::V4 => b"semaprax.source-resumable-checkpoint-authentication.v4\0",
            Self::V5 => b"semaprax.source-resumable-checkpoint-authentication.v5\0",
            Self::V6 => b"semaprax.source-resumable-checkpoint-authentication.v6\0",
            Self::V7 => b"semaprax.source-resumable-checkpoint-authentication.v7\0",
        }
    }

    fn limit(self) -> usize {
        // Only v6 can carry eight 1 KiB Bytes leaves as decimal arrays.
        if self == Self::V6 {
            64 * 1024
        } else {
            MAX_CHECKPOINT_BYTES
        }
    }

    pub(super) fn payload(
        self,
        scope: &SourceCheckpointScope,
        function: &str,
        signature: Option<Value>,
        continuation: Value,
    ) -> Value {
        let mut payload =
            json!({"schema": self.schema(), "scope": scope_json(scope), "function": function});
        if let Some(signature) = signature {
            payload["signature"] = signature;
        }
        payload["continuation"] = continuation;
        payload
    }

    pub(super) fn render(
        self,
        key: &SourceCheckpointKey,
        mut payload: Value,
    ) -> Result<Vec<u8>, Error> {
        let tag = key.authenticate(self.domain(), payload.to_string().as_bytes());
        self.frame(&mut payload, tag)
    }

    fn frame(self, payload: &mut Value, tag: [u8; 32]) -> Result<Vec<u8>, Error> {
        payload["authentication"] = Value::String(format!(
            "hmac-sha256:{:x}",
            crate::digest_hex::LowerHex(tag)
        ));
        let bytes = format!("{payload}\n").into_bytes();
        if bytes.len() > self.limit() {
            return Err(Error::TooLarge);
        }
        Ok(bytes)
    }

    fn parse_tag(self, claimed: &str) -> Result<[u8; 32], Error> {
        let hex = claimed
            .strip_prefix("hmac-sha256:")
            .ok_or(Error::AuthenticationMismatch)?;
        // V1, V3 and V4 accept uppercase hex for verification, then reject
        // a valid uppercase tag during the canonical byte comparison.
        let lower_only = matches!(self, Self::V2 | Self::V5 | Self::V6 | Self::V7);
        if hex.len() != 64
            || !hex
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !(lower_only && b.is_ascii_uppercase()))
        {
            return Err(Error::AuthenticationMismatch);
        }
        let mut tag = [0; 32];
        for (index, byte) in tag.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&hex[index * 2..index * 2 + 2], 16)
                .map_err(|_| Error::AuthenticationMismatch)?;
        }
        Ok(tag)
    }

    fn check_header(self, document: &Value) -> Result<(), Error> {
        // V1 predates signature binding and checks the key set first.
        if self == Self::V1 {
            keys(
                document,
                &[
                    "schema",
                    "scope",
                    "function",
                    "continuation",
                    "authentication",
                ],
            )?;
        }
        if required_str(document, "schema")? != self.schema() {
            return Err(Error::SchemaMismatch);
        }
        match self {
            Self::V1 => Ok(()),
            Self::V7 => keys(
                document,
                &[
                    "schema",
                    "scope",
                    "function",
                    "signature",
                    "arguments",
                    "arguments_digest",
                    "continuation",
                    "authentication",
                ],
            ),
            _ => keys(
                document,
                &[
                    "schema",
                    "scope",
                    "function",
                    "signature",
                    "continuation",
                    "authentication",
                ],
            ),
        }
    }

    pub(super) fn open(
        self,
        key: &SourceCheckpointKey,
        expected_scope: &SourceCheckpointScope,
        function_id: &str,
        bytes: &[u8],
    ) -> Result<Value, Error> {
        if bytes.len() > self.limit() {
            return Err(Error::TooLarge);
        }
        let mut document: Value = serde_json::from_slice(bytes).map_err(|_| Error::Malformed)?;
        self.check_header(&document)?;
        let scope = &document["scope"];
        keys(scope, &["program_root", "invocation_id", "policy_epoch"])?;
        let observed_scope = SourceCheckpointScope::new(
            required_str(scope, "program_root")?,
            required_str(scope, "invocation_id")?,
            scope["policy_epoch"].as_u64().ok_or(Error::Malformed)?,
        )?;
        let Value::String(encoded_function) = document["function"].take() else {
            return Err(Error::Malformed);
        };
        if self != Self::V1 {
            validate_scope_field(&encoded_function)?;
        }
        if matches!(self, Self::V2 | Self::V5 | Self::V6) {
            keys(
                &document["signature"],
                &[
                    "request_shape",
                    "answer_shape",
                    "plan_identity",
                    "yield_count",
                ],
            )?;
        }
        let tag = self.parse_tag(required_str(&document, "authentication")?)?;
        // Move large nested values into canonical field order. The original
        // bytes remain available to detect aliases and duplicate keys.
        let signature = (self != Self::V1).then(|| document["signature"].take());
        let continuation = document["continuation"].take();
        let mut payload = self.payload(&observed_scope, &encoded_function, signature, continuation);
        if self == Self::V7 {
            payload["arguments"] = document["arguments"].take();
            payload["arguments_digest"] = document["arguments_digest"].take();
        }
        if !key.verify(self.domain(), payload.to_string().as_bytes(), &tag) {
            return Err(Error::AuthenticationMismatch);
        }
        if self.frame(&mut payload, tag)?.as_slice() != bytes {
            return Err(Error::NonCanonical);
        }
        if observed_scope != *expected_scope {
            return Err(Error::ScopeMismatch);
        }
        if encoded_function != function_id {
            return Err(Error::FunctionMismatch);
        }
        Ok(payload)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const VERSIONS: [Envelope; 7] = [
        Envelope::V1,
        Envelope::V2,
        Envelope::V3,
        Envelope::V4,
        Envelope::V5,
        Envelope::V6,
        Envelope::V7,
    ];

    #[test]
    fn framing_preserves_schema_precedence_and_exact_byte_limits() {
        let key = SourceCheckpointKey::new([7; 32]);
        let scope = SourceCheckpointScope::new("program", "invocation", 1).unwrap();
        for (index, version) in VERSIONS.into_iter().enumerate() {
            let open = |bytes: &[u8]| version.open(&key, &scope, "app.ask", bytes);
            let limit = if index == 5 { 65536 } else { 32768 };
            assert_eq!(open(&vec![b' '; limit]), Err(Error::Malformed));
            assert_eq!(open(&vec![b' '; limit + 1]), Err(Error::TooLarge));
            let expected = if index == 0 {
                Error::Malformed
            } else {
                Error::SchemaMismatch
            };
            assert_eq!(open(br#"{"schema":"foreign"}"#), Err(expected));
        }
    }

    #[test]
    fn independently_signed_frames_keep_version_specific_tag_and_shape_checks() {
        let key = SourceCheckpointKey::new([9; 32]);
        let scope = SourceCheckpointScope::new("program", "invocation", 1).unwrap();
        for (index, version) in VERSIONS.into_iter().enumerate() {
            let n = index + 1;
            let mut document = json!({
                "schema": format!("semaprax.source-resumable-checkpoint.v{n}"),
                "scope": {"program_root":"program", "invocation_id":"invocation", "policy_epoch":1},
                "function":"app.ask",
            });
            if n != 1 {
                document["signature"] = json!({
                    "request_shape":"q", "answer_shape":"a", "plan_identity":"p", "yield_count":1,
                });
            }
            document["continuation"] = json!({"request":"é"});
            if n == 7 {
                document["arguments"] = json!([]);
                document["arguments_digest"] = json!("d");
            }
            let domain = format!("semaprax.source-resumable-checkpoint-authentication.v{n}\0");
            let tag = key.authenticate(domain.as_bytes(), document.to_string().as_bytes());
            let hex = format!("{:x}", crate::digest_hex::LowerHex(tag));
            document["authentication"] = json!(format!("hmac-sha256:{hex}"));
            let open = |value: &Value| {
                version.open(&key, &scope, "app.ask", format!("{value}\n").as_bytes())
            };
            assert_eq!(open(&document).unwrap(), document);
            let mut changed = document.clone();
            changed["continuation"]["request"] = json!("e");
            assert_eq!(open(&changed), Err(Error::AuthenticationMismatch));
            document["authentication"] = json!(format!("hmac-sha256:{}", hex.to_ascii_uppercase()));
            let expected = if matches!(n, 1 | 3 | 4) {
                Error::NonCanonical
            } else {
                Error::AuthenticationMismatch
            };
            assert_eq!(open(&document), Err(expected));
            if n != 1 {
                changed["signature"] = json!({});
                let expected = if matches!(n, 2 | 5 | 6) {
                    Error::Malformed
                } else {
                    Error::AuthenticationMismatch
                };
                assert_eq!(open(&changed), Err(expected));
            }
        }
    }
}
