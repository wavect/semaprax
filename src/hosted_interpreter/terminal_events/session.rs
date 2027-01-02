//! One running checked program that waits for terminal events.
//!
//! `docs/TERMINAL-EVENTS-V1.md` owns the contract. The program reads the
//! virtual path [`EVENT_PATH`] with `file_read_text`; each read waits for one
//! record. The provider below answers that path only and opens no file. The
//! host keeps the handle, the terminal modes, cancellation and cleanup.

use std::collections::VecDeque;
use std::io::ErrorKind;
use std::time::Duration;

use super::transcript::encode;
use super::{Decoder, Error, Event};
use crate::agent_runtime::AgentCancellation;
use crate::diagnostic::Diagnostic;
use crate::filesystem_provider::{FileFailure, FileOperation, FileProvider, OperationLimit};
use crate::hir::ResolvedProgram;
use crate::hosted_interpreter::{execute_source_command_into, CommandSteps, HostedSourceCommand};
use crate::source_command::ProgramOutput;

/// The only path a session answers. It names no file.
pub const EVENT_PATH: &str = "terminal/event";
/// The most records one session delivers, timeouts included.
pub const MAX_SESSION_EVENTS: u64 = super::MAX_EVENTS as u64;
/// The longest wait one read may be granted.
pub const MAX_WAIT: Duration = Duration::from_secs(60);

/// Explicit authority to read events from, and write output to, the one
/// terminal or script passed beside it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SessionGrant {
    #[cfg_attr(not(unix), allow(dead_code))]
    wait: Duration,
}

impl SessionGrant {
    /// `wait` bounds each read: 1 ms to [`MAX_WAIT`].
    pub fn new(wait: Duration) -> Option<Self> {
        (Duration::from_millis(1)..=MAX_WAIT)
            .contains(&wait)
            .then_some(Self { wait })
    }
}

/// Why a session did not start. No terminal was read, written or changed,
/// except that `Terminal` may follow a refused mode change.
#[derive(Debug)]
pub enum SessionError {
    /// The host passed no grant.
    Denied,
    /// The module must permit `fs.read`, and may add only `process.stdout.write`.
    Authority,
    /// Cancellation was requested before the start.
    Cancelled,
    /// The ordinary command admission refused the program.
    Refused(Vec<Diagnostic>),
    /// The handle is no terminal, or its modes could not be changed.
    Terminal(ErrorKind),
}

/// How the event source ended, whatever status the program returned.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SessionEnd {
    /// The program stopped while input was still open.
    Program,
    /// The input ended.
    Input,
    Cancelled,
    /// Input was malformed or over a bound. None of the refused bytes became
    /// an event.
    Refused(Error),
    /// Reading or writing the terminal failed.
    Io(ErrorKind),
}

#[derive(Debug)]
pub struct SessionResult {
    /// Its transcripts are empty after a failure, though output already
    /// written to the terminal stays there.
    pub command: HostedSourceCommand,
    pub end: SessionEnd,
    /// Whether the exact modes were restored. It never replaces `end`.
    pub restored: Result<(), ErrorKind>,
}

/// One step of a deterministic replay. The input ends after the last step.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ScriptStep {
    /// Bytes that arrive together, through the same decoder as a terminal.
    Bytes(Vec<u8>),
    Resize {
        rows: u16,
        columns: u16,
    },
    /// One wait that passes without an event. A lone Escape is resolved first.
    Timeout,
    Cancel,
    Fail(ErrorKind),
}

enum Observation {
    Event(Event),
    Timeout,
}

trait EventSource {
    fn next(&mut self) -> Result<Observation, SessionEnd>;
}

/// Answers [`EVENT_PATH`] and refuses every other path and operation.
struct EventFiles<'a> {
    source: &'a mut dyn EventSource,
    /// Set by `file_read_text` only, so `file_status` cannot take an event.
    armed: bool,
    end: Option<SessionEnd>,
}

