//! The macOS pseudo-terminal adapter, in safe Rust.
//!
//! The child leads a process group but not a session: safe Rust has no hook
//! for `setsid` between fork and exec. The new terminal is therefore not its
//! controlling terminal, and the host delivers `SIGWINCH` itself.

use super::*;
use crate::process_provider::registered::canonical_environment;
use rustix::fs::{fcntl_getfl, fcntl_setfl, open, Mode, OFlags};
use rustix::io::Errno;
use rustix::process::{
    kill_process_group, test_kill_process_group, waitid, Pid, Signal, WaitId, WaitIdOptions,
};
use rustix::pty::{grantpt, ptsname, unlockpt};
use rustix::termios::{tcgetattr, tcsetwinsize, Winsize};
use std::ffi::{OsStr, OsString};
use std::os::fd::OwnedFd;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const SHUTDOWN: Duration = Duration::from_secs(1);
const POLL: Duration = Duration::from_millis(1);
const CHUNK: usize = 4096;
// After an unconfirmed settlement this process must not launch another
// terminal child. There is no safe reusable group handle on this platform.
static SETTLEMENT_UNCONFIRMED: AtomicBool = AtomicBool::new(false);
/// Darwin sets `PENDIN` itself when a program returns to canonical mode.
const PENDIN: u64 = 0x2000_0000;

/// Authority to run one program on a new terminal.
pub struct TerminalGrant {
    tool: u64,
    program: PathBuf,
    cwd: PathBuf,
    environment: Vec<(OsString, OsString)>,
    accepts: fn(&[Vec<u8>]) -> bool,
}

impl TerminalGrant {
    /// Both paths must be absolute. The environment is complete: the child
    /// inherits no variable of the host.
    pub fn new(
        tool: u64,
        program: PathBuf,
        cwd: PathBuf,
        environment: Vec<(Vec<u8>, Vec<u8>)>,
        accepts: fn(&[Vec<u8>]) -> bool,
    ) -> Result<Self, TerminalFailure> {
        if !program.is_absolute() || !program.is_file() || !cwd.is_absolute() || !cwd.is_dir() {
            return Err(ProcessFailure::InvalidInput.into());
        }
        // The bounds and name rules are those of registered process tools.
        let environment = canonical_environment(environment)?
            .into_iter()
            .map(|entry| {
                let mut name = entry.into_bytes();
                let split = name.iter().position(|&byte| byte == b'=').unwrap_or(0);
                let value = name.split_off(split + 1);
                name.truncate(split);
                (OsString::from_vec(name), OsString::from_vec(value))
            })
            .collect();
        Ok(Self {
            tool,
            program,
            cwd,
            environment,
            accepts,
        })
    }
}

/// The fields drop in this order. Closing the last slave descriptor first
/// would wait for the master to read the remaining output.
struct Terminal {
    master: OwnedFd,
    slave: OwnedFd,
}

impl Terminal {
    fn open(size: TerminalSize) -> rustix::io::Result<Self> {
        let flags = OFlags::RDWR | OFlags::NOCTTY | OFlags::CLOEXEC;
        // `posix_openpt` is this same open on Darwin, without an atomic CLOEXEC.
        let master = open("/dev/ptmx", flags, Mode::empty())?;
        grantpt(&master)?;
        unlockpt(&master)?;
        let slave = open(ptsname(&master, Vec::new())?, flags, Mode::empty())?;
        // Darwin refuses both of these until a slave is open.
        fcntl_setfl(&master, fcntl_getfl(&master)? | OFlags::NONBLOCK)?;
        let terminal = Self { master, slave };
        terminal.resize(size)?;
        Ok(terminal)
    }

    fn resize(&self, size: TerminalSize) -> rustix::io::Result<()> {
        tcsetwinsize(
            &self.master,
            Winsize {
                ws_row: size.rows,
                ws_col: size.columns,
                ws_xpixel: 0,
                ws_ypixel: 0,
            },
        )
    }

    fn modes(&self) -> rustix::io::Result<[u64; 4]> {
        let modes = tcgetattr(&self.slave)?;
        Ok([
            modes.input_modes.bits(),
            modes.output_modes.bits(),
            modes.control_modes.bits(),
            modes.local_modes.bits() & !PENDIN,
        ])
    }
}

/// The owned child. Its group is signalled only while the leader is unreaped,
/// so the group identity cannot have been reused.
struct Group {
    child: Child,
    settled: bool,
}

