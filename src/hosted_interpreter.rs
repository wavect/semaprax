//! Hosted execution seam for the bounded, success-published stdout transcript.
//!
//! This is intentionally separate from `semaprax.interpret.v1`, whose closed
//! profile remains effect-free. The returned transcript is sealed only when
//! the invocation returns successfully; every failure outcome carries empty
//! bytes.

pub mod flow;
pub mod terminal_events;

use crate::diagnostic::Diagnostic;
use crate::environment_snapshot::EnvironmentSnapshot;
use crate::hir::ResolvedProgram;
use crate::interpreter::{CommandEvaluation, HostedExtras, ResolvedEvaluation};
use crate::network_provider::NetworkProvider;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HostedStdoutTranscript {
    pub evaluation: ResolvedEvaluation,
    pub transcript: Vec<u8>,
}

pub fn execute_stdout_transcript(
    program: &ResolvedProgram,
    entry_id: &str,
    max_steps: usize,
) -> Result<HostedStdoutTranscript, Vec<Diagnostic>> {
    crate::host_io_ops::validate_stdout_profile_authority(program)
        .map_err(|diagnostic| vec![diagnostic])?;
    let (evaluation, transcript) =
        crate::interpreter::evaluate_resolved_stdout_transcript(program, entry_id, max_steps)?;
    Ok(HostedStdoutTranscript {
        evaluation,
        transcript,
    })
}

/// Immutable, invocation-owned host input for Language Command I/O v1.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct HostedCommandInput {
    /// Exact arguments excluding `argv[0]`.
    pub arguments: Vec<String>,
    /// Exact arbitrary stdin bytes.
    pub stdin: Vec<u8>,
}

/// Immutable, caller-injected input for Environment I/O v1. The optional
/// snapshot keeps invocation itself authority-free; an environment operation
/// reports its checked authority-denied language status when it is absent.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct HostedEnvironmentCommandInput {
    pub command: HostedCommandInput,
    pub environment: Option<EnvironmentSnapshot>,
}

/// Settled hosted command result. Both transcripts are empty unless the
/// language entry returned a bool.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HostedCommandResult {
    pub evaluation: CommandEvaluation,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

/// Execute the exact selected zero-argument bool command against injected
/// input. This seam has no ambient argv, stdin, stdout, stderr, filesystem, or
/// process authority.
pub fn execute_language_command(
    program: &ResolvedProgram,
    entry_id: &str,
    input: &HostedCommandInput,
    max_steps: usize,
) -> Result<HostedCommandResult, Vec<Diagnostic>> {
    let (evaluation, stdout, stderr) = crate::interpreter::evaluate_resolved_language_command(
        program,
        entry_id,
        &input.arguments,
        &input.stdin,
        max_steps,
    )?;
    Ok(HostedCommandResult {
        evaluation,
        stdout,
        stderr,
    })
}

pub use crate::interpreter::hosted_batch::{
    execute_language_command_batch, HostedBatchItem, HostedBatchLimits, HostedBatchResult,
    HostedBatchStop,
};
/// Explicit limits and redacted observations for the hosted command lane.
pub use crate::interpreter::hosted_budget::{
    BudgetEvent, BudgetFailure, BudgetFailureKind, CommandEffect, CommandEffectLimits, EffectLimit,
    HostedBudgetObservation, HostedCommandBudget,
};

/// The ordinary settled command result plus its invocation-local budget evidence.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HostedBudgetedCommandResult {
    pub entry_id: String,
    pub completed: bool,
    pub command: HostedCommandResult,
    pub budget: HostedBudgetObservation,
}

/// Explicit release rules for settled hosted transcripts. Limits count bytes,
/// and are checked at settlement, not while the interpreter stages output.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct HostedPublicationPolicy {
    pub allow_stdout: bool,
    pub allow_stderr: bool,
    pub max_stdout_bytes: Option<usize>,
    pub max_stderr_bytes: Option<usize>,
    pub max_total_bytes: Option<usize>,
}