impl FileProvider for EventFiles<'_> {
    fn attempt(&mut self, operation: FileOperation) {
        self.armed = operation == FileOperation::Read;
    }

    fn operation_limit(&self) -> OperationLimit {
        OperationLimit(MAX_SESSION_EVENTS)
    }

    fn read(&mut self, path: &[u8], max: usize) -> Result<Vec<u8>, FileFailure> {
        let armed = std::mem::take(&mut self.armed);
        if !armed
            || max != crate::filesystem_provider::MAX_TEXT_FILE_BYTES
            || path != EVENT_PATH.as_bytes()
        {
            return Err(FileFailure::AuthorityDenied);
        }
        if self.end.is_some() {
            return Err(FileFailure::IoFailure);
        }
        let mut record = Vec::new();
        match self.source.next() {
            Ok(Observation::Event(event)) => {
                if event == Event::End {
                    self.end = Some(SessionEnd::Input);
                }
                encode(&event, &mut record);
            }
            Ok(Observation::Timeout) => record.extend_from_slice(b"i0:\n"),
            Err(end) => {
                self.end = Some(end);
                record.extend_from_slice(match end {
                    SessionEnd::Cancelled => b"k0:\n",
                    SessionEnd::Refused(Error::Capacity) => b"f8:capacity\n",
                    SessionEnd::Refused(_) => b"f7:invalid\n",
                    _ => b"f2:io\n",
                });
            }
        }
        Ok(record)
    }

    fn write_new(&mut self, _path: &[u8], _data: &[u8]) -> Result<usize, FileFailure> {
        Err(FileFailure::AuthorityDenied)
    }
}

/// Everything that can be refused without touching the terminal.
fn admit(
    program: &ResolvedProgram,
    grant: Option<SessionGrant>,
    cancellation: &AgentCancellation,
) -> Result<SessionGrant, SessionError> {
    let grant = grant.ok_or(SessionError::Denied)?;
    let reads = crate::string_ops::FILE_READ_TEXT_EFFECT;
    let writes = crate::host_io_ops::STDOUT_WRITE_EFFECT;
    if !program.permits.iter().any(|effect| effect == reads)
        || !program
            .permits
            .iter()
            .all(|effect| effect == reads || effect == writes)
    {
        return Err(SessionError::Authority);
    }
    crate::hir::validate(program)
        .and_then(|()| crate::source_command::validate_single_file_authority(program))
        .map_err(|error| SessionError::Refused(vec![error]))?;
    if cancellation.is_cancelled() {
        return Err(SessionError::Cancelled);
    }
    Ok(grant)
}

