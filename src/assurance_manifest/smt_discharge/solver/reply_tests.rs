//! Hostile solver replies, driven through the public [`run`] entry point with
//! a controlled local process standing in for Z3.
//!
//! Each fake records the SMT-LIB2 script it received, and every case checks
//! that record. A fake that failed to start therefore cannot make a rejection
//! case pass vacuously.

use super::super::{parse_model, ModelValue};
use super::{run, Provisioning, RunLimits, Verdict};
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// `(get-model)` is on line 4, matching [`MODEL_UNAVAILABLE`].
const SCRIPT: &str = "(set-logic QF_LIA)\n(assert false)\n(check-sat)\n(get-model)\n";

/// Z3's whole reply, with exit status 1, to an `unsat` query followed by
/// `(get-model)` on line 4.
const MODEL_UNAVAILABLE: &str = "unsat\n(error \"line 4 column 10: model is not available\")\n";

const MODEL: &str = "sat\n(\n  (define-fun a () Int\n    5)\n)\n";

/// Drains stdin, then replays the fixture's prepared streams.
const REPLAY: &str = "/bin/cat \"$0.out\"\n/bin/cat \"$0.err\" >&2";

struct FakeSolver {
    directory: PathBuf,
    provisioning: Provisioning,
}

impl FakeSolver {
    fn new(body: &str, stdout: &[u8], stderr: &[u8]) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let directory = std::env::temp_dir().join(format!(
            "semaprax-solver-reply-{}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&directory).unwrap();
        let fake = Self {
            provisioning: Provisioning {
                binary: directory.join("solver"),
                identity: "z3",
            },
            directory,
        };
        std::fs::write(fake.directory.join("solver.out"), stdout).unwrap();
        std::fs::write(fake.directory.join("solver.err"), stderr).unwrap();
        let binary = &fake.provisioning.binary;
        std::fs::write(
            binary,
            format!("#!/bin/sh\n/bin/cat > \"$0.stdin\"\n{body}\n"),
        )
        .unwrap();
        std::fs::set_permissions(binary, std::fs::Permissions::from_mode(0o700)).unwrap();
        fake
    }

    fn run(&self, script: &str, limits: &RunLimits) -> Verdict {
        let verdict = run(&self.provisioning, script, limits);
        let received = std::fs::read_to_string(self.directory.join("solver.stdin"))
            .unwrap_or_else(|error| panic!("fake solver did not run ({verdict:?}): {error}"));
        assert_eq!(received, script, "fake solver must read the whole script");
        verdict
    }
}

impl Drop for FakeSolver {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.directory);
    }
}

fn limits(max_output_bytes: usize) -> RunLimits {
    RunLimits {
        timeout: Duration::from_secs(10),
        max_output_bytes,
    }
}

fn reply_to(script: &str, stdout: &[u8], stderr: &[u8], exit_code: i32) -> Verdict {
    FakeSolver::new(&format!("{REPLAY}\nexit {exit_code}"), stdout, stderr)
        .run(script, &limits(65_536))
}

fn reply(stdout: &str, stderr: &str, exit_code: i32) -> Verdict {
    reply_to(SCRIPT, stdout.as_bytes(), stderr.as_bytes(), exit_code)
}

#[track_caller]
fn assert_indefinite(case: &str, verdict: &Verdict) {
    assert!(
        !matches!(verdict, Verdict::Sat(_) | Verdict::Unsat),
        "{case}: accepted as definitive: {verdict:?}"
    );
}

#[track_caller]
fn assert_model(verdict: Verdict, expected: &[(&str, ModelValue)]) {
    let Verdict::Sat(raw) = verdict else {
        panic!("expected a sat verdict, got {verdict:?}");
    };
    let model = parse_model(&raw).expect("accepted model must parse");
    let expected = expected
        .iter()
        .map(|(name, value)| ((*name).to_owned(), *value))
        .collect();
    assert_eq!(model, expected);
}

#[test]
fn clean_replies_are_accepted() {
    assert_eq!(reply("unsat\n", "", 0), Verdict::Unsat);
    assert_eq!(reply("unsat\n", " \n", 0), Verdict::Unsat);
    assert_model(reply(MODEL, "", 0), &[("a", ModelValue::Int(5))]);
}

