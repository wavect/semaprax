//! The ordered effects of one hosted command, to record or to replay
//! (`docs/HOSTED-COMMAND-BUDGETS-V1.md`).
//!
//! The journal sits behind the budget: it sees an operation only after its
//! charge, and it sees a file read only after the allowlist admitted it. A
//! replay therefore evaluates the same limits again and takes only the bytes
//! of a file from the recording.
use std::cell::RefCell;
use std::rc::Rc;

use crate::filesystem_provider::{FileFailure, MAX_TOTAL_BYTES};

pub const MAX_JOURNAL_CALLS: usize = 4096;
/// Paths, file contents and output bytes together.
pub const MAX_JOURNAL_BYTES: usize = 2 * MAX_TOTAL_BYTES;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum JournalCall {
    ArgsLen,
    ArgUtf8 {
        index: u64,
    },
    StdinRead,
    /// The time that the host supplied, in milliseconds since 1970.
    ClockRead {
        ms: i64,
    },
    StdoutWrite(Vec<u8>),
    StderrWrite(Vec<u8>),
    FileRead {
        path: Vec<u8>,
        /// The most bytes this read could return under the policy.
        max: u64,
        result: Result<Vec<u8>, FileFailure>,
    },
}

impl JournalCall {
    pub fn name(&self) -> &'static str {
        match self {
            Self::ArgsLen => "args_len",
            Self::ArgUtf8 { .. } => "arg_utf8",
            Self::StdinRead => "stdin_read",
            Self::ClockRead { .. } => "clock_read",
            Self::StdoutWrite(_) => "stdout_write",
            Self::StderrWrite(_) => "stderr_write",
            Self::FileRead { .. } => "file_read",
        }
    }

    fn size(&self) -> usize {
        match self {
            Self::StdoutWrite(bytes) | Self::StderrWrite(bytes) => bytes.len(),
            Self::FileRead { path, result, .. } => path.len() + result.as_ref().map_or(0, Vec::len),
            _ => 0,
        }
    }
}

/// Why the journal stopped the command.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum JournalStop {
    /// A recording reached one of the two bounds above.
    Full,
    /// The program's call number `call` (from zero) is not the recorded one.
    /// Equal names mean that the operands differ, and no recorded name means
    /// that the recording had ended.
    Differs {
        call: usize,
        recorded: Option<&'static str>,
        actual: &'static str,
    },
}

struct State {
    calls: Vec<JournalCall>,
    /// The next call to compare; `None` while recording.
    next: Option<usize>,
    bytes: usize,
    stop: Option<JournalStop>,
}

/// A shared handle for one invocation: the evaluator and its file provider
/// append to, or follow, the same sequence.
#[derive(Clone)]
pub struct CommandJournal(Rc<RefCell<State>>);

impl CommandJournal {
    pub fn record() -> Self {
        Self::new(Vec::new(), None)
    }

    pub fn replay(calls: Vec<JournalCall>) -> Self {
        Self::new(calls, Some(0))
    }

    fn new(calls: Vec<JournalCall>, next: Option<usize>) -> Self {
        Self(Rc::new(RefCell::new(State {
            calls,
            next,
            bytes: 0,
            stop: None,
        })))
    }

    pub fn stop(&self) -> Option<JournalStop> {
        self.0.borrow().stop
    }

    /// Recorded calls, or the calls that a replay has matched so far.
    pub fn completed(&self) -> usize {
        let state = self.0.borrow();
        state.next.unwrap_or(state.calls.len())
    }

    /// The recorded call that a finished replay did not reach.
    pub fn unreached(&self) -> Option<&'static str> {
        let state = self.0.borrow();
        state.calls.get(state.next?).map(JournalCall::name)
    }

    pub fn calls(&self) -> Vec<JournalCall> {
        self.0.borrow().calls.clone()
    }

    /// Record or compare a call whose answer comes from the input snapshot.
    pub(crate) fn call(&self, call: JournalCall) -> Result<(), JournalStop> {
        self.0.borrow_mut().step(call).map(|_| ())
    }

    /// Record one file read, or answer it without calling `read`.
    pub(crate) fn file_read(
        &self,
        path: &[u8],
        max: usize,
        read: impl FnOnce() -> Result<Vec<u8>, FileFailure>,
    ) -> Result<Vec<u8>, FileFailure> {
        let mut state = self.0.borrow_mut();
        let result = match state.next {
            None => read(),
            // Ignored by the comparison, which returns the recorded result.
            Some(_) => Ok(Vec::new()),
        };
        state
            .step(JournalCall::FileRead {
                path: path.to_vec(),
                max: max as u64,
                result,
            })
            .map_err(|_| FileFailure::AuthorityDenied)?
            .expect("a file read has a result")
    }
}

type FileResult = Result<Vec<u8>, FileFailure>;

impl State {
    /// The first stop is sticky, so no later call can replace it.
    fn step(&mut self, call: JournalCall) -> Result<Option<FileResult>, JournalStop> {
        if let Some(stop) = self.stop {
            return Err(stop);
        }
        let Some(next) = self.next else {
            self.bytes = self.bytes.saturating_add(call.size());
            if self.calls.len() >= MAX_JOURNAL_CALLS || self.bytes > MAX_JOURNAL_BYTES {
                return Err(*self.stop.insert(JournalStop::Full));
            }
            let result = match &call {
                JournalCall::FileRead { result, .. } => Some(result.clone()),
                _ => None,
            };
            self.calls.push(call);
            return Ok(result);
        };
        let recorded = self.calls.get(next);
        let answer = match (recorded, &call) {
            (
                Some(JournalCall::FileRead { path, max, result }),
                JournalCall::FileRead {
                    path: actual_path,
                    max: actual_max,
                    ..
                },
            ) if path == actual_path && max == actual_max => Some(result.clone()),
            (Some(recorded), actual)
                if recorded == actual && !matches!(actual, JournalCall::FileRead { .. }) =>
            {
                None
            }
            _ => {
                let stop = JournalStop::Differs {
                    call: next,
                    recorded: recorded.map(JournalCall::name),
                    actual: call.name(),
                };
                return Err(*self.stop.insert(stop));
            }
        };
        self.next = Some(next + 1);
        Ok(answer)
    }
}