/// Stable, content-free reason that neither transcript was released.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HostedPublicationFailure {
    StdoutDenied,
    StderrDenied,
    StdoutLimit,
    StderrLimit,
    TotalLimit,
    TotalOverflow,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HostedPolicyCommandResult {
    pub result: HostedBudgetedCommandResult,
    pub publication_failure: Option<HostedPublicationFailure>,
}

/// Apply caller-selected publication rules after normal command settlement.
/// A refusal clears both channels and never overrides an earlier failure.
pub fn execute_language_command_with_publication_policy(
    program: &ResolvedProgram,
    entry_id: &str,
    input: &HostedCommandInput,
    max_steps: usize,
    budget: HostedCommandBudget,
    policy: &HostedPublicationPolicy,
) -> Result<HostedPolicyCommandResult, Vec<Diagnostic>> {
    let result = execute_language_command_budgeted(program, entry_id, input, max_steps, budget)?;
    Ok(settle_publication(result, policy))
}

pub(crate) fn settle_publication(
    mut result: HostedBudgetedCommandResult,
    policy: &HostedPublicationPolicy,
) -> HostedPolicyCommandResult {
    let mut publication_failure = None;
    if result.completed {
        let out = result.command.stdout.len();
        let err = result.command.stderr.len();
        publication_failure = if !policy.allow_stdout && out != 0 {
            Some(HostedPublicationFailure::StdoutDenied)
        } else if !policy.allow_stderr && err != 0 {
            Some(HostedPublicationFailure::StderrDenied)
        } else if policy.max_stdout_bytes.is_some_and(|max| out > max) {
            Some(HostedPublicationFailure::StdoutLimit)
        } else if policy.max_stderr_bytes.is_some_and(|max| err > max) {
            Some(HostedPublicationFailure::StderrLimit)
        } else if let Some(total) = out.checked_add(err) {
            policy
                .max_total_bytes
                .filter(|max| total > *max)
                .map(|_| HostedPublicationFailure::TotalLimit)
        } else {
            Some(HostedPublicationFailure::TotalOverflow)
        };
        if publication_failure.is_some() {
            result.command.stdout = Vec::new();
            result.command.stderr = Vec::new();
            result.completed = false;
            result.command.evaluation.outcome =
                crate::interpreter::CommandEvaluationOutcome::GuardError(
                    "hosted command publication denied".to_owned(),
                );
        }
    }
    HostedPolicyCommandResult {
        result,
        publication_failure,
    }
}

/// Execute the same checked command profile with explicitly selected semantic
/// operation limits. The budget adds no authority, and denial publishes no
/// staged transcript. The separate budget observation identifies its failure.
pub fn execute_language_command_budgeted(
    program: &ResolvedProgram,
    entry_id: &str,
    input: &HostedCommandInput,
    max_steps: usize,
    budget: HostedCommandBudget,
) -> Result<HostedBudgetedCommandResult, Vec<Diagnostic>> {
    execute_budgeted(
        program,
        entry_id,
        input,
        max_steps,
        budget,
        HostedExtras::default(),
    )
}

fn execute_budgeted(
    program: &ResolvedProgram,
    entry_id: &str,
    input: &HostedCommandInput,
    max_steps: usize,
    budget: HostedCommandBudget,
    extras: HostedExtras<'_>,
) -> Result<HostedBudgetedCommandResult, Vec<Diagnostic>> {
    let (evaluation, stdout, stderr, budget) =
        crate::interpreter::evaluate_resolved_language_command_budgeted(
            program,
            entry_id,
            &input.arguments,
            &input.stdin,
            max_steps,
            budget,
            extras,
        )?;
    let completed = matches!(
        &evaluation.outcome,
        crate::interpreter::CommandEvaluationOutcome::ReturnedBool(_)
    );
    Ok(HostedBudgetedCommandResult {
        entry_id: entry_id.to_owned(),
        completed,
        command: HostedCommandResult {
            evaluation,
            stdout,
            stderr,
        },
        budget,
    })
}

