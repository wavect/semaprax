//! Single-file command-line programs (`docs/TEXT-TOOLKIT-V1.md`).
//!
//! A single `.spx` file whose module permits are a nonempty subset of
//! [`EFFECTS`] other than exactly `process.stdout.write` is a command-line
//! program. `semaprax run` and `semaprax build --target native` give it the
//! arguments after `--` (or the built program's argv), stage stdout and
//! stderr until `main` settles, grant `file_read_text` read-only access below
//! the invocation directory when it permits `fs.read`, and use `main`'s `i64`
//! result as the process exit status. With `clock.read` they also supply the
//! time of the invocation, and with `process.stdin.read` one bounded snapshot
//! of standard input for `stdin_read`. No other authority is reachable.
//!
//! A file whose only permit is `process.stdout.write` ([`prints_only`]) runs
//! in the same profile and keeps the result behavior of a program without
//! permits: the output, then `main`'s value on its own line, and status 0.

use crate::diagnostic::Diagnostic;
use crate::hir::{ResolvedExpr, ResolvedExprKind, ResolvedHostCommandOperation, ResolvedProgram};

/// The sorted authority a command-line program may permit. A single file may
/// also permit the clock ([`admits`]); the frozen Project profiles may not.
pub(crate) const EFFECTS: [&str; 4] = [
    crate::string_ops::FILE_READ_TEXT_EFFECT,
    crate::command_io_ops::ARGS_READ_EFFECT,
    crate::command_io_ops::STDERR_WRITE_EFFECT,
    crate::host_io_ops::STDOUT_WRITE_EFFECT,
];

/// The exit status range `main` may return.
pub const EXIT_STATUS_RANGE: std::ops::RangeInclusive<i64> = 0..=255;

/// The most bytes a single-file run reads: its arguments and standard input
/// together. The profile's own limit, on the interpreter and in native C11;
/// the Project command profiles keep `command_io_ops::MAX_INPUT_BYTES`.
pub const INPUT_BYTES: usize = 16_777_216;

/// The most bytes a single-file run writes to stdout and stderr together, on
/// the interpreter, in native C11 and in its Web package. The Project command
/// profiles and the text-toolkit-v1 module keep `command_io_ops::MAX_OUTPUT_BYTES`.
pub const OUTPUT_BYTES: usize = 16_777_216;

/// What both engines print, before status 2, when standard input does not fit
/// the [`INPUT_BYTES`] it shares with the arguments or cannot be read.
pub const STDIN_REFUSAL: &str =
    "SEMAPRAX single-file command: stdin and arguments must be at most 16777216 bytes together";

/// What both engines print, before status 2, for arguments over the limit.
pub const ARGUMENTS_REFUSAL: &str =
    "SEMAPRAX single-file command arguments must be UTF-8 and at most 16777216 bytes";

/// The plain sentence of `semaprax.command-output.v1/1` in a single-file run.
pub const OUTPUT_MEANING: &str =
    "one run may write at most 16777216 bytes to stdout and stderr together";

/// Why the staged output of a failed run is not shown
/// (`docs/BOUNDED-STDOUT-TRANSCRIPT-V1.md`, success-only publication).
pub(crate) const UNPUBLISHED_REASON: &str = "a failed run publishes no output";

/// The most lines of each channel that follow a failure report.
pub(crate) const UNPUBLISHED_LINES: usize = 20;

/// What a failed run had staged. It is never written to stdout; a person sees
/// its last lines on stderr, marked, and `--json` has it in its own field.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Unpublished {
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

impl Unpublished {
    /// `None` when the run had staged nothing.
    pub fn new(stdout: Vec<u8>, stderr: Vec<u8>) -> Option<Self> {
        (!stdout.is_empty() || !stderr.is_empty()).then_some(Self { stdout, stderr })
    }

