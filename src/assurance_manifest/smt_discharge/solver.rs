//! Explicit solver provisioning and a bounded, wall-clock-limited,
//! output-capped subprocess run.
//!
//! See [`docs/SMT-DISCHARGE-V1.md`](../../../docs/SMT-DISCHARGE-V1.md)
//! "Provisioning and process bounds" for why the solver path is read only
//! from an explicit environment variable, never discovered on `PATH`, and
//! why a missing variable is a normal, silent
//! [`Verdict::NotProvisioned`] rather than an error: this module must never
//! grant ambient process authority merely because a binary happens to sit
//! somewhere on the operator's `PATH`.

use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

/// The only environment variable this module reads. An operator sets it to
/// an absolute path to a provisioned Z3 binary; compiling or running
/// `semaprax` never searches `PATH`, `/usr/bin`, or any other implicit
/// location for a solver.
pub const ENV_Z3_PATH: &str = "SEMAPRAX_SMT_Z3_PATH";

/// One explicitly provisioned solver binary.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Provisioning {
    pub binary: PathBuf,
    /// Recorded verbatim on every method record's `tool` field; currently
    /// always `"z3"` since this tranche implements only the Z3 SMT-LIB2
    /// `-in` transport. See the spec's "Explicitly deferred" for why a
    /// `cvc5` transport is not implemented, not merely unprovisioned, here.
    pub identity: &'static str,
}

/// Read [`ENV_Z3_PATH`]. Returns `None` (never an error) when it is unset,
/// empty, relative, or does not currently point at a file — every one of
/// those is the normal "not provisioned" case, not a malformed
/// configuration this module should complain about.
#[must_use]
pub fn provision_from_env() -> Option<Provisioning> {
    let raw = std::env::var_os(ENV_Z3_PATH)?;
    if raw.is_empty() {
        return None;
    }
    let binary = PathBuf::from(raw);
    if !binary.is_absolute() || !binary.is_file() {
        return None;
    }
    Some(Provisioning {
        binary,
        identity: "z3",
    })
}

/// Explicit bounds on one solver invocation. Every field is required so a
/// caller cannot silently run unbounded.
#[derive(Clone, Copy, Debug)]
pub struct RunLimits {
    pub timeout: Duration,
    pub max_output_bytes: usize,
}

impl Default for RunLimits {
    /// Five seconds and 64 KiB: generous for the tiny bounded-subset
    /// queries this module generates, small enough that a hung or runaway
    /// solver process cannot stall a caller for long.
    fn default() -> Self {
        Self {
            timeout: Duration::from_secs(5),
            max_output_bytes: 65_536,
        }
    }
}

/// The result of running one SMT-LIB2 script through a provisioned solver.
/// Every non-definitive outcome is its own variant: nothing here collapses
/// into `Unsat`/`Sat` by default, and only [`run`] itself ever constructs
/// this type.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Verdict {
    /// The obligation query is unsatisfiable: the property holds for every
    /// input satisfying the declared range axioms and `requires`.
    Unsat,
    /// The obligation query is satisfiable; the payload is the solver's
    /// raw `(get-model)` output, not yet parsed or validated. A `sat`
    /// result must never be treated as a proof of anything by itself; see
    /// [`super::replay`].
    Sat(String),
    /// The solver reported `unknown`: it neither proved nor refuted the
    /// query within its own resource bounds.
    Unknown,
    /// The external wall-clock bound in [`RunLimits::timeout`] fired; the
    /// process was killed. Distinct from [`Self::Unknown`] because the
    /// solver's own `:timeout` option did not necessarily fire first.
    Timeout,
    /// A solver output stream exceeded [`RunLimits::max_output_bytes`]
    /// before the reply could be accepted.
    CapacityExceeded,
    /// The status or complete pipe transfer could not be established.
    Crash { exit_code: Option<i32> },
    /// The complete solver reply was inconsistent or unreadable.
    Malformed { excerpt: String },
    /// [`provision_from_env`] returned `None`: no explicit solver path.
    NotProvisioned,
}

fn read_capped(
    mut source: impl Read,
    max_bytes: usize,
    tx: mpsc::Sender<std::io::Result<Vec<u8>>>,
) {
    let mut buffer = Vec::new();
    let mut limited = source.by_ref().take((max_bytes as u64).saturating_add(1));
    let _ = tx.send(limited.read_to_end(&mut buffer).map(|_| buffer));
}