/// What one policy run may reach or keep beside its input snapshot.
#[derive(Default)]
pub struct HostedCommandAccess<'a> {
    /// Admits a module that permits `fs.read` beside the four command effects.
    pub files: Option<&'a mut crate::filesystem_provider::FileReadAllowlist>,
    /// Separate metadata, listing and single-write grants. The first two admit
    /// a module that permits `fs.read`, the last one `fs.write`. They cannot be
    /// combined with a journal.
    pub updates: Option<&'a mut crate::filesystem_provider::FileUpdates>,
    /// Records every charged operation, or replays a recording.
    pub journal: Option<crate::interpreter::command_journal::CommandJournal>,
    /// The time that `clock_read` returns, in milliseconds since 1970. A module
    /// that permits `clock.read` is refused without it.
    pub clock_ms: Option<i64>,
}

/// Withhold both transcripts of a command that the host stopped.
fn withhold(result: &mut HostedBudgetedCommandResult, reason: &str) {
    result.completed = false;
    result.command.stdout = Vec::new();
    result.command.stderr = Vec::new();
    result.command.evaluation.outcome =
        crate::interpreter::CommandEvaluationOutcome::GuardError(reason.to_owned());
}

/// Execute the command profile with directory-limited file operations, a
/// journal of reads, or both. Every refused operation is a guard failure
/// without a language status and without output, as for a denied channel;
/// `files` and `updates` keep the reason and the counts. A journal that stopped
/// the command keeps its reason as well. A staged write is published last, only
/// after the command, its budget and its publication policy have succeeded.
pub fn execute_language_command_with_access(
    program: &ResolvedProgram,
    entry_id: &str,
    input: &HostedCommandInput,
    max_steps: usize,
    budget: HostedCommandBudget,
    policy: &HostedPublicationPolicy,
    access: HostedCommandAccess<'_>,
) -> Result<HostedPolicyCommandResult, Vec<Diagnostic>> {
    use crate::filesystem_ops::{INVALID_PATH, STATUS_DOMAIN};
    use crate::filesystem_provider::{module_effects, FileProvider, GrantedFiles};
    use crate::interpreter::CommandEvaluationOutcome;
    let HostedCommandAccess {
        mut files,
        mut updates,
        journal,
        clock_ms,
    } = access;
    if updates.is_some() && journal.is_some() {
        return Err(vec![Diagnostic::io(
            "SPX-F101",
            "a command journal covers neither file metadata, listings nor writes",
        )]);
    }
    if let (Some(files), Some(journal)) = (&mut files, &journal) {
        files.follow(journal.clone());
    }
    let inspects = updates.as_ref().is_some_and(|updates| updates.inspects());
    let writes = updates.as_ref().is_some_and(|updates| updates.writes());
    let file_effects = module_effects(files.is_some() || inspects, writes);
    let mut granted;
    let provider = match (files.as_deref_mut(), updates.as_deref_mut()) {
        (reads, Some(updates)) => {
            granted = GrantedFiles { reads, updates };
            Some(&mut granted as &mut dyn FileProvider)
        }
        (Some(files), None) => Some(files as &mut dyn FileProvider),
        (None, None) => None,
    };
    let extras = HostedExtras {
        files: provider,
        file_effects,
        journal: journal.clone(),
        clock_ms,
    };
    let mut result = execute_budgeted(program, entry_id, input, max_steps, budget, extras)?;
    // The evaluator checks the path grammar before it calls a provider.
    if matches!(&result.command.evaluation.outcome,
        CommandEvaluationOutcome::LanguageFailure(status)
            if status.domain_id() == STATUS_DOMAIN && status.code() == INVALID_PATH)
    {
        match (files.as_deref_mut(), updates.as_deref_mut()) {
            (reads, Some(updates)) => updates.deny_path(reads),
            (Some(files), None) => files.deny_path(),
            (None, None) => {}
        }
    }
    if journal.and_then(|journal| journal.stop()).is_some()
        || files.is_some_and(|files| files.denial().is_some())
        || updates
            .as_ref()
            .is_some_and(|updates| updates.denial().is_some())
    {
        withhold(&mut result, "hosted command access denied");
    }
    let mut settled = settle_publication(result, policy);
    if let Some(updates) = updates {
        if !updates.finish(settled.result.completed) {
            withhold(&mut settled.result, "hosted command write not published");
        }
    }
    Ok(settled)
}