fn execute(
    program: &ResolvedProgram,
    source: &mut dyn EventSource,
    output: Option<&mut (dyn ProgramOutput + 'static)>,
) -> Result<(HostedSourceCommand, Option<SessionEnd>), SessionError> {
    let mut files = EventFiles {
        source,
        armed: false,
        end: None,
    };
    let command = execute_source_command_into(
        program,
        program.entrypoint.as_str(),
        &[],
        &[],
        Some(&mut files),
        None,
        CommandSteps::ForInput,
        output,
    )
    .map_err(SessionError::Refused)?;
    Ok((command, files.end))
}

struct Script {
    decoder: Decoder,
    steps: VecDeque<ScriptStep>,
    cancellation: AgentCancellation,
}

impl EventSource for Script {
    fn next(&mut self) -> Result<Observation, SessionEnd> {
        loop {
            if self.cancellation.is_cancelled() {
                return Err(SessionEnd::Cancelled);
            }
            if let Some(event) = self.decoder.next_event().map_err(SessionEnd::Refused)? {
                return Ok(Observation::Event(event));
            }
            match self.steps.pop_front() {
                Some(ScriptStep::Bytes(bytes)) => self.decoder.feed(&bytes),
                Some(ScriptStep::Resize { rows, columns }) => self.decoder.resize(rows, columns),
                Some(ScriptStep::Timeout) if self.decoder.pending == b"\x1b" => {
                    self.decoder.flush_escape()
                }
                Some(ScriptStep::Timeout) => return Ok(Observation::Timeout),
                Some(ScriptStep::Cancel) => return Err(SessionEnd::Cancelled),
                Some(ScriptStep::Fail(kind)) => return Err(SessionEnd::Io(kind)),
                None => self.decoder.finish(),
            }
            .map_err(SessionEnd::Refused)?;
        }
    }
}

/// Replay a script without a terminal, clock or thread. Equal scripts give
/// equal results. Output is returned in `command.stdout`.
pub fn run_script(
    program: &ResolvedProgram,
    grant: Option<SessionGrant>,
    steps: Vec<ScriptStep>,
    cancellation: &AgentCancellation,
) -> Result<SessionResult, SessionError> {
    admit(program, grant, cancellation)?;
    let mut script = Script {
        decoder: Decoder::new(),
        steps: steps.into(),
        cancellation: cancellation.clone(),
    };
    let (command, end) = execute(program, &mut script, None)?;
    Ok(SessionResult {
        command,
        end: end.unwrap_or(SessionEnd::Program),
        restored: Ok(()),
    })
}

#[cfg(unix)]
pub use physical::run_terminal;

#[cfg(unix)]
mod physical {
    use super::*;
    use crate::hosted_interpreter::terminal_events::RawMode;
    use rustix::event::{poll, PollFd, PollFlags, Timespec};
    use std::os::fd::{AsFd, OwnedFd};
    use std::time::Instant;

    /// The longest sleep between two looks at cancellation and the size.
    const SLICE: Duration = Duration::from_millis(20);
    /// How long a lone Escape waits for the rest of a sequence.
    const ESCAPE_WAIT: Duration = Duration::from_millis(50);
    /// How long one program write may find the terminal full.
    const WRITE_WAIT: Duration = Duration::from_secs(1);
    /// After a refusal: the silence that ends the discarding, and its limit.
    const QUIET: Duration = Duration::from_millis(50);
    const DISCARD_LIMIT: Duration = Duration::from_millis(500);

    fn kind(error: rustix::io::Errno) -> ErrorKind {
        std::io::Error::from(error).kind()
    }

    /// Whether `fd` became ready, or hung up, within `wait`.
    fn ready(fd: &impl AsFd, interest: PollFlags, wait: Duration) -> rustix::io::Result<bool> {
        let mut polled = [PollFd::new(fd, interest)];
        let wait = Timespec {
            tv_sec: 0,
            tv_nsec: wait.min(SLICE).subsec_nanos().into(),
        };
        match poll(&mut polled, Some(&wait)) {
            Ok(count) => Ok(count != 0),
            Err(rustix::io::Errno::INTR) => Ok(false),
            Err(error) => Err(error),
        }
    }

    struct Terminal<'a, 'b, F: AsFd> {
        guard: &'a RawMode<'b, F>,
        decoder: Decoder,
        size: Option<(u16, u16)>,
        last_input: Instant,
        wait: Duration,
        cancellation: AgentCancellation,
    }

    impl<F: AsFd> Terminal<'_, '_, F> {
        /// Read what is there. Zero bytes, or a hang-up, end the input.
        fn fill(&mut self) -> Result<(), SessionEnd> {
            let mut bytes = [0u8; 1024];
            match rustix::io::read(self.guard.input(), &mut bytes[..]) {
                Ok(0) | Err(rustix::io::Errno::IO) => self.decoder.finish(),
                Ok(count) => {
                    self.last_input = Instant::now();
                    self.decoder.feed(&bytes[..count])
                }
                Err(rustix::io::Errno::INTR | rustix::io::Errno::AGAIN) => return Ok(()),
                Err(error) => return Err(SessionEnd::Io(kind(error))),
            }
            .map_err(SessionEnd::Refused)
        }

        /// Drop the rest of refused input, so that it does not reach whatever
        /// reads the terminal next as typed text.
        fn discard(&self) {
            let start = Instant::now();
            let mut last = start;
            let mut bytes = [0u8; 1024];
            while last.elapsed() < QUIET && start.elapsed() < DISCARD_LIMIT {
                match ready(self.guard.input(), PollFlags::IN, QUIET) {
                    Ok(true) => match rustix::io::read(self.guard.input(), &mut bytes[..]) {
                        Ok(0) => return,
                        Ok(_) => last = Instant::now(),
                        Err(rustix::io::Errno::INTR | rustix::io::Errno::AGAIN) => {}
                        Err(_) => return,
                    },
                    Ok(false) => {}
                    Err(_) => return,
                }
            }
        }
    }

    impl<F: AsFd> EventSource for Terminal<'_, '_, F> {
        fn next(&mut self) -> Result<Observation, SessionEnd> {
            let start = Instant::now();
            loop {
                if self.cancellation.is_cancelled() {
                    return Err(SessionEnd::Cancelled);
                }
                if let Some(event) = self.decoder.next_event().map_err(SessionEnd::Refused)? {
                    return Ok(Observation::Event(event));
                }
                // A terminal without a size reports none; that is no failure.
                let size = self.guard.size().ok();
                if size != self.size {
                    self.size = size;
                    if let Some((rows, columns)) = size {
                        self.decoder
                            .resize(rows, columns)
                            .map_err(SessionEnd::Refused)?;
                        continue;
                    }
                }
                let left = self.wait.saturating_sub(start.elapsed());
                if ready(self.guard.input(), PollFlags::IN, left)
                    .map_err(|error| SessionEnd::Io(kind(error)))?
                {
                    self.fill()?;
                } else if self.decoder.pending == b"\x1b"
                    && self.last_input.elapsed() >= ESCAPE_WAIT
                {
                    self.decoder.flush_escape().map_err(SessionEnd::Refused)?;
                } else if left.is_zero() {
                    return Ok(Observation::Timeout);
                }
            }
        }
    }

    /// Writes to a duplicate of the granted handle, closed with the session.
    struct Screen {
        output: OwnedFd,
        cancellation: AgentCancellation,
        failure: Option<SessionEnd>,
    }

    impl Screen {
        fn write(&self, mut bytes: &[u8]) -> Result<(), SessionEnd> {
            let mut progress = Instant::now();
            while !bytes.is_empty() {
                if self.cancellation.is_cancelled() {
                    return Err(SessionEnd::Cancelled);
                }
                if progress.elapsed() >= WRITE_WAIT {
                    return Err(SessionEnd::Io(ErrorKind::TimedOut));
                }
                if !ready(&self.output, PollFlags::OUT, SLICE)
                    .map_err(|error| SessionEnd::Io(kind(error)))?
                {
                    continue;
                }
                match rustix::io::write(&self.output, &bytes[..bytes.len().min(256)]) {
                    Ok(0) => return Err(SessionEnd::Io(ErrorKind::WriteZero)),
                    Ok(count) => {
                        bytes = &bytes[count..];
                        progress = Instant::now();
                    }
                    Err(rustix::io::Errno::INTR | rustix::io::Errno::AGAIN) => {}
                    Err(error) => return Err(SessionEnd::Io(kind(error))),
                }
            }
            Ok(())
        }
    }

    impl ProgramOutput for Screen {
        fn publish(&mut self, _to_stderr: bool, bytes: &[u8]) -> bool {
            self.failure = self.write(bytes).err();
            self.failure.is_none()
        }
    }

    /// Run `program` on an exclusively held nonblocking terminal. A refusal by grant, permit,
    /// admission or earlier cancellation happens before any use of `terminal`.
    /// The modes are restored on every return and on unwinding.
    pub fn run_terminal<F: AsFd>(
        program: &ResolvedProgram,
        grant: Option<SessionGrant>,
        terminal: &mut F,
        cancellation: &AgentCancellation,
    ) -> Result<SessionResult, SessionError> {
        let grant = admit(program, grant, cancellation)?;
        let refused = |error: std::io::Error| SessionError::Terminal(error.kind());
        // A poll only promises some progress. A blocking write could wait
        // indefinitely after that poll. Never change shared descriptor flags.
        let flags =
            rustix::fs::fcntl_getfl(&*terminal).map_err(|e| SessionError::Terminal(kind(e)))?;
        if !flags.contains(rustix::fs::OFlags::NONBLOCK) {
            return Err(SessionError::Terminal(ErrorKind::InvalidInput));
        }
        let guard = RawMode::acquire(terminal).map_err(refused)?;
        let output = guard.input().as_fd().try_clone_to_owned();
        let mut screen = Screen {
            output: output.map_err(refused)?,
            cancellation: cancellation.clone(),
            failure: None,
        };
        let mut source = Terminal {
            guard: &guard,
            decoder: Decoder::new(),
            size: None,
            last_input: Instant::now(),
            wait: grant.wait,
            cancellation: cancellation.clone(),
        };
        let (command, end) = execute(program, &mut source, Some(&mut screen))?;
        // The source ended first if both ended: its record came before a write.
        let end = end.or(screen.failure).unwrap_or(SessionEnd::Program);
        if matches!(end, SessionEnd::Refused(_)) {
            source.discard();
        }
        drop(source);
        drop(screen);
        let restored = guard.close().map_err(|error| error.kind());
        Ok(SessionResult {
            command,
            end,
            restored,
        })
    }
}
