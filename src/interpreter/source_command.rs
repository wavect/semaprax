//! Single-file command-line programs on the reference interpreter
//! (`docs/TEXT-TOOLKIT-V1.md`): an ordinary `fn main() -> i64` with argv, two
//! output channels, and an optional injected read-only file provider that
//! settles once, on every outcome. With a [`ProgramSink`] each completed write
//! is published at once; without one the caller gets both channels, empty after
//! a failure.

use std::collections::BTreeMap;
use std::sync::Arc;

use super::*;
use crate::filesystem_provider::FileProvider;
use crate::source_command::ProgramSink;

/// The settled result of one command-line invocation. Both transcripts are
/// empty unless `main` returned.
pub(crate) struct SourceCommandEvaluation {
    pub(crate) evaluation: ResolvedEvaluation,
    pub(crate) stdout: Vec<u8>,
    pub(crate) stderr: Vec<u8>,
    /// How much a failed run had written, as one line for a person.
    pub(crate) output_note: Option<String>,
}

/// The step budget of one command-line program.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CommandSteps {
    /// This many, whatever the program reads.
    Exactly(usize),
    /// [`RUN_MAX_STEPS`], and [`STEPS_FOR_AN_INPUT_BYTE`] more for each byte
    /// of the arguments, of standard input, of a declared environment and of
    /// each file when the program reads it, up to [`MAX_STEPS_FOR_INPUT`].
    ForInput,
}

impl CommandSteps {
    /// The number a caller named, or the default that grows.
    pub fn named(steps: Option<usize>) -> Self {
        steps.map_or(Self::ForInput, Self::Exactly)
    }

    /// The budget at the start of a program given `bytes` of input.
    fn at_start(self, bytes: usize) -> usize {
        match self {
            Self::Exactly(steps) => steps,
            Self::ForInput => steps_after_input(RUN_MAX_STEPS, bytes),
        }
    }

    fn is_admitted(self) -> bool {
        !matches!(self, Self::Exactly(steps) if !(1..=MAX_STEPS_LIMIT).contains(&steps))
    }
}

/// A pass over a text that looks at every character takes 20 to 50 steps a byte.
const STEPS_FOR_AN_INPUT_BYTE: usize = 200;

/// The largest budget a run gets without asking for it.
const MAX_STEPS_FOR_INPUT: usize = 50_000_000;

/// `budget` after the program was given `bytes` more to read.
pub(super) fn steps_after_input(budget: usize, bytes: usize) -> usize {
    budget
        .saturating_add(bytes.saturating_mul(STEPS_FOR_AN_INPUT_BYTE))
        .min(MAX_STEPS_FOR_INPUT)
}

/// What the flags of one run grant (`source_grants`): the text of each
/// directory, whose files the provider of the run answers, the variables, and
/// the host randomness.
#[derive(Default)]
pub(crate) struct Granted<'a> {
    pub(crate) directories: Vec<Vec<u8>>,
    pub(crate) environment: Option<crate::environment_snapshot::EnvironmentSnapshot>,
    pub(crate) random: Option<&'a mut crate::random_ops::HostRandom>,
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn evaluate_resolved_source_command(
    program: &hir::ResolvedProgram,
    entry_id: &str,
    arguments: &[String],
    stdin: &[u8],
    files: Option<&mut dyn FileProvider>,
    clock_ms: Option<i64>,
    steps: CommandSteps,
    output: Option<ProgramSink<'_>>,
) -> Result<SourceCommandEvaluation, Vec<Diagnostic>> {
    evaluate_granted_source_command(
        program, entry_id, arguments, stdin, files, None, clock_ms, steps, output,
    )
}