/// Execute one Environment I/O v1 command against caller-owned argv, stdin,
/// and an optional immutable environment snapshot.
pub fn execute_environment_command(
    program: &ResolvedProgram,
    entry_id: &str,
    input: &HostedEnvironmentCommandInput,
    max_steps: usize,
) -> Result<HostedCommandResult, Vec<Diagnostic>> {
    let (evaluation, stdout, stderr) =
        crate::interpreter::environment::evaluate_resolved_environment_command(
            program,
            entry_id,
            &input.command.arguments,
            &input.command.stdin,
            input.environment.clone(),
            max_steps,
        )?;
    Ok(HostedCommandResult {
        evaluation,
        stdout,
        stderr,
    })
}

/// Execute the exact selected zero-argument bool command with network
/// authority supplied by `provider`.
///
/// The module's permits must stay within the seven Language Network I/O v1
/// tokens (`network.connect`, `network.read`, `network.write`,
/// `process.args.read`, `process.stdin.read`, `process.stdout.write`,
/// `process.stderr.write`) and include at least one `network.*` token; the
/// reachable operations must satisfy the `NetworkV1` profile. Nothing here
/// grants ambient authority: the only transport is the provider the caller
/// passes, and it is settled (every connection released) before the result is
/// published, on every outcome. Both transcripts are sealed only when the
/// entry returned a bool.
pub fn execute_network_command(
    program: &ResolvedProgram,
    entry_id: &str,
    input: &HostedCommandInput,
    provider: &mut dyn NetworkProvider,
    max_steps: usize,
) -> Result<HostedCommandResult, Diagnostic> {
    let (evaluation, stdout, stderr) =
        crate::interpreter::network::command::evaluate_resolved_network_command(
            program,
            entry_id,
            &input.arguments,
            &input.stdin,
            provider,
            max_steps,
        )?;
    Ok(HostedCommandResult {
        evaluation,
        stdout,
        stderr,
    })
}

/// Execute checked filesystem meaning with explicitly supplied authority.
/// No default root, process filesystem, or rollback of physical effects exists.
pub fn execute_filesystem_command(
    program: &ResolvedProgram,
    entry_id: &str,
    provider: &mut dyn crate::filesystem_provider::FileProvider,
    max_steps: usize,
) -> Result<CommandEvaluation, Diagnostic> {
    crate::interpreter::filesystem::command::evaluate_resolved_filesystem_command(
        program, entry_id, provider, max_steps,
    )
}

/// Execute the additive v2 operation inventory with an explicitly injected provider.
pub fn execute_filesystem_command_v2(
    program: &ResolvedProgram,
    entry_id: &str,
    provider: &mut dyn crate::filesystem_provider::FileProvider,
    max_steps: usize,
) -> Result<CommandEvaluation, Diagnostic> {
    crate::interpreter::filesystem::command::evaluate_profile(
        program,
        entry_id,
        provider,
        max_steps,
        crate::command_io_ops::CommandOperationProfile::FilesystemV2,
    )
}

/// Execute the additive v3 publication-outcome operation inventory with an
/// explicitly injected provider.
pub fn execute_filesystem_command_v3(
    program: &ResolvedProgram,
    entry_id: &str,
    provider: &mut dyn crate::filesystem_provider::FileProvider,
    max_steps: usize,
) -> Result<CommandEvaluation, Diagnostic> {
    crate::interpreter::filesystem::command::evaluate_profile(
        program,
        entry_id,
        provider,
        max_steps,
        crate::command_io_ops::CommandOperationProfile::FilesystemV3,
    )
}

