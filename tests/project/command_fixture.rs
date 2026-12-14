//! The committed command examples and their native and npm test drivers.
use crate::image_project::{module_files, ProjectFixture};
use std::path::Path;
use std::process::{Command, Output};

#[path = "../support/piped_command.rs"]
mod piped_command;

pub(super) const LANGUAGE: &str = "spxgrep-language-command-project";
pub(super) const LINES: &str = "spxgrep-lines-project";
pub(super) const EXAMPLES: [&str; 4] = [
    "spxgrep-project",
    "spxgrep-native-command-project",
    LANGUAGE,
    LINES,
];

pub(super) fn fixture(example: &str) -> ProjectFixture {
    const LINE_FILES: [&str; 4] = module_files("src/filter.spx");
    let files: &[&str] = match example {
        LINES => &LINE_FILES,
        _ => &["semaprax.toml", "src/app.spx", "src/tests.spx"],
    };
    ProjectFixture::from_example(example, example, files)
}

pub(super) fn cli(project: &ProjectFixture, arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .args(arguments)
        .current_dir(project.path())
        .output()
        .unwrap()
}

pub(super) fn build(project: &ProjectFixture, target: &str, output: &Path) -> Output {
    cli(
        project,
        &[
            "build",
            "semaprax.toml",
            "--target",
            target,
            "-o",
            output.to_str().unwrap(),
        ],
    )
}

pub(super) fn run(path: &Path, arguments: &[&str], stdin: &[u8]) -> Output {
    run_with_input(Command::new(path).args(arguments), stdin)
}

pub(super) fn run_with_input(command: &mut Command, stdin: &[u8]) -> Output {
    let (output, written) = piped_command::run(command, stdin);
    written.unwrap();
    output
}
