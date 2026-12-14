use std::path::{Path, PathBuf};
use std::process::Command;

pub(super) fn command(name: &str) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_semaprax"));
    command.arg(name).current_dir(root());
    command
}

pub(super) fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

pub(super) fn checked(path: &Path) -> (semaprax::ast::Program, semaprax::lexer::Comments) {
    let source = std::fs::read_to_string(path).unwrap();
    let (program, comments) = semaprax::parse_with_comments(&source, path).unwrap();
    let diagnostics = semaprax::verify::verify(&program);
    assert!(
        !diagnostics.iter().any(|item| item.severity.is_error()),
        "{}: {diagnostics:?}",
        path.display()
    );
    (program, comments)
}

pub(super) fn examples() -> Vec<PathBuf> {
    let mut paths: Vec<_> = std::fs::read_dir(root().join("examples"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "spx"))
        .collect();
    paths.sort();
    assert!(paths.len() >= 20, "{}", paths.len());
    paths
}