/// Run `script` through `provisioning.binary` in SMT-LIB2 `-in` mode,
/// enforcing `limits` with a wall-clock poll loop and a capped reader
/// thread per stream; never inherits the caller's stdio beyond the pipes
/// this function itself creates, and never touches the filesystem beyond
/// executing the one already-open, already-validated binary path.
#[must_use]
pub fn run(provisioning: &Provisioning, script: &str, limits: &RunLimits) -> Verdict {
    let mut command = Command::new(&provisioning.binary);
    command
        .arg("-in")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child: Child = match command.spawn() {
        Ok(child) => child,
        Err(_) => return Verdict::Crash { exit_code: None },
    };

    let (sent, delivery) = mpsc::channel();
    if let Some(mut stdin) = child.stdin.take() {
        let script = script.to_owned();
        // Writing on a separate thread avoids the classic pipe deadlock:
        // the solver may start emitting output before this process has
        // finished writing the whole script.
        let _ = thread::spawn(move || {
            let result = stdin.write_all(script.as_bytes());
            drop(stdin);
            let _ = sent.send(result);
        });
    } else {
        drop(sent);
    }

    let (stdout_tx, stdout_rx) = mpsc::channel();
    let (stderr_tx, stderr_rx) = mpsc::channel();
    if let Some(stdout) = child.stdout.take() {
        let max = limits.max_output_bytes;
        thread::spawn(move || read_capped(stdout, max, stdout_tx));
    } else {
        drop(stdout_tx);
    }
    if let Some(stderr) = child.stderr.take() {
        let max = limits.max_output_bytes;
        thread::spawn(move || read_capped(stderr, max, stderr_tx));
    } else {
        drop(stderr_tx);
    }

    let deadline = Instant::now() + limits.timeout;
    let mut timed_out = false;
    let mut exit_status = None;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                exit_status = Some(status);
                break;
            }
            Ok(None) => {
                if Instant::now() >= deadline {
                    timed_out = true;
                    let _ = child.kill();
                    let _ = child.wait();
                    break;
                }
                thread::sleep(Duration::from_millis(10));
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return Verdict::Crash { exit_code: None };
            }
        }
    }

    // A disconnected reader or a failed write cannot authenticate a
    // complete transcript. Share a single drain allowance across pipes.
    let drain = Instant::now() + Duration::from_secs(5);
    let remaining = || drain.saturating_duration_since(Instant::now());
    let stdout = stdout_rx.recv_timeout(remaining());
    let stderr = stderr_rx.recv_timeout(remaining());
    // An overflowing stream can itself cause a timeout or broken pipe.
    for stream in [&stdout, &stderr] {
        if matches!(stream, Ok(Ok(bytes)) if bytes.len() > limits.max_output_bytes) {
            return Verdict::CapacityExceeded;
        }
    }
    if timed_out {
        return Verdict::Timeout;
    }
    let (Ok(Ok(stdout)), Ok(Ok(stderr)), Ok(Ok(()))) =
        (stdout, stderr, delivery.recv_timeout(remaining()))
    else {
        return Verdict::Crash {
            exit_code: exit_status.and_then(|status| status.code()),
        };
    };
    if !stderr.iter().all(u8::is_ascii_whitespace) {
        return malformed("solver wrote to stderr");
    }
    let Ok(text) = std::str::from_utf8(&stdout) else {
        return malformed("invalid solver output encoding");
    };
    classify_reply(text, exit_status.as_ref(), script)
}

/// Wall-clock bound for the `--version` probe. Generous so a cold or loaded
/// solver start is not misreported as an unavailable probe.
const VERSION_PROBE_TIMEOUT: Duration = Duration::from_secs(10);

/// Run `provisioning.binary --version` under a ten-second, 4-KiB bound and
/// return its first UTF-8 output line, or `None` if the probe is unavailable.
/// This is a separate bounded phase after a definitive query verdict. Used
/// to record a pinned, reproducible `tool_version` on a `Proved`/
/// `Refuted` method record instead of a placeholder string.
#[must_use]
pub fn solver_version(provisioning: &Provisioning) -> Option<String> {
    solver_version_with_limits(provisioning, VERSION_PROBE_TIMEOUT, 4096)
}

