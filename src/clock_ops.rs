//! The closed clock operation (`docs/TEXT-TOOLKIT-V1.md`, "Read the clock").
//!
//! `clock_read()` returns the time that the host gave this invocation, in
//! milliseconds since 1970-01-01T00:00:00Z. The host samples or fixes that
//! time once, before the program starts, like argv and stdin. The operation
//! therefore cannot fail, every read of one run returns the same value, and no
//! engine consults an ambient clock while the program runs.
use crate::hir::ResolvedHostCommandOperation as Op;

pub(crate) const NAME: &str = "clock_read";
pub(crate) const ID: &str = "core.host.clock-read";
pub(crate) const EFFECT: &str = "clock.read";
/// 9999-12-31T23:59:59.999Z. A host never supplies a time outside `0..=MAX_MS`.
pub const MAX_MS: i64 = 253_402_300_799_999;

pub(crate) fn by_name(value: &str) -> Option<Op> {
    (value == NAME).then_some(Op::ClockRead)
}

pub(crate) fn by_id(value: &str) -> Option<Op> {
    (value == ID).then_some(Op::ClockRead)
}

/// Whether the module permits the clock, so that its host must supply a time.
pub(crate) fn permitted(permits: &[String]) -> bool {
    permits.iter().any(|permit| permit == EFFECT)
}

/// `permits` without the clock, for profiles that otherwise require an exact
/// canonical inventory. The clock sorts before every other host effect.
pub(crate) fn without_clock(permits: &[String]) -> &[String] {
    match permits {
        [first, rest @ ..] if first == EFFECT => rest,
        _ => permits,
    }
}

/// `time`, or why no host may supply it.
pub(crate) fn bounded(time: i64) -> Result<i64, String> {
    if (0..=MAX_MS).contains(&time) {
        Ok(time)
    } else {
        Err(format!(
            "the supplied time must be between 0 and {MAX_MS} milliseconds"
        ))
    }
}

/// The admitted host time, or why this program cannot start.
pub(crate) fn admit(permits: &[String], supplied: Option<i64>) -> Result<Option<i64>, String> {
    match supplied.filter(|_| permitted(permits)) {
        Some(time) => bounded(time).map(Some),
        None if permitted(permits) => Err(format!(
            "the program permits `{EFFECT}` and its host supplies no clock"
        )),
        None => Ok(None),
    }
}

/// The host's own clock, for an entry point that grants it.
pub fn system_time_ms() -> Option<i64> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?;
    i64::try_from(now.as_millis())
        .ok()
        .filter(|time| *time <= MAX_MS)
}