#[test]
fn a_model_symbol_named_error_is_not_a_solver_error() {
    assert_model(
        reply(
            "sat\n(\n  (define-fun error () Int\n    (- 5))\n  (define-fun error_seen () Bool\n    true)\n)\n",
            "",
            0,
        ),
        &[
            ("error", ModelValue::Int(-5)),
            ("error_seen", ModelValue::Bool(true)),
        ],
    );
}

#[test]
fn mixed_and_conflicting_output_is_never_definitive() {
    let error = "(error \"line 2 column 9: unknown constant x\")\n";
    for stdout in [
        format!("{error}unsat\n"),
        format!("unsat\n{error}"),
        format!("{error}{MODEL}"),
        format!("sat\n{error}"),
        format!("{MODEL}{error}"),
        format!("sat\n{error}(\n  (define-fun a () Int 5)\n)\n"),
        format!("{error}{MODEL_UNAVAILABLE}"),
        format!("{MODEL_UNAVAILABLE}{error}"),
        "unsat\nunsat\n".to_owned(),
        "unsat\nsat\n".to_owned(),
        "sat\nunsat\n".to_owned(),
        "unsat\nunknown\n".to_owned(),
        "unknown\nunsat\n".to_owned(),
        "timeout\nunsat\n".to_owned(),
        format!("unsat\n{MODEL}"),
        format!("{MODEL}unsat\n"),
        format!("{MODEL}{MODEL}"),
        "unsat trailing\n".to_owned(),
        "sat\n".to_owned(),
        "sat\n(\n  (define-fun a () Int 5)\n".to_owned(),
        "sat\n(\n  (define-fun a () Int (+ 1 2))\n)\n".to_owned(),
    ] {
        // Status 1 is what Z3 reports after an error, and status 0 isolates
        // the output check from the status check.
        for exit_code in [0, 1] {
            assert_indefinite(
                &format!("{stdout:?} with exit {exit_code}"),
                &reply(&stdout, "", exit_code),
            );
        }
    }
}

#[test]
fn failed_exits_are_never_definitive() {
    for stdout in ["unsat\n", MODEL] {
        for exit_code in [1, 2, 127] {
            assert_indefinite(
                &format!("{stdout:?} with exit {exit_code}"),
                &reply(stdout, "", exit_code),
            );
        }
        let killed = FakeSolver::new(&format!("{REPLAY}\nkill -9 $$"), stdout.as_bytes(), b"");
        assert_indefinite(
            &format!("{stdout:?} then SIGKILL"),
            &killed.run(SCRIPT, &limits(65_536)),
        );
    }
}

#[test]
fn stderr_diagnostics_are_never_definitive() {
    for (stdout, exit_code) in [("unsat\n", 0), (MODEL, 0), (MODEL_UNAVAILABLE, 1)] {
        for stderr in [&b"solver error\n"[..], b"\n\nwarning", b"\xff"] {
            assert_indefinite(
                &format!("{stdout:?} with stderr {stderr:?}"),
                &reply_to(SCRIPT, stdout.as_bytes(), stderr, exit_code),
            );
        }
    }
}

#[test]
fn invalid_utf8_stdout_is_never_definitive() {
    for stdout in [
        &b"unsat\n\xff"[..],
        b"\xffunsat\n",
        b"sat\n(\n  (define-fun a\xff () Int 5)\n)\n",
    ] {
        assert_indefinite(&format!("{stdout:?}"), &reply_to(SCRIPT, stdout, b"", 0));
    }
}

#[test]
fn either_stream_over_its_limit_is_capacity_exceeded() {
    // 1 KiB fits in a pipe, so the process exits normally. 1 MiB does not.
    for size in [1024, 1024 * 1024] {
        let flood = vec![b'x'; size];
        let stderr = FakeSolver::new(REPLAY, b"unsat\n", &flood);
        assert_eq!(
            stderr.run(SCRIPT, &limits(256)),
            Verdict::CapacityExceeded,
            "{size} bytes of stderr"
        );
        let stdout = FakeSolver::new(REPLAY, &[&b"unsat\n"[..], &flood].concat(), b"");
        assert_eq!(
            stdout.run(SCRIPT, &limits(256)),
            Verdict::CapacityExceeded,
            "{size} bytes of stdout"
        );
    }
}

