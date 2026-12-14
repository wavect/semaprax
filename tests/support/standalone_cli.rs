//! Invoke the standalone compiler and borrow its exact UTF-8 output.
use std::ffi::OsStr;
use std::path::Path;
use std::process::{Command, Output};

pub(crate) fn binary() -> &'static Path {
    Path::new(env!("CARGO_BIN_EXE_semaprax"))
}

pub(crate) fn command(root: &Path, arguments: &[impl AsRef<OsStr>]) -> Command {
    let mut command = Command::new(binary());
    command.args(arguments).current_dir(root);
    command
}

#[track_caller]
pub(crate) fn cli(root: &Path, arguments: &[impl AsRef<OsStr>]) -> Output {
    command(root, arguments)
        .output()
        .expect("launch standalone compiler")
}

#[track_caller]
pub(crate) fn stdout(output: &Output) -> &str {
    std::str::from_utf8(&output.stdout).expect("CLI stdout must be UTF-8")
}

#[track_caller]
pub(crate) fn stderr(output: &Output) -> &str {
    std::str::from_utf8(&output.stderr).expect("CLI stderr must be UTF-8")
}
