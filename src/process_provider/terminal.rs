//! Bounded pseudo-terminal sessions for testing interactive programs.
//!
//! Terminal authority is separate from [`super::ProcessProvider`]: no existing
//! provider, policy or language operation can reach this module. A host must
//! construct a [`TerminalGrant`] and pass it to [`run`]. The complete session
//! is a script, so no child can outlive an idle caller.

use super::{ProcessFailure, ProcessRequest, ProcessTermination, MAX_INPUT_BYTES};
use crate::agent_runtime::AgentCancellation;

#[cfg(target_os = "macos")]
#[path = "terminal/macos.rs"]
mod platform;

#[cfg(not(target_os = "macos"))]
mod platform {
    use super::*;
    use std::convert::Infallible;
    use std::path::PathBuf;

    /// Terminal authority cannot be constructed on this target.
    pub struct TerminalGrant(Infallible);

    impl TerminalGrant {
        pub fn new(
            _tool: u64,
            _program: PathBuf,
            _cwd: PathBuf,
            _environment: Vec<(Vec<u8>, Vec<u8>)>,
            _accepts: fn(&[Vec<u8>]) -> bool,
        ) -> Result<Self, TerminalFailure> {
            Err(TerminalFailure::Unsupported)
        }
    }

    pub(super) fn run(
        grant: &TerminalGrant,
        _request: &TerminalRequest,
        _cancellation: Option<&AgentCancellation>,
    ) -> Result<TerminalOutput, TerminalFailure> {
        match grant.0 {}
    }
}

pub use platform::TerminalGrant;

/// Maximum number of steps in one session.
pub const MAX_STEPS: usize = 256;

/// Why a session published no output.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TerminalFailure {
    /// This target has no pseudo-terminal adapter. Nothing was launched.
    Unsupported,
    /// The program exited before it completed the step with this index.
    ExitedEarly {
        step: usize,
    },
    Process(ProcessFailure),
}

impl From<ProcessFailure> for TerminalFailure {
    fn from(failure: ProcessFailure) -> Self {
        Self::Process(failure)
    }
}

/// A window size in character cells. Both fields must be positive.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TerminalSize {
    pub rows: u16,
    pub columns: u16,
}

/// One ordered action of the host. A step starts after the previous one ends.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum TerminalStep {
    /// Write all bytes to the terminal, subject to its line discipline.
    Send(Vec<u8>),
    /// Wait for these bytes in the output that follows the previous match.
    Await(Vec<u8>),
    /// Set the window size, then signal `SIGWINCH` to the program's group.
    Resize(TerminalSize),
    /// Stop the program and close the terminal. Only valid as the last step.
    Disconnect,
}

/// A fully admitted session. The process request supplies the tool identity,
/// arguments, deadline and output limit (`stdout_max`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TerminalRequest {
    process: ProcessRequest,
    size: TerminalSize,
    steps: Vec<TerminalStep>,
}

impl TerminalRequest {
    /// A terminal has one output and takes its input from the steps, so the
    /// process request must have an empty stdin and a zero `stderr_max`.
    pub fn new(
        process: ProcessRequest,
        size: TerminalSize,
        steps: Vec<TerminalStep>,
    ) -> Result<Self, TerminalFailure> {
        if !process.stdin().is_empty() || process.stderr_max() != 0 || !size.is_valid() {
            return Err(ProcessFailure::InvalidInput.into());
        }
        if steps.len() > MAX_STEPS {
            return Err(ProcessFailure::CapacityExceeded.into());
        }
        let mut bytes = process.input_bytes();
        for (index, step) in steps.iter().enumerate() {
            let valid = match step {
                TerminalStep::Send(data) | TerminalStep::Await(data) => {
                    bytes = bytes
                        .checked_add(data.len())
                        .filter(|&total| total <= MAX_INPUT_BYTES)
                        .ok_or(ProcessFailure::CapacityExceeded)?;
                    !data.is_empty()
                }
                TerminalStep::Resize(size) => size.is_valid(),
                TerminalStep::Disconnect => index + 1 == steps.len(),
            };
            if !valid {
                return Err(ProcessFailure::InvalidInput.into());
            }
        }
        Ok(Self {
            process,
            size,
            steps,
        })
    }
}

impl TerminalSize {
    const fn is_valid(self) -> bool {
        self.rows != 0 && self.columns != 0
    }
}

/// How a settled session ended.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TerminalEnd {
    Exited(ProcessTermination),
    /// The script disconnected, and the program was stopped.
    Disconnected,
}

/// The result of a session whose process group is gone.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TerminalOutput {
    pub end: TerminalEnd,
    /// Everything the terminal showed, including echoed input.
    pub output: Vec<u8>,
    /// Whether the terminal mode flags equal those from before the launch.
    pub modes_restored: bool,
}

/// Run one session to its end. After launch, settlement signals the process
/// group while its leader remains owned and waits a bounded time. Lost child
/// ownership or an unconfirmed disappearance reports `SettlementFailed` in
/// place of any other result and prevents further launches in this process.
/// The host must not independently reap adapter children or enable automatic
/// child reaping.
pub fn run(
    grant: Option<&TerminalGrant>,
    request: &TerminalRequest,
    cancellation: Option<&AgentCancellation>,
) -> Result<TerminalOutput, TerminalFailure> {
    let grant = grant.ok_or(ProcessFailure::AuthorityDenied)?;
    platform::run(grant, request, cancellation)
}
