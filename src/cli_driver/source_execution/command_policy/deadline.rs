//! Supervise exactly one ordinary policy invocation. The parent never reads
//! the source, policy or stdin, and performs no second interpretation.
use super::{cli, refuse, CommandPolicy, ExecutionInput, ExecutionOptions};
use std::io::{self, Read, Write};
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

// Language streams have a separate, smaller publication budget. Allow room
// for escaped diagnostic text or a receipt, with a hard cap on each pipe.
const LIMIT: u64 = 256 * 1024;

fn expired() -> io::Error {
    io::ErrorKind::TimedOut.into()
}

fn collect(child: &mut Child, end: Instant) -> io::Result<(ExitStatus, [Vec<u8>; 2])> {
    let (send, receive) = mpsc::sync_channel(2);
    let pipes: [Box<dyn Read + Send>; 2] = [
        Box::new(child.stdout.take().expect("piped policy stdout")),
        Box::new(child.stderr.take().expect("piped policy stderr")),
    ];
    for (index, pipe) in pipes.into_iter().enumerate() {
        let reply = send.clone();
        std::thread::Builder::new().spawn(move || {
            let mut data = Vec::new();
            let read = pipe.take(LIMIT + 1).read_to_end(&mut data);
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

fn supervise(
    options: &ExecutionOptions,
    policy: &CommandPolicy,
    end: Instant,
) -> io::Result<(ExitStatus, [Vec<u8>; 2])> {
    let ExecutionInput::Source(source) = &options.input else {
        return Err(io::ErrorKind::InvalidInput.into());
    };
    // Forward parsed operands only. In particular a trailing program
    // argument named --deadline-ms cannot select another supervisor.
    let mut command = Command::new(std::env::current_exe()?);
    command.env_clear();
    for key in ["PATH", "TMPDIR"] {
        if let Some(value) = std::env::var_os(key) {
            command.env(key, value);
        }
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
    if Instant::now() >= end {
        return Err(expired());
    }
    let mut child = command
        .process_group(0)
        .stdin(Stdio::inherit())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    collect(&mut child, end).inspect_err(|_| {
        use rustix::process::{kill_process_group, Pid, Signal};
        let _ = kill_process_group(Pid::from_child(&child), Signal::KILL);
        let _ = child.kill();
        let _ = child.wait();
    })
}

pub(super) fn run(options: &ExecutionOptions, policy: &CommandPolicy, ms: u64) -> Result<(), u8> {
    cli::help::mark_program_exit_status();
    let end = Instant::now() + Duration::from_millis(ms);
    let result = supervise(options, policy, end);
    if Instant::now() >= end || matches!(&result, Err(e) if e.kind() == io::ErrorKind::TimedOut) {
        if options.json {
            let receipt = serde_json::json!({
                "schema": "semaprax.command-deadline.v1",
                "status": "deadline_exceeded",
                "deadline_ms": ms,
            });
            writeln!(io::stdout().lock(), "{receipt}").map_err(|_| 2u8)?;
        } else {
            eprintln!("command policy deadline exceeded");
        }
        return Err(2);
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
