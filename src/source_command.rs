//! Single-file command-line programs (`docs/TEXT-TOOLKIT-V1.md`).
//!
//! A single `.spx` file whose module permits are a nonempty subset of
//! [`EFFECTS`] is a command-line program. `semaprax run` and
//! `semaprax build --target native` give it the arguments after `--` (or the
//! built program's argv), publish each completed write to stdout and stderr at
//! once ([`ProgramOutput`]), grant `file_read_text` read-only access below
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

/// The most bytes a single-file run reads: its arguments and standard input
/// together. The profile's own limit, on the interpreter and in native C11;
/// the Project command profiles keep `command_io_ops::MAX_INPUT_BYTES`.
pub const INPUT_BYTES: usize = 16_777_216;

/// The most bytes a single-file run writes to stdout and stderr together, on
/// the interpreter, in native C11 and in its Web package. The Project command
/// profiles and the text-toolkit-v1 module keep `command_io_ops::MAX_OUTPUT_BYTES`.
pub const OUTPUT_BYTES: usize = 16_777_216;

/// The way out for a `main` that returned its answer where a status is due.
pub const EXIT_STATUS_HELP: &str = "in a file that prints or has another effect the value of \
     `main` is the exit status: end `main` with `0`, and print a result with \
     `println(string_from_i64(value));`";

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

/// Where a run puts each write as soon as the program has made it
/// (`docs/PRINTLN-V1.md`, "When output appears").
pub trait ProgramOutput {
    /// Take the bytes of one completed write. `false` ends the run; the sink
    /// keeps the reason for its owner.
    fn publish(&mut self, to_stderr: bool, bytes: &[u8]) -> bool;
}

