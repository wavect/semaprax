//! Hands a finished event sequence to a checked program as its stdin snapshot.
//!
//! `docs/TERMINAL-EVENTS-V1.md` owns the format. The program receives bytes,
//! never the terminal handle, so this seam adds no operation and no authority.

use super::{Decoder, Error, Event, Key};
use crate::diagnostic::Diagnostic;
use crate::hir::ResolvedProgram;
use crate::hosted_interpreter::{
    execute_source_command_with_stdin, CommandSteps, HostedSourceCommand,
};

/// The first line of every transcript.
pub const TRANSCRIPT_HEADER: &str = "semaprax.terminal-events.v1\n";

/// Why a program did not run on a terminal transcript.
#[derive(Debug)]
pub enum RunError {
    /// The decoder failed, has not ended or has already given events away.
    Input(Error),
    /// The module does not permit `process.stdin.read`, or permits an effect
    /// other than that one and the two output channels.
    Authority,
    /// The ordinary command admission refused the program or its options.
    Refused(Vec<Diagnostic>),
}

impl Decoder {
    /// Encode the complete sequence. Refuses a failed or unfinished decoder,
    /// and one whose events were partly consumed, so that a program never
    /// takes a partial sequence for a whole one.
    pub fn into_transcript(self) -> Result<Vec<u8>, Error> {
        if let Some(error) = self.error {
            return Err(error);
        }
        if !self.ended || self.ready.len() != self.events {
            return Err(Error::Incomplete);
        }
        let mut output = TRANSCRIPT_HEADER.as_bytes().to_vec();
        for event in &self.ready {
            encode(event, &mut output);
        }
        Ok(output)
    }
}

/// One record: a tag byte, the decimal payload length, `:`, payload, newline.
pub(super) fn encode(event: &Event, output: &mut Vec<u8>) {
    let (tag, payload) = match event {
        Event::Key(Key::Character(character)) => (b'c', character.to_string()),
        Event::Key(Key::Control(letter)) => (b't', letter.to_string()),
        Event::Key(Key::Up) => (b'u', String::new()),
        Event::Key(Key::Down) => (b'd', String::new()),
        Event::Key(Key::Left) => (b'l', String::new()),
        Event::Key(Key::Right) => (b'r', String::new()),
        Event::Key(Key::Enter) => (b'n', String::new()),
        Event::Key(Key::Backspace) => (b'b', String::new()),
        Event::Key(Key::Escape) => (b'x', String::new()),
        Event::Paste(text) => (b'p', text.clone()),
        Event::Reply(sequence) => (b'q', sequence.clone()),
        Event::Resize { rows, columns } => (b'z', format!("{rows}x{columns}")),
        Event::End => (b'e', String::new()),
    };
    output.push(tag);
    output.extend_from_slice(payload.len().to_string().as_bytes());
    output.push(b':');
    output.extend_from_slice(payload.as_bytes());
    output.push(b'\n');
}

/// Run a single-file command on a finished decoder. The program gets the
/// transcript as standard input and no arguments, files, clock, environment,
/// network, process or terminal. Its output is returned, not written.
pub fn run_program(
    program: &ResolvedProgram,
    input: Decoder,
    steps: CommandSteps,
) -> Result<HostedSourceCommand, RunError> {
    use crate::command_io_ops::{STDERR_WRITE_EFFECT, STDIN_READ_EFFECT, STDOUT_WRITE_EFFECT};
    let admitted = [STDIN_READ_EFFECT, STDERR_WRITE_EFFECT, STDOUT_WRITE_EFFECT];
    if !crate::source_command::reads_stdin(&program.permits)
        || !program
            .permits
            .iter()
            .all(|effect| admitted.contains(&effect.as_str()))
    {
        return Err(RunError::Authority);
    }
    let transcript = input.into_transcript().map_err(RunError::Input)?;
    execute_source_command_with_stdin(
        program,
        program.entrypoint.as_str(),
        &[],
        &transcript,
        None,
        None,
        steps,
    )
    .map_err(RunError::Refused)
}
