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

/// The line that follows the failure report of a run which had staged output,
/// or `None` when it had staged nothing. Native C11 prints the same text
/// (`src/codegen/native_source_command.rs`).
pub fn unpublished_output(stdout: &[u8], stderr: &[u8]) -> Option<String> {
    let bytes = stdout.len() + stderr.len();
    if bytes == 0 {
        return None;
    }
    // Text after the last line break is a line too.
    let lines = [stdout, stderr].map(|channel| {
        channel.iter().filter(|byte| **byte == b'\n').count()
            + usize::from(channel.last().is_some_and(|byte| *byte != b'\n'))
    });
    let lines = lines[0] + lines[1];
    let plural = |count: usize| if count == 1 { "" } else { "s" };
    Some(format!(
        "  not published: {lines} line{} ({bytes} byte{}) of output; {UNPUBLISHED_REASON}",
        plural(lines),
        plural(bytes)
    ))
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
    validate_authority_inner(program, selects(&program.permits), false, false, false)
}

/// Authenticate a single-file program. Beyond [`validate_authority`], which
/// Project v26 keeps, it admits files that only print, the status-bearing
/// output appends that repeated writes become, and `stdin_read`.
pub(crate) fn validate_single_file_authority(program: &ResolvedProgram) -> Result<(), Diagnostic> {
    validate_authority_inner(
        program,
        runs_as_command(&program.permits),
        true,
        true,
        false,
    )
}

/// Authenticate a single-file program of a run whose flags grant a directory
/// or a variable (`source_grants`). Beyond [`validate_single_file_authority`]
/// it admits the permits `fs.write` and `process.environment.read`, the two
/// writes of a whole file and the three reads of the environment snapshot.
/// The flags themselves are checked by `source_grants::refusal`.
pub(crate) fn validate_granted_authority(program: &ResolvedProgram) -> Result<(), Diagnostic> {
    let selected =
        runs_as_command(&program.permits) || crate::source_grants::selects(&program.permits);
    validate_authority_inner(program, selected, true, true, true)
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
        false,
    )
}

fn validate_authority_inner(
    program: &ResolvedProgram,
    selected: bool,
    appends: bool,
    stdin: bool,
    granted: bool,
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
                let grant = granted
                    && matches!(
                        call.operation,
                        ResolvedHostCommandOperation::FileWriteNew
                            | ResolvedHostCommandOperation::FileWriteAtomic
                            | ResolvedHostCommandOperation::EnvLen
                            | ResolvedHostCommandOperation::EnvNameUtf8
                            | ResolvedHostCommandOperation::EnvValueUtf8
                    );
                if !base && !append && !snapshot && !grant {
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
