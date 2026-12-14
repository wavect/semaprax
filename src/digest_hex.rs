//! Allocation-free digest formatting and lowercase hexadecimal byte transport.

use sha2::{Digest, Sha256};
use std::fmt;

const LOWER: &[u8; 16] = b"0123456789abcdef";

/// Encode variable-length bytes without allocating a temporary string per byte.
pub(crate) fn encode_bytes(bytes: &[u8]) -> String {
    encode_prefixed_bytes("", bytes)
}

/// Build a symbol from its literal prefix and the exact encoded payload.
pub(crate) fn encode_prefixed_bytes(prefix: &str, bytes: &[u8]) -> String {
    encode_framed_bytes(prefix, bytes, "")
}

/// Hex digits need no JSON escaping. Include both delimiters in the reservation.
pub(crate) fn encode_framed_bytes(prefix: &str, bytes: &[u8], suffix: &str) -> String {
    let mut text = String::with_capacity(prefix.len() + bytes.len() * 2 + suffix.len());
    text.push_str(prefix);
    for &byte in bytes {
        text.push(LOWER[usize::from(byte >> 4)] as char);
        text.push(LOWER[usize::from(byte & 15)] as char);
    }
    text.push_str(suffix);
    text
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum HexError {
    Length,
    Digit,
}

pub(crate) fn decode_bytes(text: &str, max_bytes: usize) -> Option<Vec<u8>> {
    try_decode_bytes(text, max_bytes).ok()
}

/// Check framing and limits before syntax, and validate before allocating.
pub(crate) fn try_decode_bytes(text: &str, max_bytes: usize) -> Result<Vec<u8>, HexError> {
    let (pairs, tail) = text.as_bytes().as_chunks::<2>();
    if !tail.is_empty() || pairs.len() > max_bytes {
        return Err(HexError::Length);
    }
    if !is_lower_hex(text) {
        return Err(HexError::Digit);
    }
    Ok(pairs.iter().copied().map(decode_pair).collect())
}

/// Exact-width fields never need a heap allocation.
pub(crate) fn decode_fixed<const N: usize>(text: &str) -> Option<[u8; N]> {
    let (pairs, tail) = text.as_bytes().as_chunks::<2>();
    if !tail.is_empty() || pairs.len() != N || !is_lower_hex(text) {
        return None;
    }
    Some(std::array::from_fn(|i| decode_pair(pairs[i])))
}

// Both callers validate the entire field before converting pairs.
fn decode_pair([hi, lo]: [u8; 2]) -> u8 {
    let digit = |b: u8| if b <= b'9' { b - b'0' } else { b - b'a' + 10 };
    digit(hi) * 16 + digit(lo)
}

fn is_lower_hex(text: &str) -> bool {
    text.bytes()
        .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

/// Adapts digest output bytes to the lowercase hexadecimal formatter.
///
/// This preserves the formatting surface that `digest` 0.10 exposed while
/// keeping canonical digest rendering independent of its backing array type.
#[doc(hidden)]
pub struct LowerHex<T>(pub T);

impl<T: AsRef<[u8]>> fmt::LowerHex for LowerHex<T> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let digest = self.0.as_ref();
        if digest.len() != 32 {
            return Err(fmt::Error);
        }
        let mut encoded = [0u8; 64];
        for (index, byte) in digest.iter().copied().enumerate() {
            encoded[index * 2] = LOWER[usize::from(byte >> 4)];
            encoded[index * 2 + 1] = LOWER[usize::from(byte & 0x0f)];
        }
        formatter.write_str(std::str::from_utf8(&encoded).map_err(|_| fmt::Error)?)
    }
}

/// Recognize `sha256:` followed by 64 lowercase ASCII hexadecimal digits.
pub(crate) fn is_sha256_wire_form(value: &str) -> bool {
    const PREFIX: &str = "sha256:";
    value.len() == PREFIX.len() + 64 && value.strip_prefix(PREFIX).is_some_and(is_lower_hex)
}

/// Hash the exact bytes with no framing or domain prefix.
pub(crate) fn plain_sha256(bytes: &[u8]) -> LowerHex<[u8; 32]> {
    LowerHex(Sha256::digest(bytes).into())
}

pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    format!("{:x}", plain_sha256(bytes))
}

/// Hash an existing wire domain, the payload's little-endian u64 length, and its bytes.
/// The caller controls the textual prefix and its output budget.
pub(crate) fn length_prefixed_sha256(domain: &[u8], payload: &[u8]) -> LowerHex<[u8; 32]> {
    let mut hasher = Sha256::new();
    hasher.update(domain);
    hasher.update((payload.len() as u64).to_le_bytes());
    hasher.update(payload);
    LowerHex(hasher.finalize().into())
}