/// [`evaluate_resolved_source_command`], and with `granted` a run whose
/// flags the caller has checked against the permits of the module.
#[allow(clippy::too_many_arguments)]
pub(crate) fn evaluate_granted_source_command(
    program: &hir::ResolvedProgram,
    entry_id: &str,
    arguments: &[String],
    stdin: &[u8],
    files: Option<&mut dyn FileProvider>,
    granted: Option<Granted<'_>>,
    clock_ms: Option<i64>,
    steps: CommandSteps,
    output: Option<ProgramSink<'_>>,
) -> Result<SourceCommandEvaluation, Vec<Diagnostic>> {
    hir::validate(program).map_err(|diagnostic| vec![diagnostic])?;
    if !steps.is_admitted() {
        return Err(vec![option_error(format!(
            "hosted evaluation max_steps must be between 1 and {MAX_STEPS_LIMIT}"
        ))]);
    }
    if arguments.len() > crate::command_io_ops::MAX_ARGUMENTS as usize {
        return Err(vec![argument_error(format!(
            "a command-line program accepts at most {} arguments",
            crate::command_io_ops::MAX_ARGUMENTS
        ))]);
    }
    let mut input_bytes = 0usize;
    for argument in arguments {
        if argument.as_bytes().contains(&0) {
            return Err(vec![argument_error(
                "command-line program arguments must not contain NUL bytes".to_owned(),
            )]);
        }
        input_bytes = input_bytes.saturating_add(argument.len());
    }
    // The single-file profile's own limit, not the one of the Project commands.
    let input_limit = crate::source_command::INPUT_BYTES;
    if input_bytes > input_limit {
        return Err(vec![argument_error(format!(
            "command-line program arguments exceed {input_limit} bytes"
        ))]);
    }
    // The snapshot shares the argument budget, as in the native adapter.
    if input_bytes.saturating_add(stdin.len()) > input_limit {
        return Err(vec![argument_error(format!(
            "command-line program arguments and stdin exceed {input_limit} bytes"
        ))]);
    }
    if !stdin.is_empty() && !crate::source_command::reads_stdin(&program.permits) {
        return Err(vec![argument_error(
            "a command-line program receives stdin only with the `process.stdin.read` permit"
                .to_owned(),
        )]);
    }
    let authority = if granted.is_some() {
        crate::source_command::validate_granted_authority(program)
    } else {
        crate::source_command::validate_single_file_authority(program)
    };
    authority.map_err(|diagnostic| vec![diagnostic])?;
    let Granted {
        directories,
        environment,
        random,
    } = granted.unwrap_or_default();
    crate::random_ops::admit(&program.permits, random.is_some())
        .map_err(|message| vec![option_error(message)])?;
    let granted_bytes = environment.as_ref().map_or(0, |entries| entries.byte_len());
    let environment = environment.map(|entries| environment::EnvironmentState::new(Some(entries)));
    let clock_ms = crate::clock_ops::admit(&program.permits, clock_ms)
        .map_err(|message| vec![option_error(message)])?;
    if program.entrypoint.as_str() != entry_id {
        return Err(vec![selection_error(
            REASON_UNSUPPORTED_CALLEE,
            format!("command-line entry `{entry_id}` is not the program entry point"),
        )]);
    }
    evaluate_admitted(
        program,
        entry_id,
        arguments.iter().map(String::as_bytes),
        stdin,
        environment,
        files,
        directories,
        clock_ms,
        steps.at_start(input_bytes + stdin.len() + granted_bytes),
        steps == CommandSteps::ForInput,
        true,
        None,
        random,
        output,
    )
}

/// Run one test function on the answers it declares for itself. Every channel
/// is a value of the caller: there is no operating-system provider here.
pub(crate) fn evaluate_declared_inputs(
    program: &hir::ResolvedProgram,
    entry_id: &str,
    arguments: &[Vec<u8>],
    stdin: &[u8],
    environment: Option<crate::environment_snapshot::EnvironmentSnapshot>,
    files: &mut dyn FileProvider,
    clock_ms: Option<i64>,
    steps: CommandSteps,
) -> Result<SourceCommandEvaluation, Vec<Diagnostic>> {
    hir::validate(program).map_err(|diagnostic| vec![diagnostic])?;
    if !steps.is_admitted() {
        return Err(vec![option_error(format!(
            "test max_steps must be between 1 and {MAX_STEPS_LIMIT}"
        ))]);
    }
    let input_bytes = arguments.iter().map(Vec::len).sum::<usize>()
        + stdin.len()
        + environment.as_ref().map_or(0, |entries| entries.byte_len());
    evaluate_admitted(
        program,
        entry_id,
        arguments.iter().map(Vec::as_slice),
        stdin,
        Some(environment::EnvironmentState::new(environment)),
        Some(files),
        Vec::new(),
        clock_ms,
        steps.at_start(input_bytes),
        steps == CommandSteps::ForInput,
        false,
        None,
        None,
        None,
    )
}