#[test]
fn the_output_limit_is_inclusive() {
    let fake = FakeSolver::new(REPLAY, b"unsat\n", b"");
    assert_eq!(fake.run(SCRIPT, &limits(6)), Verdict::Unsat);
    assert_eq!(fake.run(SCRIPT, &limits(5)), Verdict::CapacityExceeded);
}

#[test]
fn the_exact_model_unavailable_reply_confirms_unsat() {
    assert_eq!(reply(MODEL_UNAVAILABLE, "", 1), Verdict::Unsat);

    // The reported line follows the script rather than a fixed constant.
    let longer = format!("(set-option :timeout 5000)\n{SCRIPT}");
    let reported = MODEL_UNAVAILABLE.replace("line 4", "line 5");
    assert_eq!(
        reply_to(&longer, reported.as_bytes(), b"", 1),
        Verdict::Unsat
    );
}

#[test]
fn near_misses_of_the_model_unavailable_reply_are_rejected() {
    for exit_code in [0, 2] {
        assert_indefinite(
            &format!("exact reply with exit {exit_code}"),
            &reply(MODEL_UNAVAILABLE, "", exit_code),
        );
    }
    for stdout in [
        MODEL_UNAVAILABLE.replace("line 4", "line 3"),
        MODEL_UNAVAILABLE.replace("line 4", "line 5"),
        MODEL_UNAVAILABLE.replace("line 4", "line 04"),
        MODEL_UNAVAILABLE.replace("column 10", "column 11"),
        MODEL_UNAVAILABLE.replace("model is not available", "unknown constant x"),
        MODEL_UNAVAILABLE.replace("available", "available: canceled"),
        MODEL_UNAVAILABLE.replace("unsat", "sat"),
        MODEL_UNAVAILABLE.replace('\n', "\r\n"),
        MODEL_UNAVAILABLE.trim_end().to_owned(),
        MODEL_UNAVAILABLE.replace("unsat\n", ""),
        format!("\n{MODEL_UNAVAILABLE}"),
        format!("{MODEL_UNAVAILABLE}\n"),
        format!("{MODEL_UNAVAILABLE}{MODEL_UNAVAILABLE}"),
        format!("{MODEL_UNAVAILABLE}unsat\n"),
    ] {
        assert_indefinite(&format!("{stdout:?}"), &reply(&stdout, "", 1));
    }
}

#[test]
fn the_model_unavailable_reply_is_bound_to_the_script() {
    for script in [
        // No model request, so the error has no expected cause.
        "(set-logic QF_LIA)\n(assert false)\n(assert true)\n(check-sat)\n",
        // The request is on a line other than the reported one.
        "(assert false)\n(check-sat)\n(get-model)\n",
        "(set-logic QF_LIA)\n(assert true)\n(assert false)\n(check-sat)\n(get-model)\n",
        // The request is on line 4 but the script does not end with the pair.
        "(set-logic QF_LIA)\n(assert false)\n(check-sat)\n(get-model)\n(exit)\n",
        "(assert false)\n(check-sat)\n(assert true)\n(get-model)\n",
        "(assert false)\n(check-sat)\n\n(get-model)\n",
        "(set-logic QF_LIA)\n(assert false)\n(check-sat)\n(get-model)",
        "(set-logic QF_LIA)\n(assert false)\n(check-sat)\n (get-model)\n",
    ] {
        assert_indefinite(
            &format!("script {script:?}"),
            &reply_to(script, MODEL_UNAVAILABLE.as_bytes(), b"", 1),
        );
    }
}

#[test]
fn unknown_and_timeout_replies_keep_their_verdicts() {
    for exit_code in [0, 1] {
        assert_eq!(reply("unknown\n", "", exit_code), Verdict::Unknown);
        assert_eq!(reply("timeout\n", "", exit_code), Verdict::Timeout);
    }
}

#[test]
fn a_hung_solver_times_out_even_after_answering() {
    let fake = FakeSolver::new(&format!("{REPLAY}\nexec /bin/sleep 30"), b"unsat\n", b"");
    let limits = RunLimits {
        timeout: Duration::from_secs(2),
        max_output_bytes: 65_536,
    };
    assert_eq!(fake.run(SCRIPT, &limits), Verdict::Timeout);
}
