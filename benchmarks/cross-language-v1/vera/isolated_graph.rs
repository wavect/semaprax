//! Unix comparison harness only. Both graph modes use one trusted library.
//! The existing interpreter path is selected at compile time. The measurement
//! records separate digests for the harness, library and interpreter.
use semaprax::{diagnostic::Diagnostic, graph, parse, verify};
use std::path::{Path, PathBuf};
#[path = "../../../src/cli_driver/graph_batch.rs"]
mod graph_batch;
fn main() -> std::process::ExitCode {
    let args: Vec<_> = std::env::args().skip(1).collect();
    match run(args) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(n) => n.into(),
    }
}
fn run(args: Vec<String>) -> Result<(), u8> {
    if args.first().is_some_and(|s| s == "interpret") {
        use std::os::unix::process::CommandExt;
        eprintln!(
            "{}",
            std::process::Command::new(env!("SPX")).args(&args).exec()
        );
        return Err(2);
    }
    if args.first().map(String::as_str) != Some("graph") {
        return Err(2);
    }
    if args.len() != 2 {
        return Err(2);
    }
    if args[1] == "--batch-json" {
        return graph_batch::run();
    }
    let path = PathBuf::from(&args[1]);
    let program = checked(&path)?;
    let output = graph::to_json(&program).map_err(|errors| report(&errors, false))?;
    println!("{output}");
    Ok(())
}
fn checked(path: &Path) -> Result<semaprax::ast::Program, u8> {
    checked_for_output(path, false)
}

fn checked_for_output(path: &Path, json: bool) -> Result<semaprax::ast::Program, u8> {
    let program = load(path).map_err(|errors| report(&errors, json))?;
    let diagnostics = verify::verify(&program);
    if diagnostics.iter().any(|item| item.severity.is_error()) {
        Err(report(&diagnostics, json))
    } else {
        Ok(program)
    }
}

fn load(path: &Path) -> Result<semaprax::ast::Program, Vec<Diagnostic>> {
    let source = std::fs::read_to_string(path).map_err(|error| {
        vec![Diagnostic::io(
            "SPX-I001",
            format!("cannot read {}: {error}", path.display()),
        )]
    })?;
    parse(&source, path).map_err(|error| vec![error])
}

fn report(errors: &[Diagnostic], json: bool) -> u8 {
    report_all(errors, json);
    1
}

fn report_all(errors: &[Diagnostic], json: bool) {
    use semaprax::diagnostic::writer::{write_lines, IoWriter};
    if errors.is_empty() {
        return;
    }
    if json {
        let stdout = std::io::stdout();
        let mut stream = stdout.lock();
        let mut output = IoWriter::new(&mut stream);
        let _ = write_lines(&mut output, errors, true);
    } else {
        let stderr = std::io::stderr();
        let mut stream = stderr.lock();
        let mut output = IoWriter::new(&mut stream);
        let _ = write_lines(&mut output, errors, false);
    }
}
