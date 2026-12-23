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
    /// The host calls of a declared test, in order; `None` for other runs.
    pub(super) calls: Option<Vec<String>>,
}

impl super::Evaluator<'_> {
    /// Keep one host call for the expectations of a declared test: its name,
    /// then the path of a file operation.
    pub(super) fn note_host_call(&mut self, name: &str, path: Option<&[u8]>) {
        let input = self.command_input.as_mut();
        if let Some(calls) = input.and_then(|input| input.calls.as_mut()) {
            calls.push(match path {
                Some(path) => format!("{name} {}", String::from_utf8_lossy(path)),
                None => name.to_owned(),
            });
        }
    }

    pub(super) fn notes_host_calls(&self) -> bool {
        let input = self.command_input.as_ref();
        input.is_some_and(|input| input.calls.is_some())
    }
}
