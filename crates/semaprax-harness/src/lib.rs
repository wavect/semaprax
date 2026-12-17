//! SEMAPRAX development-harness provider host.
//!
//! Host-only crate specified by `docs/HARNESS-PROVIDER-V1.md`. It never links
//! into the compiler: the compiler is a service invoked through an explicit
//! executable path, and every external provider runs as a separate adapter
//! process negotiated through typed capability contracts.

pub mod diag;
pub mod json;
#[cfg(test)]
#[path = "../../../tests/support/temp_dir.rs"]
mod test_temp_dir;

pub mod assets;
pub mod bench;
pub mod bridge;
pub mod command_view;
pub mod conformance;
pub mod context;
pub mod contract;
pub mod decision;
pub mod endpoint;
pub mod evolution;
pub mod host;
pub mod observe;
pub mod profile;
pub mod receipt;
pub mod skills;
pub mod updates;
pub mod workflow;

pub mod cli;
