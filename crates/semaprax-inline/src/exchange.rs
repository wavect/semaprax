//! Duplex I/O for the configured SDK builder. A refusal may arrive before
//! the builder reads the entire input, including while its stdin is full.
use crate::diagnostic::MAX_RECORD;
use std::io::{self, Read, Write};
use std::process::{Child, Output};
use std::thread;

fn diagnostic_prefix(mut pipe: impl Read) -> io::Result<Vec<u8>> {
    // Keep one overflow byte so a valid prefix followed by more data cannot
    // become a valid diagnostic. Drain the rest without retaining it.
    let mut prefix = Vec::with_capacity(MAX_RECORD + 1);
    pipe.by_ref()
        .take((MAX_RECORD + 1) as u64)
        .read_to_end(&mut prefix)?;
    io::copy(&mut pipe, &mut io::sink())?;
    Ok(prefix)
}

#[derive(Clone, Copy)]
pub(super) enum Report {
    Capture,
    Discard,
}

pub(super) fn exchange(
    mut child: Child,
    source: &[u8],
    report: Report,
) -> io::Result<(bool, Output)> {
    let transfer = thread::scope(|scope| {
        let (Some(mut input), Some(mut output), Some(errors)) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take())
        else {
            return Err(io::Error::other("expected piped SDK builder streams"));
        };
        let reader =
            thread::Builder::new().spawn_scoped(scope, move || diagnostic_prefix(errors))?;
        let writer =
            thread::Builder::new().spawn_scoped(scope, move || input.write_all(source).is_ok())?;
        let mut stdout = Vec::new();
        match report {
            Report::Capture => {
                output.read_to_end(&mut stdout)?;
            }
            Report::Discard => {
                io::copy(&mut output, &mut io::sink())?;
            }
        }
        let sent = writer
            .join()
            .map_err(|_| io::Error::other("SDK input interrupted"))?;
        let stderr = reader
            .join()
            .map_err(|_| io::Error::other("SDK diagnostics interrupted"))??;
        Ok((sent, stdout, stderr))
    });
    // Reap even on a pipe error. A broken input transfer still carries the
    // builder's exit status and diagnostic, but never authorizes publication.
    let status = child.wait()?;
    let (sent, stdout, stderr) = transfer?;
    Ok((
        sent,
        Output {
            status,
            stdout,
            stderr,
        },
    ))
}

#[cfg(test)]
mod tests;
