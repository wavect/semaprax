//! Invocation-owned injected host state; absent authority remains absent.
use super::{environment, filesystem, network, process};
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
    pub(super) hosted_budget: Option<super::hosted_budget::Meter>,
    /// A single-file run, which has its own input and output limits
    /// (`source_command::INPUT_BYTES` and `OUTPUT_BYTES`).
    pub(super) single_file: bool,
}
