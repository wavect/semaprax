//! Publication of diagnostics and of the rows of read-only commands.
//!
//! A read-only command returns the first failed write, stops, and leaves with
//! [`lost_report`]. Commands with effects keep [`report_all`], which ignores a
//! failed write: a lost report says nothing about an action already taken.
use super::*;
use semaprax::diagnostic::writer::{write_lines, IoWriter};
use std::io::{self, Write};

pub(crate) fn report(errors: &[Diagnostic], json: bool) -> u8 {
    report_all(errors, json);
    1
}

pub(crate) fn report_all(errors: &[Diagnostic], json: bool) {
    let _ = publish_diagnostics(errors, json);
}

/// Write the diagnostics to the stream of their format, up to the first failure.
pub(crate) fn publish_diagnostics(errors: &[Diagnostic], json: bool) -> io::Result<()> {
    if errors.is_empty() {
        return Ok(());
    }
    let shown = web_refusal::explain(errors);
    let errors = shown.as_ref();
    if json {
        write_diagnostics(&mut io::stdout().lock(), errors, true)
    } else {
        let shown = cli::identity_notes::folded(errors);
        write_diagnostics(&mut io::stderr().lock(), &shown, false)
    }
}

fn write_diagnostics(stream: &mut dyn Write, errors: &[Diagnostic], json: bool) -> io::Result<()> {
    let mut output = IoWriter::new(&mut *stream);
    if write_lines(&mut output, errors, json).is_err() {
        return Err(output.error().map_or_else(
            || io::Error::other("a diagnostic could not be formatted"),
            |error| io::Error::new(error.kind(), error.to_string()),
        ));
    }
    stream.flush()
}

/// `publish_diagnostics`, with an additive `fix` member on each JSON row whose
/// exact edit was checked. Rows without one keep their original bytes.
pub(crate) fn report_fixable(
    source: &str,
    path: &Path,
    errors: &[Diagnostic],
    json: bool,
) -> io::Result<()> {
    if !json {
        return publish_diagnostics(errors, json);
    }
    let fixes = cli::editor_buffer::attach::attach(source, path, errors);
    for (error, fix) in errors.iter().zip(fixes) {
        let Some(fix) = fix else {
            publish_diagnostics(std::slice::from_ref(error), json)?;
            continue;
        };
        let mut row = String::new();
        let _ = error.write_json_row(&mut row);
        row.pop();
        publish_line(format_args!("{row},\"fix\":{fix}}}"))?;
    }
    Ok(())
}

/// Write one row of a read-only command to stdout.
pub(crate) fn publish_line(text: impl std::fmt::Display) -> io::Result<()> {
    let mut stdout = io::stdout().lock();
    writeln!(stdout, "{text}")?;
    stdout.flush()
}

/// The status of a read-only command whose output was not all written. The
/// reader of a pipe that has closed it wants no more, and no report.
pub(crate) fn lost_report(error: io::Error) -> u8 {
    if error.kind() == io::ErrorKind::BrokenPipe {
        return 1;
    }
    report(
        &[Diagnostic::io(
            "SPX-I101",
            format!("cannot write command output: {error}"),
        )],
        false,
    )
}
