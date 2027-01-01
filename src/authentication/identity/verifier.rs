//! Offline verification of compact Ed25519 JWTs from one external issuer.
//!
//! This trust domain is separate from [`crate::authentication::session`]: it
//! shares no key, token format or policy with SEMAPRAX's own sessions.

use std::collections::BTreeSet;
use std::fmt;

use ed25519_dalek::{Signature, VerifyingKey};
use serde::{de::DeserializeOwned, Deserialize, Deserializer};

use super::{Claims, Refusal};
use crate::authentication::session::base64url_decode;

/// The fully specified algorithm name registered by RFC 9864.
const ALGORITHM: &str = "Ed25519";
const MAX_TOKEN_BYTES: usize = 1536;
const MAX_KEYS: usize = 16;
const MAX_NAME_BYTES: usize = 64;
const MAX_LABEL_BYTES: usize = 256;

/// An immutable snapshot of one issuer's trusted keys and token policy.
///
/// # Supported profile
///
/// Tokens are compact JWS values of at most 1,536 bytes, with at most 768
/// encoded bytes per segment. The header holds exactly `alg`, `typ` and `kid`.
/// `alg` must be `Ed25519` and `typ` must equal the configured type byte for
/// byte. The payload holds `iss`, `sub`, `aud`, `exp` and `iat`, and may hold
/// `nbf`. `aud` is a single string and times are unsigned integer Unix seconds.
/// Any other, missing or repeated field is refused, so an issuer that adds
/// claims needs a wider profile. There is no clock leeway.
///
/// # Keys and freshness
///
/// The caller supplies keys it already trusts. A token never supplies a key or
/// causes a lookup outside this snapshot. To add, replace or withdraw a key,
/// build a new snapshot with a new generation and advance the independently
/// stored current generation. The old snapshot then refuses every token as
/// [`Refusal::Stale`], as does any snapshot once `now` reaches `valid_until`.
/// Overlapping rotation lists both keys in the new snapshot.
///
/// The verifier cannot detect a generation or clock value that the caller
/// failed to update. It does not track replay or revocation of single tokens.
pub struct Verifier {
    issuer: String,
    audience: String,
    token_type: String,
    generation: u64,
    valid_until: u64,
    keys: Vec<(String, VerifyingKey)>,
}

impl fmt::Debug for Verifier {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("Verifier").finish_non_exhaustive()
    }
}

/// The complete admitted header. Serde refuses repeated fields after decoding
/// JSON escapes, so an escaped alias of a field name is also a repeat.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Header {
    alg: String,
    typ: String,
    kid: String,
}

/// The complete admitted payload.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Payload {
    iss: String,
    sub: String,
    aud: String,
    exp: u64,
    iat: u64,
    #[serde(default, deserialize_with = "present")]
    nbf: Option<u64>,
}

/// Admits an absent `nbf` through its default while refusing an explicit null.
fn present<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<u64>, D::Error> {
    u64::deserialize(deserializer).map(Some)
}

impl Verifier {
    /// Builds a snapshot from independently trusted configuration.
    ///
    /// `keys` holds 1 to 16 pairs of key ID and Ed25519 public key. IDs and key
    /// bytes must each be unique. `generation` must be nonzero. `valid_until`
    /// is the first Unix second at which the snapshot is no longer usable.
    ///
    /// # Errors
    ///
    /// Returns [`Refusal::Configuration`] for an empty, oversized, ambiguous or
    /// malformed value, including an invalid or small-order public key.
    pub fn new(
        issuer: &str,
        audience: &str,
        token_type: &str,
        generation: u64,
        valid_until: u64,
        keys: &[(&str, [u8; 32])],
    ) -> Result<Self, Refusal> {
        if !is_label(issuer)
            || !is_label(audience)
            || !is_name(token_type)
            || generation == 0
            || valid_until == 0
            || keys.is_empty()
            || keys.len() > MAX_KEYS
        {
            return Err(Refusal::Configuration);
        }
        let mut ids = BTreeSet::new();
        let mut encodings = BTreeSet::new();
        let mut trusted = Vec::with_capacity(keys.len());
        for (id, bytes) in keys {
            if !is_name(id) || !ids.insert(*id) || !encodings.insert(*bytes) {
                return Err(Refusal::Configuration);
            }
            let key = VerifyingKey::from_bytes(bytes).map_err(|_| Refusal::Configuration)?;
            if key.is_weak() {
                return Err(Refusal::Configuration);
            }
            trusted.push(((*id).to_owned(), key));
        }
        Ok(Self {
            issuer: issuer.to_owned(),
            audience: audience.to_owned(),
            token_type: token_type.to_owned(),
            generation,
            valid_until,
            keys: trusted,
        })
    }

