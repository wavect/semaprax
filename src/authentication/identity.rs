//! Bounded external identity verification for an embedding host.
//!
//! The host supplies a trusted key snapshot, its current generation and
//! the time. This profile never retrieves a key or opens a local session.
//! See docs/AUTHENTICATION-HOST-V1.md for the closed claims vocabulary.
mod policy;
mod verifier;

pub use policy::RequestPolicy;
pub use verifier::Verifier;

/// A closed reason suitable for host-side metrics. No bearer bytes or
/// unverified labels are copied to diagnostics.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Refusal {
    Configuration,
    Stale,
    Invalid,
    Denied,
}

/// A successful verification at one point in time. Reverify each incoming
/// request against the current snapshot before invoking its handler.
pub struct Claims {
    issuer: String,
    subject: String,
    audience: String,
    expires: u64,
}

impl Claims {
    pub fn issuer(&self) -> &str {
        &self.issuer
    }

    pub fn subject(&self) -> &str {
        &self.subject
    }

    pub fn audience(&self) -> &str {
        &self.audience
    }

    /// First invalid Unix second.
    pub fn expires(&self) -> u64 {
        self.expires
    }
}

impl std::fmt::Debug for Claims {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.write_str("Claims([REDACTED])")
    }
}
