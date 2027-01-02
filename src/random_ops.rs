//! Host randomness (`docs/HOST-RANDOMNESS-V1.md`): two closed operations and the
//! explicit grant that answers them.
//!
//! `host_random_bytes(count)` returns `count` bytes and `host_uuid_v4()` the 36
//! ASCII bytes of an RFC 9562 version 4 UUID. Both draw on a [`HostRandom`],
//! which an embedder creates with a byte budget. There is no default grant, and
//! a failure never falls back to a seed, a clock or a shorter result. The
//! deterministic `std.random` package is separate and shares nothing with this.
use crate::ast::{Param, ParamMode, Span, Type};
use crate::hir::ResolvedHostCommandOperation as Op;

pub(crate) const BYTES_NAME: &str = "host_random_bytes";
pub(crate) const UUID_NAME: &str = "host_uuid_v4";
pub(crate) const BYTES_ID: &str = "core.host.random-bytes";
pub(crate) const UUID_ID: &str = "core.host.uuid-v4";
pub(crate) const EFFECT: &str = "random.read";
pub(crate) const STATUS_DOMAIN: &str = "semaprax.host-random.v1";
pub(crate) const INVALID_SIZE: u32 = 1;
pub(crate) const BUDGET_EXHAUSTED: u32 = 2;
pub(crate) const PROVIDER_FAILED: u32 = 3;
pub(crate) const STATUS_CODES: [u32; 3] = [INVALID_SIZE, BUDGET_EXHAUSTED, PROVIDER_FAILED];

/// The most bytes one `host_random_bytes` returns; the least is 1.
pub const MAX_CALL_BYTES: usize = 4_096;
/// The largest budget of one grant.
pub const MAX_BUDGET_BYTES: usize = 65_536;
/// What one `host_uuid_v4` takes from the budget.
pub(crate) const UUID_DRAW_BYTES: usize = 16;
/// The length of the text of a UUID.
pub(crate) const UUID_TEXT_BYTES: usize = 36;

pub(crate) const MISSING: &str =
    "the program permits `random.read` and its host grants no randomness";
pub(crate) const UNPERMITTED: &str =
    "the host grants randomness, and the module does not permit `random.read`; a grant never adds a permit";
pub(crate) const NATIVE_REFUSAL: &str = "`random.read` runs only in the hosted interpreter, in `semaprax run` without `--native` and in the default Web package; generated C has no host randomness adapter";

pub(crate) const fn is_random(op: Op) -> bool {
    matches!(op, Op::HostRandomBytes | Op::HostUuidV4)
}

pub(crate) fn by_name(value: &str) -> Option<Op> {
    match value {
        BYTES_NAME => Some(Op::HostRandomBytes),
        UUID_NAME => Some(Op::HostUuidV4),
        _ => None,
    }
}

pub(crate) fn by_id(value: &str) -> Option<Op> {
    match value {
        BYTES_ID => Some(Op::HostRandomBytes),
        UUID_ID => Some(Op::HostUuidV4),
        _ => None,
    }
}

/// The most owned bytes that one call leaves in the program.
pub(crate) const fn result_capacity(op: Op) -> u64 {
    match op {
        Op::HostUuidV4 => UUID_TEXT_BYTES as u64,
        _ => MAX_CALL_BYTES as u64,
    }
}

pub(crate) fn ast_params(op: Op) -> Vec<Param> {
    if op == Op::HostUuidV4 {
        return Vec::new();
    }
    vec![Param {
        name: "count".to_owned(),
        mode: ParamMode::Value,
        ty: Type::Usize,
        span: Span::default(),
    }]
}

pub(crate) fn permitted(permits: &[String]) -> bool {
    permits.iter().any(|permit| permit == EFFECT)
}

/// Whether the permits of the module and the grant of its host agree, before
/// any of the program runs.
pub(crate) fn admit(permits: &[String], granted: bool) -> Result<(), String> {
    match (permitted(permits), granted) {
        (true, false) => Err(MISSING.to_owned()),
        (false, true) => Err(UNPERMITTED.to_owned()),
        _ => Ok(()),
    }
}

