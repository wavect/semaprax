//! Run each context query against the same source file for the whole test.
#[path = "temp_dir.rs"]
mod temp_dir;

use std::process::{Command, Output};
pub(super) use temp_dir::TempDir;

pub(super) struct CliFixture {
    directory: TempDir,
    file: &'static str,
}

impl CliFixture {
    pub(super) fn new(file: &'static str, source: &str) -> Self {
        let directory = TempDir::new("agent-context-cli");
        std::fs::write(directory.join(file), source).unwrap();
        Self { directory, file }
    }

    pub(super) fn run(&self, options: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_semaprax"))
            .arg("context")
            .arg(self.directory.join(self.file))
            .arg("ctx.root")
            .args(options)
            .output()
            .unwrap()
    }

    pub(super) fn close(self) {
        self.directory.close().unwrap();
    }
}