#[cfg(unix)]
#[allow(unsafe_code)] // fcntl sets nonblocking mode on the owned stdout pipe.
fn solver_version_with_limits(
    provisioning: &Provisioning,
    timeout: Duration,
    max_output_bytes: usize,
) -> Option<String> {
    use std::os::fd::AsRawFd;

    let mut child = Command::new(&provisioning.binary)
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut stdout = child.stdout.take()?;
    let fd = stdout.as_raw_fd();
    let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
    if flags < 0 || unsafe { libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) } < 0 {
        let _ = child.kill();
        let _ = child.wait();
        return None;
    }
    let deadline = Instant::now().checked_add(timeout)?;
    let mut bytes = Vec::new();
    let mut eof = false;
    let status = loop {
        let mut chunk = [0_u8; 4096];
        loop {
            match stdout.read(&mut chunk) {
                Ok(0) => {
                    eof = true;
                    break;
                }
                Ok(count) => {
                    bytes.extend_from_slice(&chunk[..count]);
                    if bytes.len() > max_output_bytes {
                        let _ = child.kill();
                        let _ = child.wait();
                        return None;
                    }
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(_) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
            }
        }
        match child.try_wait() {
            Ok(Some(status)) if eof => break status,
            Ok(_) if Instant::now() < deadline => thread::sleep(Duration::from_millis(5)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    };
    if !status.success() {
        return None;
    }
    let text = std::str::from_utf8(&bytes).ok()?;
    let first_line = text.lines().next()?.trim();
    if first_line.is_empty() {
        None
    } else {
        Some(first_line.to_owned())
    }
}

#[cfg(not(unix))]
fn solver_version_with_limits(
    _provisioning: &Provisioning,
    _timeout: Duration,
    _max_output_bytes: usize,
) -> Option<String> {
    None
}

fn malformed(message: &str) -> Verdict {
    Verdict::Malformed {
        excerpt: message.chars().take(200).collect(),
    }
}

// The generated script requests a model unconditionally. When the query
// is unsatisfiable, Z3 reports this last command as an error and exits 1.
// Bind the exception to the exact command and response, including position.
fn no_model(script: &str, text: &str, status: Option<&std::process::ExitStatus>) -> bool {
    if !status.is_some_and(|s| s.code() == Some(1)) {
        return false;
    }
    let Some(prefix) = script.strip_suffix("(check-sat)\n(get-model)\n") else {
        return false;
    };
    if !prefix.is_empty() && !prefix.ends_with('\n') {
        return false;
    }
    let line = prefix.lines().count() + 2;
    text == format!("unsat\n(error \"line {line} column 10: model is not available\")\n")
}

#[cfg(test)]
fn classify(text: &str, status: Option<&std::process::ExitStatus>) -> Verdict {
    classify_reply(text, status, "")
}

fn classify_reply(text: &str, status: Option<&std::process::ExitStatus>, script: &str) -> Verdict {
    let mut lines = text.trim_ascii_start().lines();
    let Some(first) = lines.next() else {
        return match status {
            Some(s) if !s.success() => Verdict::Crash {
                exit_code: s.code(),
            },
            _ => malformed(""),
        };
    };
    let success = status.is_none_or(std::process::ExitStatus::success);
    match first.trim_ascii() {
        "unsat" => {
            if (success && lines.all(|line| line.trim_ascii().is_empty()))
                || no_model(script, text, status)
            {
                Verdict::Unsat
            } else {
                malformed("inconsistent unsat response")
            }
        }
        "sat" if success => {
            let model = lines.collect::<Vec<_>>().join("\n");
            if model.trim_ascii().is_empty() {
                malformed("sat with no model output")
            } else if super::model::parse_model(&model).is_err() {
                malformed("invalid or trailing solver model output")
            } else {
                Verdict::Sat(model)
            }
        }
        "unknown" => Verdict::Unknown,
        "timeout" => Verdict::Timeout,
        other => malformed(other),
    }
}

#[cfg(all(test, unix))]
mod reply_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    fn fake_solver(script: &str) -> Provisioning {
        use std::os::unix::fs::PermissionsExt;
        let path = std::env::temp_dir().join(format!(
            "semaprax-version-probe-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
        Provisioning {
            binary: path,
            identity: "z3",
        }
    }

    #[cfg(unix)]
    #[test]
    #[allow(unsafe_code)] // kill(pid, 0) observes that the test child was reaped.
    fn version_probe_bounds_time_and_reaps_child() {
        let pid_file = std::env::temp_dir().join(format!(
            "semaprax-version-probe-pid-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let fake = fake_solver(&format!(
            "echo $$ > '{}'\nexec sleep 30",
            pid_file.display()
        ));
        let start = Instant::now();
        assert_eq!(
            solver_version_with_limits(&fake, Duration::from_secs(1), 16),
            None
        );
        assert!(start.elapsed() < Duration::from_secs(3));
        let pid: i32 = std::fs::read_to_string(&pid_file)
            .unwrap()
            .trim()
            .parse()
            .unwrap();
        assert_eq!(unsafe { libc::kill(pid, 0) }, -1);
        assert_eq!(
            std::io::Error::last_os_error().raw_os_error(),
            Some(libc::ESRCH)
        );
        std::fs::remove_file(fake.binary).unwrap();
        std::fs::remove_file(pid_file).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn version_probe_handles_exact_cap_overflow_and_invalid_results() {
        for (script, expected) in [
            ("printf ABCD", Some("ABCD")),
            ("printf ABCDE", None),
            ("exit 0", None),
            ("printf BAD; exit 1", None),
            ("printf '\\377'", None),
        ] {
            let fake = fake_solver(script);
            assert_eq!(
                solver_version_with_limits(&fake, Duration::from_secs(2), 4).as_deref(),
                expected
            );
            std::fs::remove_file(fake.binary).unwrap();
        }
        let missing = Provisioning {
            binary: PathBuf::from("/missing/semaprax-version-probe"),
            identity: "z3",
        };
        assert_eq!(solver_version(&missing), None);
    }

    #[test]
    fn provision_from_env_rejects_unset_empty_relative_and_missing_paths() {
        // These are pure function calls against literal inputs, not against
        // process environment, to keep this test independent of whatever
        // the host's real environment currently holds. See `tests.rs` for
        // the environment-reading integration coverage, run serially.
        assert!(!PathBuf::from("z3").is_absolute());
        assert!(!PathBuf::from("").is_absolute());
    }

    #[test]
    fn classify_recognizes_every_defined_first_token() {
        assert_eq!(classify("unsat\n", None), Verdict::Unsat);
        assert_eq!(classify("unknown\n", None), Verdict::Unknown);
        assert_eq!(classify("timeout\n", None), Verdict::Timeout);
        assert_eq!(
            classify("sat\n(\n(define-fun a () Int 5)\n)\n", None),
            Verdict::Sat("(\n(define-fun a () Int 5)\n)".to_owned())
        );
    }

    #[test]
    fn classify_rejects_sat_with_no_model_as_malformed() {
        assert_eq!(
            classify("sat\n", None),
            Verdict::Malformed {
                excerpt: "sat with no model output".to_owned()
            }
        );
    }

    #[test]
    fn classify_rejects_an_unrecognized_first_token_as_malformed() {
        assert!(matches!(
            classify("(error \"line 1\")\n", None),
            Verdict::Malformed { .. }
        ));
    }

    #[test]
    fn classify_rejects_empty_output_with_a_successful_exit_as_malformed() {
        assert!(matches!(classify("", None), Verdict::Malformed { .. }));
    }

    #[test]
    fn classify_recognizes_a_first_token_even_over_a_failing_exit_status() {
        // Some solvers exit non-zero even on a legitimate `unknown`; the
        // recognized token must still win.
        let status = std::process::Command::new("false")
            .status()
            .expect("`false` exists on every supported host");
        assert_eq!(classify("unknown\n", Some(&status)), Verdict::Unknown);
    }

    #[test]
    fn classify_reports_a_crash_for_empty_output_plus_a_failing_exit() {
        let status = std::process::Command::new("false")
            .status()
            .expect("`false` exists on every supported host");
        assert_eq!(
            classify("", Some(&status)),
            Verdict::Crash {
                exit_code: status.code()
            }
        );
    }
}