/// Render the framed fingerprint for reports that allocate the digest separately.
pub(crate) fn payload_digest(domain: &[u8], payload: &[u8]) -> String {
    format!("sha256:{:x}", length_prefixed_sha256(domain, payload))
}

/// Render the framed payload fingerprint on the active builder budget.
pub(crate) fn budgeted_payload_digest(domain: &[u8], payload: &[u8]) -> String {
    crate::bounded_output::bformat!("sha256:{:x}", length_prefixed_sha256(domain, payload))
}

#[cfg(test)]
mod tests {
    use std::fmt::{self, Write as _};

    use super::LowerHex;

    #[test]
    fn byte_transport_is_exact_bounded_and_lowercase_only() {
        use super::{decode_bytes, encode_bytes};
        let bytes: Vec<_> = (0..=255).cycle().take(65536).collect();
        let text: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
        assert_eq!(encode_bytes(&bytes), text);
        assert_eq!(super::encode_framed_bytes("\"", &[], "\""), "\"\"");
        assert_eq!(
            super::encode_framed_bytes("{\"bytes\":\"", &bytes, "\"}"),
            format!("{{\"bytes\":\"{text}\"}}")
        );
        assert_eq!(decode_bytes(&text, bytes.len()).unwrap(), bytes);
        assert_eq!(decode_bytes(&text, bytes.len() - 1), None);
        assert_eq!(decode_bytes("", 0), Some(vec![]));
        for invalid in ["a", "0A", "ff0g", "é", " 0", "0:", "00\0f"] {
            assert_eq!(decode_bytes(invalid, usize::MAX), None);
        }
    }

    #[test]
    fn exact_fields_and_bounded_bytes_preserve_framing_and_error_order() {
        use super::{decode_fixed, try_decode_bytes, HexError};
        assert_eq!(decode_fixed::<0>(""), Some([]));
        assert_eq!(decode_fixed::<2>("00af"), Some([0, 175]));
        for invalid in ["", "abc", "abcde", "abcdef", "abCF", "ab+1", "abé", "🦀"] {
            assert_eq!(decode_fixed::<2>(invalid), None, "{invalid:?}");
        }
        assert_eq!(try_decode_bytes("ZZ", 0), Err(HexError::Length));
        assert_eq!(try_decode_bytes("Z", 1), Err(HexError::Length));
        assert_eq!(try_decode_bytes("ZZ", 1), Err(HexError::Digit));
        for byte in 0..=u8::MAX {
            let text = format!("{byte:02x}");
            assert_eq!(decode_fixed::<1>(&text), Some([byte]));
            assert_eq!(try_decode_bytes(&text, 1), Ok(vec![byte]));
        }
    }

    fn render(digest: &[u8]) -> Result<String, fmt::Error> {
        let mut output = String::new();
        write!(output, "{:x}", LowerHex(digest))?;
        Ok(output)
    }

    #[test]
    fn every_byte_renders_both_nibbles_in_order() {
        assert_eq!(render(&[0x00; 32]).unwrap(), "0".repeat(64));
        assert_eq!(render(&[0xff; 32]).unwrap(), "f".repeat(64));

        // A byte below 0x10 keeps its leading zero nibble. Dropping it would
        // shorten the digest and let distinct digests share a rendering.
        let mut digest = [0x00; 32];
        digest[0] = 0x0a;
        digest[31] = 0x01;
        let rendered = render(&digest).unwrap();
        assert_eq!(rendered.len(), 64);
        assert!(rendered.starts_with("0a"), "{rendered}");
        assert!(rendered.ends_with("01"), "{rendered}");

        // High and low nibbles are not transposed.
        let mut digest = [0x00; 32];
        digest[0] = 0xa0;
        assert!(render(&digest).unwrap().starts_with("a0"));
    }

    #[test]
    fn rendering_is_injective_and_fixed_width_over_every_byte_value() {
        let mut seen = std::collections::BTreeSet::new();
        for value in 0x00..=0xffu8 {
            let mut digest = [0x00; 32];
            digest[7] = value;
            let rendered = render(&digest).unwrap();
            assert_eq!(rendered.len(), 64, "{value:#04x} changed the width");
            assert_eq!(
                &rendered[14..16],
                format!("{value:02x}"),
                "{value:#04x} rendered at the wrong offset"
            );
            assert!(seen.insert(rendered), "{value:#04x} aliased another byte");
        }
        assert_eq!(seen.len(), 256);
    }

    #[test]
    fn digests_that_are_not_thirty_two_bytes_are_refused() {
        // Canonical digests are exactly 32 bytes. A shorter or longer input
        // must fail the formatter rather than emit a truncated or overlong
        // hexadecimal string that would still parse as a digest downstream.
        for length in [0usize, 1, 31, 33, 64] {
            assert!(
                render(&vec![0x11; length]).is_err(),
                "{length}-byte input was rendered"
            );
        }
        assert!(render(&[0x11; 32]).is_ok());
    }
}
