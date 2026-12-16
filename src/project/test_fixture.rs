//! Each test owns a fresh project root through its final assertion.
use crate::test_temp_dir as temp_dir;
pub(super) use temp_dir::TempDir;

#[path = "../../tests/support/calculator_project.rs"]
mod calculator_project;
pub(super) use calculator_project::calculator;
