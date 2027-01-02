//! Opt-in phase report of a single-file native build, for benchmark hosts.
//! Compiled only with `unstable-workflow-profiling`.

use super::*;
pub(super) use semaprax::workflow_profile::native_build::{emission, lap, Phase};
use semaprax::workflow_profile::native_build::{Capture, DIRECTORY_VARIABLE};

/// Observe this build where the host named a report directory.
pub(super) fn begin(target: &str) -> Result<Option<Capture>, u8> {
    let Some(directory) = std::env::var_os(DIRECTORY_VARIABLE) else {
        return Ok(None);
    };
    if target != "native" {
        eprintln!("{DIRECTORY_VARIABLE} observes only `--target native`");
        return Err(2);
    }
    Capture::begin(Path::new(&directory))
        .map(Some)
        .map_err(|error| {
            eprintln!("cannot begin the native build profile: {error}");
            2
        })
}

pub(super) fn finish(capture: Option<Capture>) {
    if let Some(capture) = capture {
        if let Err(error) = capture.finish() {
            // Publication already succeeded; the optional observer cannot turn
            // that success into a failed build with an existing destination.
            eprintln!("cannot write the native build profile: {error}");
        }
    }
}
