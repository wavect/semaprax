//! Each test owns a fresh project root through its final assertion.
#[path = "../../tests/support/temp_dir.rs"]
mod temp_dir;
pub(super) use temp_dir::TempDir;

#[path = "../../tests/support/calculator_project.rs"]
mod calculator_project;
pub(super) use calculator_project::calculator;
