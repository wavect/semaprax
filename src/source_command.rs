//! Single-file command-line programs (`docs/TEXT-TOOLKIT-V1.md`).
//!
//! A single `.spx` file whose module permits are a nonempty subset of
//! [`EFFECTS`] is a command-line program. `semaprax run` and `semaprax build --target native` give it the
//! arguments after `--` (or the built program's argv), stage stdout and
//! stderr until `main` settles, grant `file_read_text` read-only access below
//! the invocation directory when it permits `fs.read`, and use `main`'s `i64`
//! result as the process exit status. With `clock.read` they also supply the
//! time of the invocation, and with `process.stdin.read` one bounded snapshot
//! of standard input for `stdin_read`. No other authority is reachable.
//!
//! One rule decides what `run` does with the value of `main`: a file with any
//! permit, written or implied by a `println`, is a command and the value is
//! its exit status; a file without a permit is a calculation and the value
//! is printed. A Project keeps its own selection ([`selects`]), where a
//! module that permits exactly `process.stdout.write` ([`prints_only`]) is
//! not a command-line program.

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

/// The way out for a `main` that returned its answer where a status is due.
pub const EXIT_STATUS_HELP: &str = "in a file that prints or has another effect the value of \
     `main` is the exit status: end `main` with `0`, and print a result with \
     `println(string_from_i64(value));`";

/// What both engines print, before status 2, when standard input does not fit
/// the 65,536 bytes it shares with the arguments or cannot be read.
pub const STDIN_REFUSAL: &str =
    "SEMAPRAX single-file command: stdin and arguments must be at most 65536 bytes together";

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

/// Whether a single file's permits select the command-line profile: any
/// permit does, written or implied by a `println`. Such a file is a command
/// and the value of `main` is its exit status; a file without a permit is a
/// calculation, whose value is printed.
pub fn selects_single_file(permits: &[String]) -> bool {
    !permits.is_empty() && permits.iter().all(|effect| admits_single_file(effect))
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

/// Whether module permits are exactly `process.stdout.write`. A Project does
/// not select the command-line profile for such a module; a single file is a
/// command like any other file with a permit.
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
                    return Err(authority_error(format!(
                        "`{}` is outside the command-line profile; read files with `file_read_text`",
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