    /// Returns the claims of `token` only after every check succeeds.
    ///
    /// `current_generation` and `now`, in Unix seconds, must come from trusted
    /// host state and never from the token. A token is valid from the later of
    /// `iat` and `nbf`, inclusive, until `exp`, exclusive.
    ///
    /// # Errors
    ///
    /// Returns [`Refusal::Stale`] before reading the token if this snapshot is
    /// superseded or expired. Every token fault returns [`Refusal::Invalid`]
    /// without saying which check failed.
    pub fn verify(
        &self,
        token: &str,
        current_generation: u64,
        now: u64,
    ) -> Result<Claims, Refusal> {
        if current_generation != self.generation || now >= self.valid_until {
            return Err(Refusal::Stale);
        }
        if token.len() > MAX_TOKEN_BYTES {
            return Err(Refusal::Invalid);
        }
        let (signing_input, signature) = token.rsplit_once('.').ok_or(Refusal::Invalid)?;
        let (header, payload) = signing_input.split_once('.').ok_or(Refusal::Invalid)?;
        // A fourth segment leaves a dot in `payload`, which is outside the
        // base64url alphabet. Check it here so the shape rule stands alone.
        if payload.contains('.') {
            return Err(Refusal::Invalid);
        }

        let header: Header = object(&decode(header)?)?;
        if header.alg != ALGORITHM || header.typ != self.token_type {
            return Err(Refusal::Invalid);
        }
        let (_, key) = self
            .keys
            .iter()
            .find(|(id, _)| *id == header.kid)
            .ok_or(Refusal::Invalid)?;
        let signature: [u8; 64] = decode(signature)?
            .try_into()
            .map_err(|_| Refusal::Invalid)?;
        key.verify_strict(signing_input.as_bytes(), &Signature::from_bytes(&signature))
            .map_err(|_| Refusal::Invalid)?;

        // The payload stays undecoded until its signature is verified.
        let payload: Payload = object(&decode(payload)?)?;
        if payload.iss != self.issuer
            || payload.aud != self.audience
            || !is_label(&payload.sub)
            || payload.iat > now
            || payload.exp <= now
            || payload.nbf.is_some_and(|not_before| not_before > now)
        {
            return Err(Refusal::Invalid);
        }
        Ok(Claims {
            issuer: payload.iss,
            subject: payload.sub,
            audience: payload.aud,
            expires: payload.exp,
        })
    }
}

/// Decodes one segment as canonical unpadded base64url of at most 768 bytes.
fn decode(segment: &str) -> Result<Vec<u8>, Refusal> {
    base64url_decode(segment).map_err(|_| Refusal::Invalid)
}

/// Parses exactly one JSON object. Derived structs also accept a positional
/// array, so the opening brace is required before serde sees the value.
fn object<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, Refusal> {
    let first = bytes
        .iter()
        .find(|byte| !matches!(byte, b' ' | b'\t' | b'\n' | b'\r'));
    if first != Some(&b'{') {
        return Err(Refusal::Invalid);
    }
    serde_json::from_slice(bytes).map_err(|_| Refusal::Invalid)
}

/// A bounded issuer, audience or subject without control characters.
fn is_label(value: &str) -> bool {
    !value.is_empty() && value.len() <= MAX_LABEL_BYTES && !value.chars().any(char::is_control)
}

/// A bounded key ID or token type of visible ASCII that JSON need not escape.
fn is_name(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_NAME_BYTES
        && value
            .bytes()
            .all(|byte| byte.is_ascii_graphic() && !matches!(byte, b'"' | b'\\'))
}