/// The source could not fill the whole buffer. It carries no detail, so that
/// none reaches a report.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RandomUnavailable;

/// A source of random bytes. `fill` writes the whole buffer or fails; what a
/// failed call wrote is discarded.
pub trait RandomProvider {
    fn fill(&mut self, bytes: &mut [u8]) -> Result<(), RandomUnavailable>;
}

#[cfg(not(any(target_arch = "wasm32", target_arch = "wasm64")))]
struct SystemRandom;

#[cfg(not(any(target_arch = "wasm32", target_arch = "wasm64")))]
impl RandomProvider for SystemRandom {
    fn fill(&mut self, bytes: &mut [u8]) -> Result<(), RandomUnavailable> {
        getrandom::fill(bytes).map_err(|_| RandomUnavailable)
    }
}

/// The authority to draw at most a fixed number of bytes from one source. The
/// budget belongs to the grant: runs that share a grant share what is left.
pub struct HostRandom {
    provider: Box<dyn RandomProvider>,
    remaining: usize,
}

impl std::fmt::Debug for HostRandom {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("HostRandom")
            .field("remaining", &self.remaining)
            .finish_non_exhaustive()
    }
}

impl HostRandom {
    /// A grant of `budget` bytes, 1 to [`MAX_BUDGET_BYTES`], from `provider`.
    pub fn new(provider: Box<dyn RandomProvider>, budget: usize) -> Result<Self, String> {
        if !(1..=MAX_BUDGET_BYTES).contains(&budget) {
            return Err(format!(
                "a randomness budget must be between 1 and {MAX_BUDGET_BYTES} bytes"
            ));
        }
        Ok(Self {
            provider,
            remaining: budget,
        })
    }

    /// A grant of `budget` bytes from the operating system.
    #[cfg(not(any(target_arch = "wasm32", target_arch = "wasm64")))]
    pub fn system(budget: usize) -> Result<Self, String> {
        Self::new(Box::new(SystemRandom), budget)
    }

    /// The bytes this grant may still draw.
    pub fn remaining(&self) -> usize {
        self.remaining
    }

    /// An attempt is charged before the source is asked, also when it fails.
    fn draw<const MAX: usize>(&mut self, count: usize) -> Result<Vec<u8>, u32> {
        if !(1..=MAX).contains(&count) {
            return Err(INVALID_SIZE);
        }
        self.remaining = self.remaining.checked_sub(count).ok_or(BUDGET_EXHAUSTED)?;
        let mut bytes = vec![0; count];
        self.provider
            .fill(&mut bytes)
            .map_err(|RandomUnavailable| PROVIDER_FAILED)?;
        Ok(bytes)
    }

    pub(crate) fn bytes(&mut self, count: u64) -> Result<Vec<u8>, u32> {
        let count = usize::try_from(count).map_err(|_| INVALID_SIZE)?;
        self.draw::<MAX_CALL_BYTES>(count)
    }

    /// RFC 9562, section 5.4: 122 random bits, version 4 and variant 10.
    pub(crate) fn uuid(&mut self) -> Result<Vec<u8>, u32> {
        const DIGITS: &[u8; 16] = b"0123456789abcdef";
        let mut bytes = self.draw::<UUID_DRAW_BYTES>(UUID_DRAW_BYTES)?;
        bytes[6] = (bytes[6] & 0x0f) | 0x40;
        bytes[8] = (bytes[8] & 0x3f) | 0x80;
        let mut text = Vec::with_capacity(UUID_TEXT_BYTES);
        for (index, byte) in bytes.into_iter().enumerate() {
            if matches!(index, 4 | 6 | 8 | 10) {
                text.push(b'-');
            }
            text.push(DIGITS[usize::from(byte >> 4)]);
            text.push(DIGITS[usize::from(byte & 15)]);
        }
        Ok(text)
    }
}