/// Execute a private process command through a caller-supplied provider and
/// immutable parent command/environment input. No ambient process authority.
pub fn execute_process_command(
    program: &ResolvedProgram,
    entry_id: &str,
    input: &HostedEnvironmentCommandInput,
    provider: &mut dyn crate::process_provider::ProcessProvider,
    max_steps: usize,
) -> Result<HostedCommandResult, Vec<Diagnostic>> {
    let (evaluation, stdout, stderr) = crate::interpreter::environment::evaluate_profile(
        program,
        entry_id,
        &input.command.arguments,
        &input.command.stdin,
        input.environment.clone(),
        Some(provider),
        max_steps,
        crate::command_io_ops::CommandOperationProfile::ProcessV1,
    )?;
    Ok(HostedCommandResult {
        evaluation,
        stdout,
        stderr,
    })
}

/// Settled result of a single-file command-line program
/// (`docs/TEXT-TOOLKIT-V1.md`). Both transcripts are empty unless `main`
/// returned; the returned value is the program's exit status.
#[derive(Clone, Debug)]
pub struct HostedSourceCommand {
    pub evaluation: crate::interpreter::ResolvedEvaluation,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    /// The number of lines and bytes a failed run had written, as one line that
    /// says whether they were published.
    pub output_note: Option<String>,
}

/// The host's own clock for `clock_read`: milliseconds since 1970, or `None`
/// outside the years 1970 to 9999. A test passes a fixed number instead.
pub use crate::clock_ops::{system_time_ms, MAX_MS as MAX_CLOCK_MS};

/// The host randomness of `host_random_bytes` and `host_uuid_v4`: an explicit
/// grant with a byte budget, from the operating system or from a provider.
pub use crate::random_ops::{
    HostRandom, RandomProvider, RandomUnavailable, MAX_BUDGET_BYTES as MAX_RANDOM_BUDGET_BYTES,
    MAX_CALL_BYTES as MAX_RANDOM_CALL_BYTES,
};

/// The step budget of a command-line program: a number, or the default that
/// grows with what the program reads.
pub use crate::interpreter::source_command::CommandSteps;

/// Run a single-file GET-only command. No directory, environment, arguments,
/// stdin or clock are supplied. The caller must enforce its own URL policy.
pub fn execute_source_https_get(
    program: &ResolvedProgram,
    provider: &mut dyn NetworkProvider,
    steps: CommandSteps,
    output: Option<crate::source_command::ProgramSink<'_>>,
) -> Result<HostedSourceCommand, Vec<Diagnostic>> {
    let settled =
        crate::interpreter::source_command::evaluate_https_get(program, provider, steps, output)?;
    Ok(HostedSourceCommand {
        evaluation: settled.evaluation,
        stdout: settled.stdout,
        stderr: settled.stderr,
        output_note: settled.output_note,
    })
}

/// Execute a single-file command-line program's `fn main() -> i64` against
/// caller-owned arguments and an optional explicitly supplied read-only file
/// provider. Without a provider, `file_read_text` reports
/// `AUTHORITY_DENIED`. Both transcripts are the caller's to publish.
pub fn execute_source_command(
    program: &ResolvedProgram,
    entry_id: &str,
    arguments: &[String],
    files: Option<&mut dyn crate::filesystem_provider::FileProvider>,
    max_steps: usize,
) -> Result<HostedSourceCommand, Vec<Diagnostic>> {
    execute_source_command_at(program, entry_id, arguments, files, None, max_steps)
}

/// [`execute_source_command`] at an explicitly supplied time, which a program
/// that permits `clock.read` requires.
pub fn execute_source_command_at(
    program: &ResolvedProgram,
    entry_id: &str,
    arguments: &[String],
    files: Option<&mut dyn crate::filesystem_provider::FileProvider>,
    clock_ms: Option<i64>,
    max_steps: usize,
) -> Result<HostedSourceCommand, Vec<Diagnostic>> {
    execute_source_command_with_stdin(
        program,
        entry_id,
        arguments,
        &[],
        files,
        clock_ms,
        CommandSteps::Exactly(max_steps),
    )
}

