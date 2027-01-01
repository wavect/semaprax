//! Opt-in, bounded host execution of authenticated Project test roots.
use super::*;
use std::io::Read;
use std::process::{Child, ExitStatus, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

use cli::execution::NativeTestLimits;

#[path = "native_test/timing.rs"]
mod timing;

struct CaseResult {
    stable_id: String,
    name: String,
    is_main: bool,
    result_is_exit_status: bool,
    status: Option<ExitStatus>,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
    failure: Option<String>,
    timing: Option<timing::Timing>,
}

impl CaseResult {
    fn value(&self) -> Option<i64> {
        // A successful child status may precede a reader/output refusal. Host
        // settlement must complete before publishing either result carrier.
        if self.failure.is_some() {
            return None;
        }
        if self.result_is_exit_status {
            return self
                .status
                .as_ref()
                .and_then(ExitStatus::code)
                .map(i64::from);
        }
        if !self.status.as_ref().is_some_and(ExitStatus::success) {
            return None;
        }
        let text = std::str::from_utf8(&self.stdout).ok()?;
        let digits = text.strip_suffix('\n')?;
        if digits.is_empty() || digits.starts_with('+') || digits.trim() != digits {
            return None;
        }
        let value: i64 = digits.parse().ok()?;
        (value.to_string() == digits).then_some(value)
    }

    fn passed(&self) -> bool {
        self.failure.is_none() && self.value() == Some(0)
    }

    fn outcome(&self) -> String {
        if let Some(failure) = &self.failure {
            return failure.clone();
        }
        if let Some(status) = &self.status {
            if !status.success() && !self.result_is_exit_status {
                return format!(
                    "native process exited with {}",
                    status
                        .code()
                        .map_or_else(|| "a signal".to_owned(), |code| format!("code {code}"))
                );
            }
        }
        match self.value() {
            Some(value) => format!("returned {value}"),
            None => "native result was not a canonical i64 line".to_owned(),
        }
    }
}

fn host_error(message: impl Into<String>) -> Vec<Diagnostic> {
    vec![Diagnostic::io("SPX-I101", message)]
}

pub(super) fn execute(
    manifest: &Path,
    options: &cli::execution::ExecutionOptions,
) -> Result<(), u8> {
    let limits = options
        .native_test
        .expect("the caller selected native tests");
    let json = options.json;
    let mut declared = Vec::new();
    let cases = project::with_authenticated_project(manifest, |snapshot| {
        if snapshot.declares_laws()? {
            eprintln!("note: the laws of this Project are sampled only without --target");
        }
        if !limits.collection_record_pure {
            // Wasm has no other way to run a test: it imports no host input.
            let tests = if limits.wasm {
                Some(snapshot.tests_on_declared_answers()?)
            } else {
                snapshot.declared_tests()?
            };
            if let Some(tests) = tests {
                declared = declared_tests::run(
                    snapshot.test_program(),
                    None,
                    tests,
                    None,
                    Some(limits),
                    snapshot.root(),
                    |_| String::new(),
                )?;
                return Ok(None);
            }
        }
        let profile = if limits.collection_record_pure {
            project::ProjectNativeTestProfile::CollectionRecordPureV1
        } else {
            project::ProjectNativeTestProfile::SourceCommandV1
        };
        let roots = snapshot.native_test_roots_with_profile(profile)?;
        let project_root = snapshot.root().to_path_buf();
        let mut cases = Vec::with_capacity(roots.len());
        for root in roots {
            let leaf = format!("test{}", std::env::consts::EXE_SUFFIX);
            let mut scratch = native_scratch::Scratch::create(&leaf, None).map_err(|error| {
                host_error(format!("cannot create native test scratch: {error}"))
            })?;
            let result = (|| {
                snapshot.build_native_test_with_profile(
                    root.stable_id(),
                    scratch.path(),
                    profile,
                )?;
                scratch.seal().map_err(|error| {
                    host_error(format!("cannot seal native test executable: {error}"))
                })?;
                Ok::<_, Vec<Diagnostic>>(run_case(scratch.path(), &project_root, limits))
            })();
            // Cleanup is required even after a compile, spawn, timeout, or
            // result-format failure. A changed scratch identity fails closed.
            let cleanup = scratch.discard();
            if let Err(error) = cleanup {
                return Err(host_error(format!(
                    "cannot remove native test scratch: {error}"
                )));
            }
            let mut execution = result?;
            execution.stable_id = root.stable_id().to_owned();
            execution.name = root.name().to_owned();
            execution.is_main = root.is_main();
            execution.result_is_exit_status = root.result_is_exit_status();
            cases.push(execution);
        }
        Ok(Some(cases))
    })
    .map_err(|errors| cli::manifest_hint::hint_missing_manifest(errors, manifest));
    let cases = match cases {
        Ok(cases) => cases,
        Err(errors) if project_program::may_join(&errors) => {
            return project_program::test_after_refusal(manifest, errors, options)
        }
        Err(errors) => return Err(report(&errors, json)),
    };
    let Some(cases) = cases else {
        return declared_tests::publish(&declared, &[], options);
    };
    let failed = cases.iter().filter(|case| !case.passed()).count();
    if json {
        let results: Vec<_> = cases
            .iter()
            .map(|case| {
                let mut result = serde_json::json!({
                    "stable_id": case.stable_id,
                    "name": case.name,
                    "role": if case.is_main { "main" } else { "case" },
                    "passed": case.passed(),
                    "result": case.value(),
                    "exit_code": case.status.as_ref().and_then(ExitStatus::code),
                    "outcome": case.outcome(),
                    "stdout": String::from_utf8_lossy(&case.stdout),
                    "stderr": String::from_utf8_lossy(&case.stderr),
                });
                if let Some(timing) = &case.timing {
                    result["diagnostic_timings"] = timing.json(limits.timeout_ms);
                }
                result
            })
            .collect();
        println!(
            "{}",
            serde_json::json!({"schema": if limits.collection_record_pure { "semaprax.native-test.collection-record-pure.v1" } else { "semaprax.native-test.v1" }, "target": if limits.collection_record_pure { "native-collection-record-pure.v1" } else { "native" }, "passed": failed == 0, "cases": results})
        );
    } else if failed == 0 {
        println!(
            "project native tests passed ({} named cases)",
            cases.iter().filter(|case| !case.is_main).count()
        );
    } else {
        for case in cases.iter().filter(|case| !case.passed()) {
            eprintln!("failed {}: {}", case.stable_id, case.outcome());
            if !case.stderr.is_empty() {
                eprintln!("stderr: {}", String::from_utf8_lossy(&case.stderr));
            }
        }
        eprintln!(
            "project native tests failed: {failed} of {} roots",
            cases.len()
        );
    }
    if failed == 0 {
        Ok(())
    } else {
        Err(1)
    }
}

fn read_bounded<R: Read>(
    mut reader: R,
    max: usize,
    total: &AtomicUsize,
    overflow: &mpsc::Sender<()>,
) -> std::io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        let remaining = max.saturating_add(1).saturating_sub(bytes.len());
        if remaining == 0 {
            return Ok(bytes);
        }
        let take = remaining.min(chunk.len());
        let count = reader.read(&mut chunk[..take])?;
        if count == 0 {
            return Ok(bytes);
        }
        bytes.extend_from_slice(&chunk[..count]);
        if total
            .fetch_add(count, Ordering::Relaxed)
            .saturating_add(count)
            > max
        {
            let _ = overflow.send(());
            return Ok(bytes);
        }
    }
}