impl Group {
    fn exited(&self) -> Result<bool, ProcessFailure> {
        let options = WaitIdOptions::EXITED | WaitIdOptions::NOWAIT | WaitIdOptions::NOHANG;
        match waitid(WaitId::Pid(Pid::from_child(&self.child)), options) {
            Ok(status) => Ok(status.is_some()),
            // An interrupted observation does not establish that the child
            // identity is still ours. In particular settlement must not send
            // a signal after treating EINTR as a successful observation.
            Err(_) => Err(ProcessFailure::IoFailure),
        }
    }

    fn settle(&mut self) -> Result<ProcessTermination, ProcessFailure> {
        let result = self.settle_once();
        if result.is_err() {
            SETTLEMENT_UNCONFIRMED.store(true, Ordering::SeqCst);
        }
        result
    }

    fn settle_once(&mut self) -> Result<ProcessTermination, ProcessFailure> {
        const FAILED: ProcessFailure = ProcessFailure::SettlementFailed;
        if std::mem::replace(&mut self.settled, true) {
            return Err(FAILED);
        }
        // Another owner reaped the child: its identity is no longer ours.
        self.exited().map_err(|_| FAILED)?;
        let group = Pid::from_child(&self.child);
        // Darwin reports EPERM for a group that holds only zombies.
        if kill_process_group(group, Signal::KILL).is_err() {
            let _ = self.child.kill();
        }
        let stop = Instant::now() + SHUTDOWN;
        let status = loop {
            if let Some(status) = self.child.try_wait().map_err(|_| FAILED)? {
                break status;
            }
            if Instant::now() >= stop {
                return Err(FAILED);
            }
            std::thread::sleep(POLL);
        };
        // This probe sends no signal.
        while test_kill_process_group(group) != Err(Errno::SRCH) {
            if Instant::now() >= stop {
                return Err(FAILED);
            }
            std::thread::sleep(POLL);
        }
        match (status.code(), status.signal()) {
            (Some(code), _) => Ok(ProcessTermination::Exited(code as u32)),
            (_, Some(signal)) => u8::try_from(signal)
                .map(ProcessTermination::Signalled)
                .map_err(|_| FAILED),
            _ => Err(FAILED),
        }
    }
}

impl Drop for Group {
    fn drop(&mut self) {
        if !self.settled {
            let _ = self.settle();
        }
    }
}

struct Exchange<'a> {
    terminal: &'a Terminal,
    group: &'a Group,
    request: &'a TerminalRequest,
    cancellation: Option<&'a AgentCancellation>,
    end: Instant,
    output: Vec<u8>,
    /// Index of the current step.
    step: usize,
    /// Bytes of the current `Send` step that the terminal accepted.
    sent: usize,
    /// End of the previous match.
    matched: usize,
}

fn admit(cancellation: Option<&AgentCancellation>, end: Instant) -> Result<(), ProcessFailure> {
    if cancellation.is_some_and(AgentCancellation::is_cancelled) {
        return Err(ProcessFailure::Cancelled);
    }
    if Instant::now() >= end {
        return Err(ProcessFailure::TimedOut);
    }
    Ok(())
}