/// The sink of one run. It borrows nothing itself, so only the reference has a
/// lifetime, which shortens wherever the run is handed on.
pub type ProgramSink<'a> = &'a mut (dyn ProgramOutput + 'static);

/// Why the staged output of a failed `test` or `--json` run is not shown.
pub(crate) const UNPUBLISHED_REASON: &str = "a failed run publishes no output";

/// The line that follows the failure report of a run whose output was
/// published as it was written, or `None` when it had written nothing. Native
/// C11 prints the same text (`src/codegen/native_output_stream.rs`).
pub fn published_output(stdout: &[u8], stderr: &[u8]) -> Option<String> {
    Some(format!(
        "  published before the failure: {} of output",
        output_size(stdout, stderr)?
    ))
}

/// The same line for a run which had staged its output and publishes none.
pub fn unpublished_output(stdout: &[u8], stderr: &[u8]) -> Option<String> {
    Some(format!(
        "  not published: {} of output; {UNPUBLISHED_REASON}",
        output_size(stdout, stderr)?
    ))
}

/// The lines and bytes of both channels, or `None` for no output.
fn output_size(stdout: &[u8], stderr: &[u8]) -> Option<String> {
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
        "{lines} line{} ({bytes} byte{})",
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
/// it admits the permits `fs.write`, `process.environment.read` and
/// `random.read`, the two writes of a whole file, the three reads of the
/// environment snapshot and the two draws of host randomness.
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

/// Permit beside `network.http` that restricts an invocation to recorded
/// exchanges. It grants nothing.
pub const RECORDED_HTTPS_EFFECT: &str = crate::source_verify::provider_mode::HTTP_RECORDED;

/// Check the provider requirements of a single-file HTTPS run before anything
/// is dispatched. `fixture` says whether the host selected a recorded provider.
/// This route supplies no pinned clock and no isolated file state.
pub fn validate_https_provider(permits: &[String], fixture: bool) -> Result<(), Diagnostic> {
    let permitted = |name: &str| permits.iter().any(|effect| effect == name);
    for marker in ["clock.pinned", "fs.isolated"] {
        if permitted(marker) {
            return Err(Diagnostic::io(
                "SPX-E164",
                format!("single-file HTTPS has no provider that satisfies `{marker}`"),
            ));
        }
    }
    if !permitted(RECORDED_HTTPS_EFFECT) {
        return Ok(());
    }
    if !permitted("network.http") {
        return Err(Diagnostic::io(
            "SPX-E164",
            "`network.http.recorded` restricts `network.http`, which the module does not permit",
        )
        .with_help("permit `network.http` as well; the restriction alone grants nothing"));
    }
    if !fixture {
        return Err(Diagnostic::io(
            "SPX-E164",
            "`network.http.recorded` requires a recorded HTTPS provider, and none is selected",
        )
        .with_help(
            "give the run both --allow-https HOST[:PORT] and --https-fixture FILE; it never falls back to live HTTPS",
        ));
    }
    Ok(())
}

/// Single-file HTTPS has no filesystem, stdin, process, clock or POST authority.
/// The provider of a caller is not known here, so a program that still carries
/// a provider requirement is refused. The CLI checks its own selection with
/// [`validate_https_provider`] first.
pub fn validate_https_get(program: &ResolvedProgram) -> Result<(), Diagnostic> {
    validate_https_provider(&program.permits, false)?;
    if !program
        .permits
        .iter()
        .any(|effect| effect == "network.http")
        || program.permits.iter().any(|effect| {
            !matches!(
                effect.as_str(),
                "network.http" | "process.stdout.write" | "process.stderr.write"
            )
        })
    {
        return Err(authority_error(
            "--allow-https requires network.http and permits only stdout and stderr alongside it",
        ));
    }
    validate_authority_inner(program, true, true, false, false)
}

pub(crate) const HTTPS_REDIRECT_REFUSAL: &str = "`https_get_redirect` runs only in the hosted interpreter and in `semaprax run` without `--native`; this target has no redirect-control adapter";
pub(crate) const HTTPS_PUBLIC_REFUSAL: &str = "`https_get_public` runs only in the hosted interpreter and in `semaprax run` without `--native`; this target has no public-destination adapter";

/// Refuse a target without a redirect-control or public-destination adapter
/// before it emits anything, rather than running the call under that target's
/// fixed policy. The first such call the walk visits selects the message.
pub(crate) fn refuse_https_redirect(program: &ResolvedProgram) -> Result<(), Diagnostic> {
    let functions = program.functions.iter().chain(
        program
            .function_instances
            .iter()
            .map(|instance| &instance.function),
    );
    let mut refusal = None;
    for function in functions {
        crate::hir::function_value::walk(function, |expression| {
            if let ResolvedExprKind::HostCommandCall(call) = &expression.kind {
                refusal = refusal.or(match call.operation {
                    ResolvedHostCommandOperation::HttpsGetRedirect => Some(HTTPS_REDIRECT_REFUSAL),
                    ResolvedHostCommandOperation::HttpsGetPublic => Some(HTTPS_PUBLIC_REFUSAL),
                    _ => None,
                });
            }
        });
    }
    match refusal {
        Some(message) => Err(Diagnostic::io("SPX-B103", message)),
        None => Ok(()),
    }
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
    // Only validate_https_get selects a program with this permit.
    let https = program
        .permits
        .iter()
        .any(|permit| permit == "network.http");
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
                let base = if https {
                    match call.operation {
                        ResolvedHostCommandOperation::HttpsGet
                        | ResolvedHostCommandOperation::HttpsGetRedirect
                        | ResolvedHostCommandOperation::HttpsGetPublic
                        | ResolvedHostCommandOperation::StderrWrite => true,
                        ResolvedHostCommandOperation::StdoutAppend
                        | ResolvedHostCommandOperation::StderrAppend => false,
                        _ => {
                            return Err(authority_error(
                                "single-file HTTPS permits only GET and output",
                            ));
                        }
                    }
                } else {
                    matches!(
                        call.operation,
                        ResolvedHostCommandOperation::ArgsLen
                            | ResolvedHostCommandOperation::ClockRead
                            | ResolvedHostCommandOperation::ArgUtf8
                            | ResolvedHostCommandOperation::StderrWrite
                    )
                };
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
                            | ResolvedHostCommandOperation::HostRandomBytes
                            | ResolvedHostCommandOperation::HostUuidV4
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