    /// The lines that follow the failure report. Native C11 prints the same
    /// bytes (`src/codegen/native_host_output.rs`).
    pub fn report(&self) -> Vec<u8> {
        let channels = [("stdout", &self.stdout), ("stderr", &self.stderr)];
        let counts = channels.map(|(_, channel)| line_count(channel));
        let (lines, bytes) = (counts[0] + counts[1], self.stdout.len() + self.stderr.len());
        let plural = |count: usize| if count == 1 { "" } else { "s" };
        let mut text = format!(
            "  not published: {lines} line{} ({bytes} byte{}) of output; {UNPUBLISHED_REASON}\n",
            plural(lines),
            plural(bytes)
        )
        .into_bytes();
        for ((name, channel), count) in channels.into_iter().zip(counts) {
            if count == 0 {
                continue;
            }
            if count > UNPUBLISHED_LINES {
                let earlier = count - UNPUBLISHED_LINES;
                text.extend(
                    format!(
                        "  unpublished {name}: ({earlier} earlier line{} not shown)\n",
                        plural(earlier)
                    )
                    .bytes(),
                );
            }
            let ended = channel.strip_suffix(b"\n").unwrap_or(channel);
            let mut last: Vec<&[u8]> = ended
                .rsplit(|byte| *byte == b'\n')
                .take(UNPUBLISHED_LINES)
                .collect();
            last.reverse();
            for line in last {
                text.extend(format!("  unpublished {name}: ").bytes());
                text.extend(line);
                text.push(b'\n');
            }
        }
        text
    }

    /// The field `unpublished` of a `--json` report, with its leading comma.
    pub fn json_field(&self) -> String {
        format!(
            ",\"unpublished\":{{\"stdout\":{},\"stderr\":{}}}",
            serde_json::to_string(&self.stdout).expect("bytes serialize"),
            serde_json::to_string(&self.stderr).expect("bytes serialize")
        )
    }
}

/// Text after the last line break is a line too.
fn line_count(channel: &[u8]) -> usize {
    channel.iter().filter(|byte| **byte == b'\n').count()
        + usize::from(channel.last().is_some_and(|byte| *byte != b'\n'))
}

/// The route that works, for a single file whose host operations fall outside
/// the command-line profile.
pub(crate) const PROFILE_HELP: &str =
    "`semaprax run <file>` and `run <file> --native` run a single \
     file whose permits are among `fs.read`, `process.args.read`, `process.stdin.read`, \
     `process.stderr.write`, `process.stdout.write` and `clock.read`; any other host operation \
     needs a Project whose manifest selects its profile";

/// The command-line effects and the clock.
pub(crate) fn admits(effect: &str) -> bool {
    EFFECTS.contains(&effect) || effect == crate::clock_ops::EFFECT
}

/// Whether a single file may permit `effect` in the command-line profile:
/// [`admits`], and the snapshot of standard input that `stdin_read` returns.
/// The parser's repeated-write rewrite uses the same set; it acts only where
/// a function named `main` prints.
pub(crate) fn admits_single_file(effect: &str) -> bool {
    admits(effect) || effect == crate::command_io_ops::STDIN_READ_EFFECT
}

/// Whether a single file's permits select the command-line profile.
pub fn selects_single_file(permits: &[String]) -> bool {
    !permits.is_empty()
        && !prints_only(permits)
        && permits.iter().all(|effect| admits_single_file(effect))
}

/// Whether a single file reads the snapshot of standard input.
pub fn reads_stdin(permits: &[String]) -> bool {
    permits
        .iter()
        .any(|effect| effect == crate::command_io_ops::STDIN_READ_EFFECT)
}

/// Whether module permits select the command-line profile of a Project.
pub(crate) fn selects(permits: &[String]) -> bool {
    !permits.is_empty()
        && !prints_only(permits)
        && permits
            .iter()
            .all(|effect| EFFECTS.contains(&effect.as_str()))
}

/// Whether module permits are exactly `process.stdout.write`: a program that
/// prints. It takes no arguments and prints `main`'s result after its output.
pub fn prints_only(permits: &[String]) -> bool {
    permits == [crate::host_io_ops::STDOUT_WRITE_EFFECT]
}

/// Whether a single file runs in the command-line profile on both engines.
pub fn runs_as_command(permits: &[String]) -> bool {
    selects_single_file(permits) || prints_only(permits)
}

/// Project v28 is explicitly selected by its table profile. It preserves
/// v26's capability inventory; the larger resource envelope grants no new
/// authority and does not require unused argv or file access.
pub(crate) fn selects_resource_output(permits: &[String]) -> bool {
    selects(permits)
}

/// Authenticate the complete authority of a command-line program before any
/// hosted or native work: permits, per-function effects, and every reachable
/// host operation.
pub(crate) fn validate_authority(program: &ResolvedProgram) -> Result<(), Diagnostic> {
    validate_authority_inner(program, selects(&program.permits), false, false)
}

/// Authenticate a single-file program. Beyond [`validate_authority`], which
/// Project v26 keeps, it admits files that only print, the status-bearing
/// output appends that repeated writes become, and `stdin_read`.
pub(crate) fn validate_single_file_authority(program: &ResolvedProgram) -> Result<(), Diagnostic> {
    validate_authority_inner(program, runs_as_command(&program.permits), true, true)
}