impl Exchange<'_> {
    /// Returns whether the script disconnected.
    fn run(&mut self) -> Result<bool, TerminalFailure> {
        loop {
            admit(self.cancellation, self.end)?;
            // Observed before the read, so that the last output is complete.
            let exited = self.group.exited()?;
            let mut progress = self.read()?;
            while exited && self.read()? {
                admit(self.cancellation, self.end)?;
            }
            while let Some(step) = self.request.steps.get(self.step) {
                admit(self.cancellation, self.end)?;
                if *step == TerminalStep::Disconnect {
                    return Ok(true);
                }
                if exited && !matches!(step, TerminalStep::Await(_)) {
                    break;
                }
                let before = self.sent;
                if !self.advance(step)? {
                    progress |= self.sent != before;
                    break;
                }
                self.step += 1;
                self.sent = 0;
                progress = true;
            }
            if exited {
                return if self.step == self.request.steps.len() {
                    Ok(false)
                } else {
                    Err(TerminalFailure::ExitedEarly { step: self.step })
                };
            }
            if !progress {
                std::thread::sleep(POLL);
            }
        }
    }

    /// Returns whether the step is complete.
    fn advance(&mut self, step: &TerminalStep) -> Result<bool, ProcessFailure> {
        match step {
            TerminalStep::Send(data) => {
                let rest = &data[self.sent..];
                match rustix::io::write(&self.terminal.master, &rest[..rest.len().min(CHUNK)]) {
                    Ok(count) => self.sent += count,
                    Err(Errno::AGAIN | Errno::INTR) => {}
                    Err(_) => return Err(ProcessFailure::IoFailure),
                }
                Ok(self.sent == data.len())
            }
            TerminalStep::Await(marker) => {
                let found = self.output[self.matched..]
                    .windows(marker.len())
                    .position(|bytes| bytes == marker.as_slice());
                if let Some(at) = found {
                    self.matched += at + marker.len();
                }
                Ok(found.is_some())
            }
            TerminalStep::Resize(size) => {
                self.terminal
                    .resize(*size)
                    .map_err(|_| ProcessFailure::IoFailure)?;
                // Confirm ownership immediately before signalling. The host
                // must not reap this child independently of the adapter.
                if self.group.exited()? {
                    return Err(ProcessFailure::IoFailure);
                }
                kill_process_group(Pid::from_child(&self.group.child), Signal::WINCH)
                    .map_err(|_| ProcessFailure::IoFailure)?;
                Ok(true)
            }
            TerminalStep::Disconnect => Ok(true),
        }
    }

    /// Returns whether any output was read.
    fn read(&mut self) -> Result<bool, ProcessFailure> {
        let mut chunk = [0u8; CHUNK];
        match rustix::io::read(&self.terminal.master, &mut chunk[..]) {
            Ok(0) => Err(ProcessFailure::IoFailure),
            Ok(count) => {
                if count > self.request.process.stdout_max() - self.output.len() {
                    return Err(ProcessFailure::CapacityExceeded);
                }
                self.output.extend_from_slice(&chunk[..count]);
                Ok(true)
            }
            Err(Errno::AGAIN | Errno::INTR) => Ok(false),
            Err(_) => Err(ProcessFailure::IoFailure),
        }
    }
}

fn launch(
    grant: &TerminalGrant,
    request: &TerminalRequest,
    slave: &OwnedFd,
) -> Result<Child, ProcessFailure> {
    let stream = || {
        slave
            .try_clone()
            .map(Stdio::from)
            .map_err(|_| ProcessFailure::IoFailure)
    };
    Command::new(&grant.program)
        .args(
            request
                .process
                .arguments()
                .iter()
                .map(|argument| OsStr::from_bytes(argument)),
        )
        .env_clear()
        .envs(grant.environment.iter().map(|(name, value)| (name, value)))
        .current_dir(&grant.cwd)
        .process_group(0)
        .stdin(stream()?)
        .stdout(stream()?)
        .stderr(stream()?)
        .spawn()
        .map_err(|_| ProcessFailure::LaunchFailed)
}

pub(super) fn run(
    grant: &TerminalGrant,
    request: &TerminalRequest,
    cancellation: Option<&AgentCancellation>,
) -> Result<TerminalOutput, TerminalFailure> {
    let end = Instant::now() + Duration::from_millis(request.process.timeout_ms());
    if request.process.tool() != grant.tool || !(grant.accepts)(request.process.arguments()) {
        return Err(ProcessFailure::AuthorityDenied.into());
    }
    if SETTLEMENT_UNCONFIRMED.load(Ordering::SeqCst) {
        return Err(ProcessFailure::SettlementFailed.into());
    }
    admit(cancellation, end)?;
    let terminal = Terminal::open(request.size).map_err(|_| ProcessFailure::IoFailure)?;
    let modes = terminal.modes().map_err(|_| ProcessFailure::IoFailure)?;
    // Opening a terminal can take time. Do not start a child after the
    // caller's deadline or cancellation merely because admission was earlier.
    admit(cancellation, end)?;
    if SETTLEMENT_UNCONFIRMED.load(Ordering::SeqCst) {
        return Err(ProcessFailure::SettlementFailed.into());
    }
    let mut group = Group {
        child: launch(grant, request, &terminal.slave)?,
        settled: false,
    };
    let mut exchange = Exchange {
        terminal: &terminal,
        group: &group,
        request,
        cancellation,
        end,
        output: Vec::new(),
        step: 0,
        sent: 0,
        matched: 0,
    };
    let result = exchange.run();
    let output = exchange.output;
    let termination = group.settle()?;
    let disconnected = result?;
    let restored = terminal.modes().map_err(|_| ProcessFailure::IoFailure)? == modes;
    Ok(TerminalOutput {
        end: if disconnected {
            TerminalEnd::Disconnected
        } else {
            TerminalEnd::Exited(termination)
        },
        output,
        modes_restored: restored,
    })
}
