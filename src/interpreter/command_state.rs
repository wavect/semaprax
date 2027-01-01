//! Invocation-owned injected host state; absent authority remains absent.
use super::{environment, filesystem, network, process};
use super::{Evaluator, Flow};
use crate::source_command::ProgramSink;
use std::sync::Arc;

pub(super) struct CommandInputState<'a> {
    pub(super) network: Option<network::NetworkState<'a>>,
    pub(super) filesystem: Option<filesystem::FileState<'a>>,
    pub(super) environment: Option<environment::EnvironmentState>,
    pub(super) process: Option<process::ProcessState<'a>>,
    pub(super) arguments: Vec<Arc<[u8]>>,
    pub(super) stdin: Arc<[u8]>,
    pub(super) stdin_consumed: bool,
    /// The host's time for this invocation (`clock_ops`).
    pub(super) clock_ms: Option<i64>,
    /// The host's randomness grant for this invocation (`random_ops`).
    pub(super) random: Option<&'a mut crate::random_ops::HostRandom>,
    pub(super) hosted_budget: Option<super::hosted_budget::Meter>,
    /// A single-file run, which has its own input and output limits
    /// (`source_command::INPUT_BYTES` and `OUTPUT_BYTES`).
    pub(super) single_file: bool,
    /// Where each completed write goes at once. Without it the caller gets the
    /// output when the run has ended.
    pub(super) output: Option<ProgramSink<'a>>,
}

impl Evaluator<'_> {
    /// Publish one write that the run has accepted and recorded.
    pub(super) fn publish_write(&mut self, to_stderr: bool, bytes: &[u8]) -> Result<(), Flow> {
        let sink = self
            .command_input
            .as_mut()
            .and_then(|input| input.output.as_deref_mut());
        if sink.is_none_or(|sink| sink.publish(to_stderr, bytes)) {
            return Ok(());
        }
        // The sink keeps the error; the caller reports it, not this text.
        Err(Flow::Guard("the program's output could not be written"))
    }
}
