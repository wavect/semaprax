//! Operator-selected bounded serving: strict flag parsing and the cooperative
//! stop flag raised by `SIGINT`/`SIGTERM`.

use std::sync::atomic::AtomicBool;

use semaprax_native_host::reference_service::serve::PoolLimits;

const MAX_WORKERS: u64 = 16;
const MAX_QUEUE_CAPACITY: u64 = 64;
const MAX_TIMEOUT_MS: u64 = 30_000;
const DEFAULT_TIMEOUT_MS: u64 = 5_000;

/// Raw bounded-mode flags, each given at most once.
#[derive(Default)]
pub(super) struct BoundedFlags {
    workers: Option<u64>,
    queue_capacity: Option<u64>,
    request_timeout_ms: Option<u64>,
    drain_timeout_ms: Option<u64>,
}

impl BoundedFlags {
    pub(super) fn accept(&mut self, flag: &str, text: &str) -> Result<(), String> {
        let (slot, max) = match flag {
            "--workers" => (&mut self.workers, MAX_WORKERS),
            "--queue-capacity" => (&mut self.queue_capacity, MAX_QUEUE_CAPACITY),
            "--request-timeout-ms" => (&mut self.request_timeout_ms, MAX_TIMEOUT_MS),
            "--drain-timeout-ms" => (&mut self.drain_timeout_ms, MAX_TIMEOUT_MS),
            _ => return Err(format!("unknown flag {flag}")),
        };
        if slot.is_some() {
            return Err(format!("{flag} may be given only once"));
        }
        let Some(value) = decimal_in(text, max) else {
            return Err(format!("{flag} must be a decimal integer 1-{max}"));
        };
        *slot = Some(value);
        Ok(())
    }

    /// `None` keeps the serial loop. Only `--workers` selects bounded mode.
    pub(super) fn finish(self) -> Result<Option<PoolLimits>, &'static str> {
        let Some(workers) = self.workers else {
            if self.queue_capacity.is_some()
                || self.request_timeout_ms.is_some()
                || self.drain_timeout_ms.is_some()
            {
                return Err(
                    "--queue-capacity, --request-timeout-ms, and --drain-timeout-ms need --workers",
                );
            }
            return Ok(None);
        };
        if !cfg!(unix) {
            return Err("--workers is not supported on this platform: it needs Unix stop signals");
        }
        // Both counts are at most 64 here, so the conversions are lossless.
        PoolLimits::new(
            workers as usize,
            self.queue_capacity.unwrap_or(workers) as usize,
            self.request_timeout_ms.unwrap_or(DEFAULT_TIMEOUT_MS),
            self.drain_timeout_ms.unwrap_or(DEFAULT_TIMEOUT_MS),
        )
        .map(Some)
        .ok_or("bounded serving limits are not admitted")
    }
}

/// Canonical decimal only: no sign, whitespace, or leading zero.
fn decimal_in(text: &str, max: u64) -> Option<u64> {
    if text.starts_with('0') || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    text.parse().ok().filter(|value| (1..=max).contains(value))
}

#[cfg(unix)]
static STOP: AtomicBool = AtomicBool::new(false);

/// Async-signal-safe: one lock-free atomic store and nothing else.
#[cfg(unix)]
extern "C" fn request_stop(_signal: libc::c_int) {
    STOP.store(true, std::sync::atomic::Ordering::SeqCst);
}

/// Route `SIGINT` and `SIGTERM` to the returned flag. Repeated signals are
/// idempotent; the drain deadline bounds how long shutdown can take.
#[cfg(unix)]
pub(super) fn install_stop_flag() -> std::io::Result<&'static AtomicBool> {
    for signal in [libc::SIGINT, libc::SIGTERM] {
        // SAFETY: an all-zero `sigaction` is a valid value, and every field
        // the kernel reads is then set. The handler has the one-argument
        // signature required without `SA_SIGINFO`, lives for the whole
        // process, and only stores to a static atomic.
        let status = unsafe {
            let mut action: libc::sigaction = std::mem::zeroed();
            action.sa_sigaction = request_stop as *const () as libc::sighandler_t;
            action.sa_flags = libc::SA_RESTART;
            libc::sigemptyset(&mut action.sa_mask);
            libc::sigaction(signal, &action, std::ptr::null_mut())
        };
        if status != 0 {
            return Err(std::io::Error::last_os_error());
        }
    }
    Ok(&STOP)
}

/// Unreachable in practice: [`BoundedFlags::finish`] already refused.
#[cfg(not(unix))]
pub(super) fn install_stop_flag() -> std::io::Result<&'static AtomicBool> {
    Err(std::io::ErrorKind::Unsupported.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_are_canonical_decimals_within_bounds() {
        for text in ["", "0", "01", "+1", "-1", " 1", "1 ", "1_0", "0x1", "17"] {
            assert!(
                BoundedFlags::default().accept("--workers", text).is_err(),
                "{text:?}"
            );
        }
        for (flag, max) in [
            ("--workers", 16_u64),
            ("--queue-capacity", 64),
            ("--request-timeout-ms", 30_000),
            ("--drain-timeout-ms", 30_000),
        ] {
            for value in [1, max] {
                let mut flags = BoundedFlags::default();
                assert_eq!(flags.accept(flag, &value.to_string()), Ok(()));
                assert_eq!(
                    flags.accept(flag, "1"),
                    Err(format!("{flag} may be given only once"))
                );
            }
            assert_eq!(
                BoundedFlags::default().accept(flag, &(max + 1).to_string()),
                Err(format!("{flag} must be a decimal integer 1-{max}"))
            );
        }
    }

    #[test]
    fn only_workers_selects_bounded_mode() {
        assert!(matches!(BoundedFlags::default().finish(), Ok(None)));
        for flag in [
            "--queue-capacity",
            "--request-timeout-ms",
            "--drain-timeout-ms",
        ] {
            let mut flags = BoundedFlags::default();
            flags.accept(flag, "1").unwrap();
            assert!(flags.finish().is_err(), "{flag}");
        }
        let mut flags = BoundedFlags::default();
        flags.accept("--workers", "2").unwrap();
        if cfg!(unix) {
            assert!(matches!(flags.finish(), Ok(Some(_))));
        } else {
            assert!(flags.finish().is_err());
        }
    }
}