fn stop(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

/// Run a program that prints a report. The text says how the process ended.
pub(super) fn run_report(
    command: Command,
    stdin: Stdio,
    directory: &Path,
    limits: NativeTestLimits,
) -> (Vec<u8>, String) {
    let case = run_command(command, stdin, directory, limits);
    let stderr = String::from_utf8_lossy(&case.stderr);
    let ending = match (&case.failure, &case.status) {
        (Some(failure), _) => failure.clone(),
        (None, _) if !stderr.trim().is_empty() => stderr.trim().to_owned(),
        (None, Some(status)) => status.to_string(),
        (None, None) => "no exit status".to_owned(),
    };
    // A refused or interrupted run has no complete report.
    let report = if case.failure.is_some() {
        Vec::new()
    } else {
        case.stdout
    };
    (report, ending)
}

fn run_case(executable: &Path, cwd: &Path, limits: NativeTestLimits) -> CaseResult {
    run_command(
        native_child::command(executable, &[]),
        Stdio::null(),
        cwd,
        limits,
    )
}

fn run_command(
    mut command: Command,
    stdin: Stdio,
    cwd: &Path,
    limits: NativeTestLimits,
) -> CaseResult {
    let timing = limits.diagnostic_timing.then(timing::Timing::new);
    let mut case = CaseResult {
        stable_id: String::new(),
        name: String::new(),
        is_main: false,
        result_is_exit_status: false,
        status: None,
        stdout: Vec::new(),
        stderr: Vec::new(),
        failure: None,
        timing,
    };
    let mut child = match command
        .current_dir(cwd)
        .stdin(stdin)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(child) => child,
        Err(error) => {
            if let Some(timing) = &mut case.timing {
                timing.spawn_return = Some(timing.elapsed());
                timing.terminal("spawn_error");
                timing.complete = Some(timing.elapsed());
            }
            case.failure = Some(format!("cannot start native test: {error}"));
            return case;
        }
    };
    if let Some(timing) = &mut case.timing {
        timing.spawn_return = Some(timing.elapsed());
    }
    let stdout = child.stdout.take().expect("piped stdout");
    let stderr = child.stderr.take().expect("piped stderr");
    let limit = limits.max_output_bytes;
    let total = Arc::new(AtomicUsize::new(0));
    let (overflow_tx, overflow_rx) = mpsc::channel();
    let stdout_total = Arc::clone(&total);
    let stdout_overflow = overflow_tx.clone();
    let stdout_reader =
        std::thread::spawn(move || read_bounded(stdout, limit, &stdout_total, &stdout_overflow));
    let stderr_reader =
        std::thread::spawn(move || read_bounded(stderr, limit, &total, &overflow_tx));
    let started = Instant::now();
    if let Some(timing) = &mut case.timing {
        timing.deadline_started(started);
    }
    let timeout = Duration::from_millis(limits.timeout_ms);
    loop {
        if overflow_rx.try_recv().is_ok() {
            if let Some(timing) = &mut case.timing {
                timing.terminal("output_refusal");
            }
            case.failure = Some(format!("native test exceeded {limit} output bytes"));
            stop(&mut child);
            break;
        }
        if let Some(timing) = &mut case.timing {
            if timing.first_wait.is_none() {
                timing.first_wait = Some(timing.elapsed());
            }
        }
        let observation = child.try_wait();
        if let Some(timing) = &mut case.timing {
            timing.wait_observed(matches!(&observation, Ok(None)));
        }
        match observation {
            Ok(Some(status)) => {
                if let Some(timing) = &mut case.timing {
                    timing.terminal("exit");
                }
                case.status = Some(status);
                break;
            }
            Ok(None) if started.elapsed() < timeout => std::thread::sleep(Duration::from_millis(5)),
            Ok(None) => {
                if let Some(timing) = &mut case.timing {
                    timing.terminal("deadline");
                }
                case.failure = Some(format!("native test exceeded {} ms", limits.timeout_ms));
                stop(&mut child);
                break;
            }
            Err(error) => {
                if let Some(timing) = &mut case.timing {
                    timing.terminal("wait_error");
                }
                case.failure = Some(format!("cannot wait for native test: {error}"));
                stop(&mut child);
                break;
            }
        }
    }
    match stdout_reader.join() {
        Ok(Ok(bytes)) => case.stdout = bytes,
        _ => {
            case.failure
                .get_or_insert_with(|| "cannot read native test stdout".to_owned());
        }
    }
    if let Some(timing) = &mut case.timing {
        timing.stdout_settled = Some(timing.elapsed());
    }
    match stderr_reader.join() {
        Ok(Ok(bytes)) => case.stderr = bytes,
        _ => {
            case.failure
                .get_or_insert_with(|| "cannot read native test stderr".to_owned());
        }
    }
    if let Some(timing) = &mut case.timing {
        timing.stderr_settled = Some(timing.elapsed());
    }
    if case.stdout.len().saturating_add(case.stderr.len()) > limit {
        case.failure
            .get_or_insert_with(|| format!("native test exceeded {limit} output bytes"));
    }
    if let Some(timing) = &mut case.timing {
        timing.complete = Some(timing.elapsed());
    }
    case
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_reader_never_accumulates_unbounded_output() {
        let total = AtomicUsize::new(0);
        let (overflow, detected) = mpsc::channel();
        let output = read_bounded(&b"abcdefgh"[..], 3, &total, &overflow).unwrap();
        assert_eq!(output, b"abcd");
        assert!(detected.try_recv().is_ok());
    }

    #[test]
    fn native_pure_result_requires_one_canonical_integer_line() {
        let mut case = CaseResult {
            stable_id: "case".to_owned(),
            name: "case".to_owned(),
            is_main: false,
            result_is_exit_status: false,
            status: Some(success_status()),
            stdout: b"0\n".to_vec(),
            stderr: Vec::new(),
            failure: None,
            timing: None,
        };
        assert!(case.passed());
        case.stdout = b"0\n1\n".to_vec();
        assert!(!case.passed());
        case.stdout = b"00\n".to_vec();
        assert!(!case.passed());
        case.stdout = b"-0\n".to_vec();
        assert!(!case.passed());
        case.stdout = b"-9223372036854775808\n".to_vec();
        assert_eq!(case.value(), Some(i64::MIN));
        case.stdout = b"256\n".to_vec();
        assert_eq!(case.value(), Some(256));
        assert!(!case.passed());
        case.stdout = b"0\n".to_vec();
        case.failure = Some("output limit".to_owned());
        assert!(!case.passed());
    }

    #[test]
    fn host_refusal_discards_result_after_successful_child_exit() {
        for result_is_exit_status in [false, true] {
            let mut case = CaseResult {
                stable_id: "case".to_owned(),
                name: "case".to_owned(),
                is_main: false,
                result_is_exit_status,
                status: Some(success_status()),
                stdout: b"0\n".to_vec(),
                stderr: Vec::new(),
                failure: None,
                timing: None,
            };
            assert_eq!(case.value(), Some(0));
            for failure in [
                "native test exceeded 12 output bytes",
                "native test exceeded 100 ms",
                "cannot read native test stderr",
            ] {
                // Covers the race where try_wait observes success before the
                // output readers finish and independently refuse the envelope.
                case.failure = Some(failure.to_owned());
                assert_eq!(case.value(), None);
                assert!(!case.passed());
                assert_eq!(case.outcome(), failure);
                assert_eq!(case.status.as_ref().and_then(ExitStatus::code), Some(0));
                assert_eq!(case.stdout, b"0\n");
            }
        }
    }

    fn success_status() -> ExitStatus {
        #[cfg(unix)]
        {
            use std::os::unix::process::ExitStatusExt;
            ExitStatus::from_raw(0)
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::ExitStatusExt;
            ExitStatus::from_raw(0)
        }
    }
}
