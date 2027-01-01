//! Supervise exactly one ordinary policy invocation. The parent never reads
//! the source, policy or stdin, and performs no second interpretation.
#[cfg(unix)]
use super::super::super::native_scratch::Inventory;
use super::{cli, refuse, CommandPolicy, ExecutionInput, ExecutionOptions, SupervisedCommandHook};
#[cfg(unix)]
use std::io::Read;
use std::io::{self, Write};
#[cfg(unix)]
use std::os::unix::process::CommandExt;
#[cfg(unix)]
use std::process::{Child, Stdio};
use std::process::{Command, ExitStatus};
#[cfg(unix)]
use std::sync::atomic::{AtomicUsize, Ordering};
#[cfg(unix)]
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

#[cfg(unix)]
const ENVIRONMENT: &[&str] = &["PATH", "TMPDIR"];
/// Windows needs its system directory to start a process.
#[cfg(windows)]
const ENVIRONMENT: &[&str] = &["PATH", "SystemRoot", "TEMP", "TMP"];
/// How a native run's Clang finds the Microsoft linker, headers and libraries.
#[cfg(windows)]
const NATIVE_ENVIRONMENT: &[&str] = &[
    "INCLUDE",
    "LIB",
    "ProgramData",
    "ProgramFiles",
    "ProgramFiles(x86)",
    "UCRTVersion",
    "UniversalCRTSdkDir",
    "VCINSTALLDIR",
    "VCToolsInstallDir",
    "WindowsSdkDir",
    "WindowsSDKVersion",
];

// Language streams have a separate, smaller publication budget. Allow room
// for escaped diagnostic text or a receipt, with a hard cap on each pipe.
const LIMIT: u64 = 256 * 1024;
const SHUTDOWN: Duration = Duration::from_millis(250);

#[derive(Debug)]
struct Unconfirmed;
impl std::fmt::Display for Unconfirmed {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.write_str("worker termination unconfirmed")
    }
}
impl std::error::Error for Unconfirmed {}

#[cfg(unix)]
fn expired() -> io::Error {
    io::ErrorKind::TimedOut.into()
}

/// The private temporary root of a native worker. The Unix ledger needs device
/// and inode identities, so here nothing below the root is attributed: only a
/// root that the worker itself emptied is removed.
#[cfg(windows)]
struct Inventory(super::super::super::native_scratch::Scratch);
#[cfg(windows)]
impl Inventory {
    fn create() -> io::Result<Self> {
        super::super::super::native_scratch::Scratch::create("unused", None).map(Self)
    }

