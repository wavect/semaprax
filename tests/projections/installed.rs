use crate::temp_dir::TempDir;
use std::process::{Command, Output};

pub(super) struct EmptyRoot(TempDir);

impl EmptyRoot {
    pub fn new() -> Self {
        Self(TempDir::new("installed"))
    }

    pub fn path(&self) -> &std::path::Path {
        self.0.path()
    }

    pub fn invoke(&self, arguments: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_semaprax"))
            .current_dir(self.path())
            .args(arguments)
            .output()
            .unwrap()
    }

    pub fn assert_empty(&self) {
        assert_eq!(std::fs::read_dir(self.path()).unwrap().count(), 0);
    }
}
