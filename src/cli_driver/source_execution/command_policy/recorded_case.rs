//! `semaprax test <file.spx> --from-recording <recording.json>`: the recorded
//! run as a test on declared inputs, printed to append to the file.
use super::recording::Recording;
use super::{checked_with_text, report};
use semaprax::declared_inputs::{case_from_recording_with_clock_reads, RecordedRun};
use semaprax::interpreter::command_journal::JournalCall;
use std::path::Path;

const DEFAULT_NAME: &str = "test_recorded";

fn refuse(message: &str) -> u8 {
    eprintln!("no test case can state this recording: {message}");
    1
}

pub(crate) fn print_case(args: &[String]) -> Result<(), u8> {
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    let (source, recording, name) = match words.as_slice() {
        [source, "--from-recording", recording] => (source, recording, DEFAULT_NAME),
        [source, "--from-recording", recording, "--name", name] => (source, recording, *name),
        _ => {
            eprintln!("usage: semaprax test <file.spx> --from-recording <recording.json> [--name test_<name>]");
            return Err(2);
        }
    };
    let path = Path::new(source);
    let mut recording = Recording::read(Path::new(recording))?;
    let returned = match recording.result["outcome"].as_str() {
        Some("true") => true,
        Some("false") => false,
        _ => {
            return Err(refuse(
                "the recorded run did not return, and a test passes only by returning",
            ))
        }
    };
    let mut run = RecordedRun {
        entry: recording.result["entry"]
            .as_str()
            .unwrap_or_default()
            .to_owned(),
        arguments: std::mem::take(&mut recording.arguments),
        stdin: recording.take_stdin(),
        returned,
        ..RecordedRun::default()
    };
    let mut clock_reads = Vec::new();
    for call in recording.take_calls()? {
        match call {
            JournalCall::StdoutWrite(bytes) => run.stdout.extend(bytes),
            JournalCall::StderrWrite(bytes) => run.stderr.extend(bytes),
            JournalCall::FileRead {
                path,
                result: Ok(bytes),
                ..
            } => run.reads.push((path, bytes)),
            JournalCall::FileRead { .. } => {
                return Err(refuse(
                    "a file read failed, and a declared file is always readable",
                ))
            }
            JournalCall::ClockRead { ms } => clock_reads.push(ms),
            JournalCall::ArgsLen | JournalCall::ArgUtf8 { .. } | JournalCall::StdinRead => {}
        }
    }
    if !clock_reads.is_empty() && !recording.grants_clock() {
        return Err(refuse(
            "recording lacks a clock.read grant or has invalid grants",
        ));
    }
    let (_, text) = checked_with_text(path, false)?;
    let case = case_from_recording_with_clock_reads(
        &text,
        path,
        name,
        &run,
        recording.max_steps,
        &clock_reads,
    )
    .map_err(|errors| report(&errors, false))?;
    print!("{case}");
    Ok(())
}