    fn attach(&self, command: &mut Command) {
        let root = self.0.path().parent().expect("scratch leaf has a parent");
        // The linker does not accept every verbatim path as its temporary
        // directory. An ordinary drive path names the same object.
        let plain = root
            .to_str()
            .and_then(|path| path.strip_prefix(r"\\?\"))
            .filter(|path| path.as_bytes().get(1) == Some(&b':'));
        let root = plain.map_or(root, std::path::Path::new);
        command.env("TEMP", root).env("TMP", root);
    }

    fn settle(self, _reclaim: Option<Instant>) -> io::Result<()> {
        self.0.remove_empty()
    }
}

#[cfg(unix)]
fn collect(
    child: &mut Child,
    end: Instant,
    closed: Arc<AtomicUsize>,
) -> io::Result<(ExitStatus, [Vec<u8>; 2])> {
    let (send, receive) = mpsc::sync_channel(2);
    let pipes: [Box<dyn Read + Send>; 2] = [
        Box::new(child.stdout.take().expect("piped policy stdout")),
        Box::new(child.stderr.take().expect("piped policy stderr")),
    ];
    for (index, pipe) in pipes.into_iter().enumerate() {
        let reply = send.clone();
        let closed = Arc::clone(&closed);
        std::thread::Builder::new().spawn(move || {
            let mut data = Vec::new();
            let read = pipe.take(LIMIT + 1).read_to_end(&mut data);
            closed.fetch_add(1, Ordering::Release);
            let _ = reply.send((index, read, data));
        })?;
    }
    drop(send);
    let mut streams = [Vec::new(), Vec::new()];
    // Keep the leader unreaped while a descendant might hold a pipe open.
    // Its process group ID must not be recycled before a timeout kill.
    for _ in 0..2 {
        let left = end
            .checked_duration_since(Instant::now())
            .ok_or_else(expired)?;
        let (index, read, data) = receive.recv_timeout(left).map_err(|error| match error {
            mpsc::RecvTimeoutError::Timeout => expired(),
            mpsc::RecvTimeoutError::Disconnected => io::Error::other("policy pipe closed"),
        })?;
        if read? as u64 > LIMIT {
            return Err(io::Error::other("policy pipe limit"));
        }
        streams[index] = data;
    }
    while Instant::now() < end {
        if let Some(status) = child.try_wait()? {
            // No fallible paths after reaping. An abnormal exit never
            // publishes the child's partial bytes.
            return Ok((status, streams));
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    Err(expired())
}

/// The same invocation without its deadline, for both kinds of supervisor.
fn worker(
    options: &ExecutionOptions,
    policy: &CommandPolicy,
    scratch: Option<&Inventory>,
) -> io::Result<Command> {
    let ExecutionInput::Source(source) = &options.input else {
        return Err(io::ErrorKind::InvalidInput.into());
    };
    // Forward parsed operands only. In particular a trailing program
    // argument named --deadline-ms cannot select another supervisor.
    let mut command = Command::new(std::env::current_exe()?);
    command.env_clear();
    let forward = |command: &mut Command, keys: &[&str]| {
        for key in keys {
            if let Some(value) = std::env::var_os(key) {
                command.env(key, value);
            }
        }
    };
    forward(&mut command, ENVIRONMENT);
    #[cfg(windows)]
    if options.native {
        forward(&mut command, NATIVE_ENVIRONMENT);
    }
    if let Some(inventory) = scratch {
        inventory.attach(&mut command);
    }
    command
        .arg("run")
        .arg(source)
        .arg("--caps")
        .arg(&policy.caps)
        .arg("--policy")
        .arg(&policy.path);
    if options.json {
        command.arg("--json");
    }
    if options.native {
        command.arg("--native");
    }
    if policy.wasm {
        command.arg("--wasm");
    }
    if let Some(steps) = options.max_steps {
        command.arg("--max-steps").arg(steps.to_string());
    }
    if !options.arguments.is_empty() {
        command.arg("--").args(&options.arguments);
    }
    Ok(command)
}

/// The host's job holds the worker and every descendant from creation, and no
/// member can leave it. `reclaim` has no use without an artifact ledger.
#[cfg(windows)]
fn supervise(
    options: &ExecutionOptions,
    policy: &CommandPolicy,
    end: Instant,
    scratch: Option<&Inventory>,
    supervisor: Option<SupervisedCommandHook>,
    _reclaim: &mut Option<Instant>,
) -> io::Result<(ExitStatus, [Vec<u8>; 2])> {
    let supervisor = supervisor.ok_or(io::ErrorKind::Unsupported)?;
    let command = worker(options, policy, scratch)?;
    supervisor(&command, end, LIMIT, SHUTDOWN).map_err(|(error, settled)| {
        if settled {
            error
        } else {
            io::Error::new(error.kind(), Unconfirmed)
        }
    })
}

/// `reclaim` is set only after a cancelled worker is reaped, both of its pipes
/// are closed and no member of its process group remains. It then holds the end
/// of the one shutdown allowance, which scratch cleanup shares.
///
/// Trust boundary: the compiler, the program and their descendants must stay in
/// this group. A descendant that leaves it is neither seen nor contained.
#[cfg(unix)]
fn supervise(
    options: &ExecutionOptions,
    policy: &CommandPolicy,
    end: Instant,
    scratch: Option<&Inventory>,
    _supervisor: Option<SupervisedCommandHook>,
    reclaim: &mut Option<Instant>,
) -> io::Result<(ExitStatus, [Vec<u8>; 2])> {
    let mut command = worker(options, policy, scratch)?;
    if Instant::now() >= end {
        return Err(expired());
    }
    let mut child = command
        .process_group(0)
        .stdin(Stdio::inherit())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let closed = Arc::new(AtomicUsize::new(0));
    match collect(&mut child, end, Arc::clone(&closed)) {
        Ok(result) => Ok(result),
        Err(error) => {
            // Signal once while the leader is still unreaped, preventing a
            // recycled process-group identity from receiving a later signal.
            use rustix::process::{kill_process_group, test_kill_process_group, Pid, Signal};
            let stop = Instant::now() + SHUTDOWN;
            let group = Pid::from_child(&child);
            if kill_process_group(group, Signal::KILL).is_err() {
                let _ = child.kill();
            }
            if shutdown_until(
                stop,
                || child.try_wait().map(|s| s.is_some()),
                || closed.load(Ordering::Acquire) == 2,
            ) {
                // The worker alone holds these pipes, so their closure says
                // nothing about its compiler or program. This probe sends no
                // signal; only an absent group permits reclaiming scratch.
                *reclaim = shutdown_until(
                    stop,
                    || Ok(true),
                    || test_kill_process_group(group) == Err(rustix::io::Errno::SRCH),
                )
                .then_some(stop);
                Err(error)
            } else {
                Err(io::Error::new(error.kind(), Unconfirmed))
            }
        }
    }
}

#[cfg(unix)]
fn shutdown_until(
    end: Instant,
    mut reaped: impl FnMut() -> io::Result<bool>,
    mut pipes_closed: impl FnMut() -> bool,
) -> bool {
    let mut exited = false;
    loop {
        if !exited {
            match reaped() {
                Ok(done) => exited = done,
                Err(_) => return false,
            }
        }
        if exited && pipes_closed() {
            return true;
        }
        if Instant::now() >= end {
            return false;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

pub(super) fn run(
    options: &ExecutionOptions,
    policy: &CommandPolicy,
    ms: u64,
    supervisor: Option<SupervisedCommandHook>,
) -> Result<(), u8> {
    #[cfg(windows)]
    if supervisor.is_none() {
        return Err(refuse(
            "command deadlines on Windows require the semaprax-full toolchain CLI",
        ));
    }
    cli::help::mark_program_exit_status();
    let end = Instant::now() + Duration::from_millis(ms);
    // The parent retains the root and ledger identities. The worker records
    // the inner scratch it creates there under a key for this run only.
    let scratch = if options.native {
        Some(Inventory::create().map_err(|_| refuse("cannot create private policy scratch"))?)
    } else {
        None
    };
    let mut reclaim = None;
    let result = supervise(
        options,
        policy,
        end,
        scratch.as_ref(),
        supervisor,
        &mut reclaim,
    );
    let unconfirmed =
        matches!(&result, Err(e) if e.get_ref().is_some_and(|inner| inner.is::<Unconfirmed>()));
    let retained = match scratch {
        Some(owner) if !unconfirmed => owner.settle(reclaim).is_err(),
        Some(_) => true,
        None => false,
    };
    if matches!(&result, Err(e) if e.kind() == io::ErrorKind::TimedOut) {
        if options.json {
            let mut receipt = serde_json::json!({
                "schema": "semaprax.command-deadline.v1",
                "status": "deadline_exceeded",
                "deadline_ms": ms,
            });
            if unconfirmed {
                receipt["termination"] = "unconfirmed".into();
            }
            if retained {
                receipt["scratch"] = "retained_unconfirmed".into();
            }
            writeln!(io::stdout().lock(), "{receipt}").map_err(|_| 2u8)?;
        } else {
            eprintln!("command policy deadline exceeded");
            if unconfirmed {
                eprintln!("worker termination unconfirmed; preserve private scratch");
            } else if retained {
                eprintln!("private scratch retained; ownership unconfirmed");
            }
        }
        return Err(2);
    }
    if unconfirmed {
        return Err(refuse(
            "supervised command failed; worker termination unconfirmed; preserve private scratch",
        ));
    }
    if retained {
        eprintln!("private scratch retained; ownership unconfirmed");
    }
    let Ok((status, [stdout, stderr])) = result else {
        return Err(refuse("supervised command failed"));
    };
    let Some(code @ 0..=2) = status.code() else {
        return Err(refuse("supervised command exited abnormally"));
    };
    io::stderr().lock().write_all(&stderr).map_err(|_| 2u8)?;
    io::stdout().lock().write_all(&stdout).map_err(|_| 2u8)?;
    if code == 0 {
        Ok(())
    } else {
        Err(code as u8)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_roots_remove_only_empty_owned_directories() {
        let first =
            super::super::super::super::native_scratch::Scratch::create("unused", None).unwrap();
        let second =
            super::super::super::super::native_scratch::Scratch::create("unused", None).unwrap();
        let a = first.path().parent().unwrap().to_owned();
        let b = second.path().parent().unwrap().to_owned();
        assert_ne!(a, b);
        std::fs::write(a.join("foreign"), b"preserve").unwrap();
        assert!(first.remove_empty().is_err());
        assert_eq!(std::fs::read(a.join("foreign")).unwrap(), b"preserve");
        second.remove_empty().unwrap();
        assert!(!b.exists());
        std::fs::remove_file(a.join("foreign")).unwrap();
        std::fs::remove_dir(a).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn shutdown_waits_for_both_and_bounds_unconfirmed_reaping() {
        let mut polls = 0;
        assert!(shutdown_until(
            Instant::now() + Duration::from_secs(1),
            || {
                polls += 1;
                Ok(polls >= 3)
            },
            || true
        ));
        let start = Instant::now();
        assert!(!shutdown_until(
            start + Duration::from_millis(5),
            || Ok(false),
            || true
        ));
        assert!(!shutdown_until(Instant::now(), || Ok(true), || false));
        assert!(!shutdown_until(
            Instant::now() + Duration::from_secs(1),
            || Err(io::ErrorKind::Other.into()),
            || true
        ));
    }
}