/// [`execute_source_command_at`] with the snapshot of standard input that a
/// program permitting `process.stdin.read` reads once with `stdin_read`.
/// Arguments and snapshot share one budget, `source_command::INPUT_BYTES`.
pub fn execute_source_command_with_stdin(
    program: &ResolvedProgram,
    entry_id: &str,
    arguments: &[String],
    stdin: &[u8],
    files: Option<&mut dyn crate::filesystem_provider::FileProvider>,
    clock_ms: Option<i64>,
    steps: CommandSteps,
) -> Result<HostedSourceCommand, Vec<Diagnostic>> {
    execute_source_command_into(
        program, entry_id, arguments, stdin, files, clock_ms, steps, None,
    )
}

/// [`execute_source_command_with_stdin`] with a sink that receives each
/// completed write while the program runs, also when the run then fails.
#[allow(clippy::too_many_arguments)]
pub fn execute_source_command_into(
    program: &ResolvedProgram,
    entry_id: &str,
    arguments: &[String],
    stdin: &[u8],
    files: Option<&mut dyn crate::filesystem_provider::FileProvider>,
    clock_ms: Option<i64>,
    steps: CommandSteps,
    output: Option<crate::source_command::ProgramSink<'_>>,
) -> Result<HostedSourceCommand, Vec<Diagnostic>> {
    let settled = crate::interpreter::source_command::evaluate_resolved_source_command(
        program, entry_id, arguments, stdin, files, clock_ms, steps, output,
    )?;
    Ok(HostedSourceCommand {
        evaluation: settled.evaluation,
        stdout: settled.stdout,
        stderr: settled.stderr,
        output_note: settled.output_note,
    })
}

/// [`execute_source_command`] of a program that permits `random.read`, with the
/// grant that answers it and no file, environment or clock authority. A module
/// without the permit is refused. What the run drew stays charged to `random`.
pub fn execute_random_source_command(
    program: &ResolvedProgram,
    entry_id: &str,
    arguments: &[String],
    random: &mut HostRandom,
    max_steps: usize,
) -> Result<HostedSourceCommand, Vec<Diagnostic>> {
    execute_granted_source_command(
        program,
        entry_id,
        arguments,
        &[],
        None,
        Vec::new(),
        None,
        Some(random),
        None,
        CommandSteps::Exactly(max_steps),
        None,
    )
}

/// [`execute_source_command_with_stdin`] for a run whose flags grant
/// directories, variables or randomness (`source_grants`). `files` answers the paths in
/// `directories`, the text each such path begins with; the caller has checked
/// the flags against the permits with `source_grants::refusal`.
#[allow(clippy::too_many_arguments)]
pub fn execute_granted_source_command(
    program: &ResolvedProgram,
    entry_id: &str,
    arguments: &[String],
    stdin: &[u8],
    files: Option<&mut dyn crate::filesystem_provider::FileProvider>,
    directories: Vec<Vec<u8>>,
    environment: Option<EnvironmentSnapshot>,
    random: Option<&mut HostRandom>,
    clock_ms: Option<i64>,
    steps: CommandSteps,
    output: Option<crate::source_command::ProgramSink<'_>>,
) -> Result<HostedSourceCommand, Vec<Diagnostic>> {
    let granted = crate::interpreter::source_command::Granted {
        directories,
        environment,
        random,
    };
    let settled = crate::interpreter::source_command::evaluate_granted_source_command(
        program,
        entry_id,
        arguments,
        stdin,
        files,
        Some(granted),
        clock_ms,
        steps,
        output,
    )?;
    Ok(HostedSourceCommand {
        evaluation: settled.evaluation,
        stdout: settled.stdout,
        stderr: settled.stderr,
        output_note: settled.output_note,
    })
}
