//! Real job containment: this test binary runs itself as worker and descendant.
use super::*;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE};

const MODE: &str = "SPX_TEST_JOB_MODE";
const PID: &str = "SPX_TEST_JOB_PID";
const FIXTURE: [&str; 3] = [
    "--exact",
    "supervised_command::job::tests::fixture",
    "--nocapture",
];
const SHUTDOWN: Duration = Duration::from_secs(5);

/// Inert in an ordinary test run, where no mode is set.
#[test]
fn fixture() {
    let Ok(mode) = std::env::var(MODE) else {
        return;
    };
    match mode.as_str() {
        "echo" => {
            println!("job-stdout");
            eprintln!("job-stderr");
        }
        "flood" => println!("{}", "x".repeat(64 * 1024)),
        "sleep" => std::thread::sleep(Duration::from_secs(120)),
        // The child inherits the worker's pipes, as any Windows child does.
        "stall" | "orphan" => {
            let child = Command::new(std::env::current_exe().unwrap())
                .args(FIXTURE)
                .env(MODE, "sleep")
                .stdin(Stdio::null())
                .spawn()
                .unwrap();
            std::fs::write(std::env::var_os(PID).unwrap(), child.id().to_string()).unwrap();
            if mode == "stall" {
                std::thread::sleep(Duration::from_secs(120));
            }
        }
        other => panic!("unknown mode {other}"),
    }
}

fn run(
    mode: &str,
    pid: &Path,
    allowed: Duration,
    limit: u64,
) -> Result<(ExitStatus, [Vec<u8>; 2]), SupervisedCommandFailure> {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command.env_clear().args(FIXTURE).env(MODE, mode);
    command.env(PID, pid);
    command.env("SystemRoot", std::env::var_os("SystemRoot").unwrap());
    run_supervised_command(&command, Instant::now() + allowed, limit, SHUTDOWN)
}

fn pid_file(name: &str) -> PathBuf {
    let file = format!("semaprax-job-{}-{name}.pid", std::process::id());
    std::env::temp_dir().join(file)
}

fn running(pid: u32) -> bool {
    // SAFETY: requests only the right to wait; null means no such process.
    let raw = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) };
    if raw.is_null() {
        return false;
    }
    // SAFETY: a fresh, exclusively owned handle, observed without blocking.
    unsafe {
        let handle = OwnedHandle::from_raw_handle(raw);
        WaitForSingleObject(handle.as_raw_handle(), 0) == WAIT_TIMEOUT
    }
}

#[test]
fn a_completed_worker_settles_with_both_streams() {
    let allowed = Duration::from_secs(30);
    let (status, [stdout, stderr]) = run("echo", Path::new("unused"), allowed, 65_536).unwrap();
    assert_eq!(status.code(), Some(0));
    let text = |bytes| String::from_utf8(bytes).unwrap();
    assert!(text(stdout).contains("job-stdout"));
    assert!(text(stderr).contains("job-stderr"));
}

#[test]
fn excess_output_fails_and_settles() {
    let failure = run("flood", Path::new("unused"), Duration::from_secs(30), 1024).unwrap_err();
    assert_ne!(failure.error.kind(), io::ErrorKind::TimedOut);
    assert!(failure.settled);
}

#[test]
fn an_expired_allowance_creates_no_process() {
    let failure = run("echo", Path::new("unused"), Duration::ZERO, 1024).unwrap_err();
    assert_eq!(failure.error.kind(), io::ErrorKind::TimedOut);
    assert!(failure.settled);
}

/// `orphan` exits with status 0 at once. Its descendant still holds the pipes,
/// so there is no result, and the job reaches the descendant without its parent.
#[test]
fn the_deadline_ends_a_descendant_of_a_live_or_exited_worker() {
    for mode in ["stall", "orphan"] {
        let file = pid_file(mode);
        let failure = run(mode, &file, Duration::from_secs(8), 65_536).unwrap_err();
        assert_eq!(failure.error.kind(), io::ErrorKind::TimedOut, "{mode}");
        assert!(failure.settled, "{mode}");
        let pid = std::fs::read_to_string(&file).expect("the descendant was started");
        std::fs::remove_file(&file).unwrap();
        assert!(!running(pid.parse().unwrap()), "{mode}");
    }
}