/// Authenticate the additive Project-v28 source command. It retains v26's
/// authority inventory and admits only the two status-bearing output append
/// operations; profile-specific capacity/provenance checks remain in the
/// selected native emitter.
pub(crate) fn validate_resource_output_authority(
    program: &ResolvedProgram,
) -> Result<(), Diagnostic> {
    validate_authority_inner(
        program,
        selects_resource_output(&program.permits),
        true,
        false,
    )
}

fn validate_authority_inner(
    program: &ResolvedProgram,
    selected: bool,
    appends: bool,
    stdin: bool,
) -> Result<(), Diagnostic> {
    if !selected {
        return Err(authority_error(
            "module permits must be a subset of `fs.read`, `process.args.read`, `process.stderr.write`, and `process.stdout.write`; a single file may also permit `clock.read` and `process.stdin.read`",
        ));
    }
    if !program.interfaces.is_empty() {
        return Err(authority_error("interfaces and imports are not admitted"));
    }
    let functions = program.functions.iter().chain(
        program
            .function_instances
            .iter()
            .map(|instance| &instance.function),
    );
    for function in functions {
        if let Some(effect) = function
            .effects
            .iter()
            .find(|effect| !program.permits.contains(effect))
        {
            return Err(authority_error(format!(
                "function `{}` uses `{effect}` outside the module permits",
                function.id
            )));
        }
        let mut pending: Vec<&ResolvedExpr> = vec![&function.body];
        pending.extend(function.requires.iter().chain(&function.ensures));
        while let Some(expression) = pending.pop() {
            if let ResolvedExprKind::HostCommandCall(call) = &expression.kind {
                let base = matches!(
                    call.operation,
                    ResolvedHostCommandOperation::ArgsLen
                        | ResolvedHostCommandOperation::ClockRead
                        | ResolvedHostCommandOperation::ArgUtf8
                        | ResolvedHostCommandOperation::StderrWrite
                );
                let append = matches!(
                    call.operation,
                    ResolvedHostCommandOperation::StdoutAppend
                        | ResolvedHostCommandOperation::StderrAppend
                );
                if append && !appends {
                    return Err(authority_error(format!(
                        "`{}` is outside the source-command.v1 profile, which writes once per path; select source-command.resource-output.v1 for repeated writes",
                        crate::command_io_ops::name(call.operation)
                    )));
                }
                let snapshot = stdin && call.operation == ResolvedHostCommandOperation::StdinRead;
                if !base && !append && !snapshot {
                    let route = if matches!(
                        call.operation,
                        ResolvedHostCommandOperation::StdinStreamOpen
                            | ResolvedHostCommandOperation::StdinStreamNext
                    ) {
                        "read standard input whole with `stdin_read`, or select a streaming command profile in a Project"
                    } else {
                        "read files with `file_read_text`"
                    };
                    return Err(authority_error(format!(
                        "`{}` is outside the command-line profile; {route}",
                        crate::command_io_ops::name(call.operation)
                    )));
                }
            }
            crate::hir::push_resolved_expression_children_in_authored_order(
                expression,
                &mut pending,
            );
        }
    }
    Ok(())
}

fn authority_error(message: impl Into<String>) -> Diagnostic {
    Diagnostic::io(
        "SPX-T273",
        format!(
            "single-file command-line program authority mismatch: {}",
            message.into()
        ),
    )
}

#[cfg(test)]
mod unpublished_tests {
    use super::Unpublished;

    #[test]
    fn a_report_quotes_the_last_lines_of_each_channel() {
        assert_eq!(Unpublished::new(Vec::new(), Vec::new()), None);
        let stdout: String = (0..23).map(|n| format!("{n}\n")).collect();
        let output = Unpublished::new((stdout + "\n").into_bytes(), b"e".to_vec()).unwrap();
        let text = String::from_utf8(output.report()).unwrap();
        let lines: Vec<_> = text.lines().collect();
        assert_eq!(
            lines[..3],
            [
                "  not published: 25 lines (61 bytes) of output; a failed run publishes no output",
                "  unpublished stdout: (4 earlier lines not shown)",
                "  unpublished stdout: 4",
            ]
        );
        assert_eq!(
            lines[20..],
            [
                "  unpublished stdout: 22",
                "  unpublished stdout: ",
                "  unpublished stderr: e"
            ]
        );
        assert_eq!(
            Unpublished::new(b"a".to_vec(), Vec::new())
                .unwrap()
                .json_field(),
            ",\"unpublished\":{\"stdout\":[97],\"stderr\":[]}"
        );
    }
}