/// Run a GET-only source command using the invocation's explicit provider.
pub(crate) fn evaluate_https_get(
    program: &hir::ResolvedProgram,
    provider: &mut dyn crate::network_provider::NetworkProvider,
    steps: CommandSteps,
    output: Option<ProgramSink<'_>>,
) -> Result<SourceCommandEvaluation, Vec<Diagnostic>> {
    hir::validate(program).map_err(|error| vec![error])?;
    crate::source_command::validate_https_get(program).map_err(|error| vec![error])?;
    if !steps.is_admitted() {
        return Err(vec![option_error(
            "invalid HTTPS command step limit".to_owned(),
        )]);
    }
    evaluate_admitted(
        program,
        program.entrypoint.as_str(),
        std::iter::empty(),
        &[],
        None,
        None,
        Vec::new(),
        None,
        steps.at_start(0),
        false,
        true,
        Some(provider),
        None,
        output,
    )
}

/// Evaluate an entry whose authority and inputs the caller has checked.
/// `grows_steps`: each file the program reads adds to `max_steps`.
#[allow(clippy::too_many_arguments)]
fn evaluate_admitted<'a>(
    program: &hir::ResolvedProgram,
    entry_id: &str,
    arguments: impl Iterator<Item = &'a [u8]>,
    stdin: &[u8],
    environment: Option<environment::EnvironmentState>,
    files: Option<&mut dyn FileProvider>,
    directories: Vec<Vec<u8>>,
    clock_ms: Option<i64>,
    max_steps: usize,
    grows_steps: bool,
    single_file: bool,
    provider: Option<&mut dyn crate::network_provider::NetworkProvider>,
    random: Option<&mut crate::random_ops::HostRandom>,
    output: Option<ProgramSink<'_>>,
) -> Result<SourceCommandEvaluation, Vec<Diagnostic>> {
    // Provider-mode markers are answered before any provider hook runs. This
    // route cannot attest where its time came from, so it has no pinned clock.
    filesystem::provider_mode::admit(
        &program.permits,
        files.as_deref(),
        provider.as_deref(),
        clock_ms,
    )
    .map_err(|error| vec![error])?;
    let admitted = program
        .functions
        .iter()
        .filter(|function| {
            super::source_entry::identity_is_admitted(program, function, entry_id)
                // A test may have an automatic identity, as its report shows.
                || (!single_file && function.id.as_str() == entry_id)
        })
        .filter(|function| internal_strings::signature_is_admitted(function, &program.declarations))
        .map(|function| (function.id.as_str(), function))
        .chain(super::admitted_instances(program))
        // Only a command can lend its output to an effectful instance.
        // Pure interpreter profiles keep the effect-free selection above.
        .chain(program.function_instances.iter().filter_map(|instance| {
            let function = &instance.function;
            (function.effects == [crate::host_io_ops::STDOUT_WRITE_EFFECT]
                && program.permits.contains(&function.effects[0])
                && internal_strings::signature_is_admitted(function, &program.declarations))
            .then_some((instance.id.as_str(), function))
        }))
        .collect::<BTreeMap<_, _>>();
    let entry = admitted.get(entry_id).copied().ok_or_else(|| {
        vec![selection_error(
            REASON_UNSUPPORTED_CALLEE,
            format!("command-line entry `{entry_id}` is outside the interpreter profile"),
        )]
    })?;
    if !entry.params.is_empty() || entry.return_type != ResolvedType::I64 {
        return Err(vec![selection_error(
            REASON_UNSUPPORTED_RESULT_TYPE,
            format!("command-line entry `{entry_id}` must have type `fn main() -> i64`"),
        )]);
    }
    hir::analyze_byte_data_capacity(program).map_err(|diagnostic| vec![diagnostic])?;
    scan_closure(entry_id, &admitted, program)?;

    let streams = output.is_some();
    // Reborrow the trait object for the evaluator's shorter lifetime.
    let mut network = None;
    if let Some(provider) = provider {
        // This profile admits HTTPS requests only, each under its own limits.
        network = Some(network::NetworkState::new(provider, None));
    }
    let command_input = CommandInputState {
        network,
        // A closure, not the bare constructor path: the provider's trait-object
        // lifetime shortens to the evaluator's only at this call.
        filesystem: files.map(|provider| {
            let mut state = filesystem::FileState::new(provider);
            state.grows_steps = grows_steps;
            state.grants = directories;
            state
        }),
        environment,
        process: None,
        arguments: arguments.map(Arc::from).collect(),
        stdin: Arc::from(stdin),
        stdin_consumed: false,
        clock_ms,
        random,
        hosted_budget: None,
        single_file,
        output,
    };
    let mut evaluator = Evaluator {
        admitted: FunctionLookup::Borrowed(&admitted),
        closure_functions: closures::checked_functions(program).map_err(|error| vec![error])?,
        declarations: &program.declarations,
        steps: 0,
        budget: max_steps,
        next_byte_allocation: 0,
        allocated_byte_payload: 0,
        partition: None,
        fused: Default::default(),
        box_live_allocations: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
        utf8_materialization_budget: Utf8MaterializationBudget::UnlimitedLegacy,
        stdout_transcript: Some(Vec::new()),
        stderr_transcript: Some(Vec::new()),
        command_input: Some(command_input),
        cancellation: PreparedCancellation::Never,
        trace_limit: 0,
        trace_events: Vec::new(),
        dropped_trace_events: 0,
        current_function: None,
        trace_identities: BTreeMap::new(),
        trace_phase: ResolvedTracePhase::Body,
        failure_detail: None,
        resumption: resumable::Resumption::Refused,
        semantic: Default::default(),
        in_contract: false,
        self_tail: Default::default(),
        string_appends: Default::default(),
        map_updates: Default::default(),
        nodes: Default::default(),
        frame_facts: Default::default(),
        checked_allocation: None,
        observer: crate::interpreter::observation::recorder(),
    };
    let evaluated = evaluator.call_frame(entry, Vec::new(), 0);
    if let Some(network) = evaluator
        .command_input
        .as_mut()
        .and_then(|input| input.network.take())
    {
        network.settle();
    }
    if let Some(files) = evaluator
        .command_input
        .as_mut()
        .and_then(|input| input.filesystem.take())
    {
        files.settle();
    }
    let outcome = match evaluated {
        Ok(Value::Int(value)) => ResolvedEvaluationOutcome::ReturnedI64(value),
        Ok(_) => ResolvedEvaluationOutcome::GuardError(
            "command-line entry returned a non-i64 value".to_owned(),
        ),
        Err(Flow::Failure(status)) => ResolvedEvaluationOutcome::LanguageFailure(status),
        Err(Flow::Exhausted) => ResolvedEvaluationOutcome::FuelExhausted,
        Err(Flow::DepthExceeded) => ResolvedEvaluationOutcome::CallDepthExceeded,
        Err(Flow::Cancelled { .. }) => ResolvedEvaluationOutcome::GuardError(
            "unexpected cancellation in command-line evaluation".to_owned(),
        ),
        Err(Flow::Utf8MaterializationLimitExceeded { .. }) => {
            ResolvedEvaluationOutcome::GuardError(
                "unexpected UTF-8 materialization limit in command-line evaluation".to_owned(),
            )
        }
        Err(Flow::Guard(detail)) => ResolvedEvaluationOutcome::GuardError(detail.to_owned()),
        Err(Flow::Residual(_) | Flow::Lexical(_)) => {
            ResolvedEvaluationOutcome::GuardError(owned_try::ESCAPED_RESIDUAL_GUARD.to_owned())
        }
    };
    let mut stdout = evaluator.stdout_transcript.take().unwrap_or_default();
    let mut stderr = evaluator.stderr_transcript.take().unwrap_or_default();
    let mut output_note = None;
    if !matches!(outcome, ResolvedEvaluationOutcome::ReturnedI64(_)) {
        output_note = if streams {
            crate::source_command::published_output(&stdout, &stderr)
        } else {
            crate::source_command::unpublished_output(&stdout, &stderr)
        };
        stdout.clear();
        stderr.clear();
    }
    Ok(SourceCommandEvaluation {
        evaluation: ResolvedEvaluation {
            outcome,
            steps_used: evaluator.steps,
            max_steps: evaluator.budget,
            failure: evaluator.failure_detail.take(),
            decision: None,
        },
        stdout,
        stderr,
        output_note,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_budget_grows_with_the_input_and_stays_finite() {
        assert_eq!(steps_after_input(RUN_MAX_STEPS, 0), 10_000_000);
        assert_eq!(steps_after_input(RUN_MAX_STEPS, 65_536), 23_107_200);
        assert_eq!(steps_after_input(23_107_200, 10), 23_109_200);
        assert_eq!(steps_after_input(23_109_200, 1 << 20), MAX_STEPS_FOR_INPUT);
        assert_eq!(steps_after_input(1, usize::MAX), MAX_STEPS_FOR_INPUT);
        const { assert!(MAX_STEPS_FOR_INPUT < MAX_STEPS_LIMIT) };
    }
}
