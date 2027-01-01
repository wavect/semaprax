//! A checked request describes one proposed operation. Only the embedding
//! host can approve it and only its bound sink can use the credential.
//!
//! The request has no secret field. Keep the actual credential inside the
//! sink. Never treat a reference supplied by a program as a path or URL.
mod checked;
mod lease;

pub use lease::{Approval, Broker};

/// Closed host outcomes. None carry provider errors, labels or credential data.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Refusal {
    Invalid,
    Denied,
    Expired,
    Revoked,
    Cancelled,
    Used,
    Busy,
    Sink,
}

/// Untrusted intent from an evaluated SEMAPRAX function. The broker binds
/// the entire request, including the exact source revision and entry ID.
#[derive(Clone, Eq, PartialEq)]
pub struct Request {
    reference: String,
    purpose: String,
    consumer: String,
    operation: String,
    expires: u64,
    revision: [u8; 32],
    entry: String,
}

impl std::fmt::Debug for Request {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.write_str("Request([REDACTED])")
    }
}

impl Request {
    pub fn reference(&self) -> &str {
        &self.reference
    }
    pub fn purpose(&self) -> &str {
        &self.purpose
    }
    pub fn consumer(&self) -> &str {
        &self.consumer
    }
    pub fn operation(&self) -> &str {
        &self.operation
    }
    /// Exclusive expiry in the caller's clock domain.
    pub fn expires(&self) -> u64 {
        self.expires
    }
    pub fn revision(&self) -> &[u8; 32] {
        &self.revision
    }
    pub fn entry(&self) -> &str {
        &self.entry
    }
}

fn valid_label(value: &str) -> bool {
    (1..=96).contains(&value.len())
        && value.as_bytes()[0].is_ascii_alphanumeric()
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}
