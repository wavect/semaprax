//! The optional reports about an interpreted run. Each goes to standard error
//! after everything the run itself prints, so standard output and the exit
//! status stay those of an ordinary run.

use super::cli::execution::ExecutionOptions;
use semaprax::interpreter::observation;
use std::io::{self, Write};

pub(super) fn run(
    options: &ExecutionOptions,
    run: impl FnOnce() -> Result<(), u8>,
) -> Result<(), u8> {
    let (result, report) = if let Some(events) = options.call_trace {
        let (result, observed) = observation::observe_calls(events, run);
        (result, observed.call_trace())
    } else if let Some(limit) = options.step_profile {
        let (result, observed) = observation::observe(false, run);
        (result, observed.step_profile(limit))
    } else {
        return run();
    };
    if let Some(report) = report {
        // The program may already have performed effects. Losing the optional
        // report must never trigger another execution or change its result.
        let _ = io::stderr().lock().write_all(report.as_bytes());
    }
    result
}

/// End a line that a program left open on standard error, so that a call trace
/// has a line of its own. With `--json` the envelope holds that output.
pub(super) fn end_line(options: &ExecutionOptions, stderr: &[u8]) {
    let open = stderr.last().is_some_and(|byte| *byte != b'\n');
    if options.call_trace.is_some() && !options.json && open {
        let _ = writeln!(io::stderr().lock());
    }
}
