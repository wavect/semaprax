//! Single-file command-line programs on the reference interpreter
//! (`docs/TEXT-TOOLKIT-V1.md`): an ordinary `fn main() -> i64` with argv, two
//! staged output channels, and an optional injected read-only file provider.
//! The provider settles once, on every outcome, before anything is published.

use std::collections::BTreeMap;
use std::sync::Arc;

use super::*;
use crate::filesystem_provider::FileProvider;

/// The settled result of one command-line invocation. Both transcripts are
/// empty unless `main` returned.
pub(crate) struct SourceCommandEvaluation {
    pub(crate) evaluation: ResolvedEvaluation,
    pub(crate) stdout: Vec<u8>,
    pub(crate) stderr: Vec<u8>,
    /// The host calls of a declared test, also of one that failed.
    pub(crate) calls: Vec<String>,
}

pub(crate) fn evaluate_resolved_source_command(
    program: &hir::ResolvedProgram,
    entry_id: &str,
    arguments: &[String],
    stdin: &[u8],
    files: Option<&mut dyn FileProvider>,
    clock_ms: Option<i64>,
    max_steps: usize,
) -> Result<SourceCommandEvaluation, Vec<Diagnostic>> {
    hir::validate(program).map_err(|diagnostic| vec![diagnostic])?;
    if !(1..=MAX_STEPS_LIMIT).contains(&max_steps) {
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
    if input_bytes > crate::command_io_ops::MAX_INPUT_BYTES as usize {
        return Err(vec![argument_error(format!(
            "command-line program arguments exceed {} bytes",
            crate::command_io_ops::MAX_INPUT_BYTES
        ))]);
    }
    // The snapshot shares the argument budget, as in the native adapter.
    if input_bytes.saturating_add(stdin.len()) > crate::command_io_ops::MAX_INPUT_BYTES as usize {
        return Err(vec![argument_error(format!(
            "command-line program arguments and stdin exceed {} bytes",
            crate::command_io_ops::MAX_INPUT_BYTES
        ))]);
    }
    if !stdin.is_empty() && !crate::source_command::reads_stdin(&program.permits) {
        return Err(vec![argument_error(
            "a command-line program receives stdin only with the `process.stdin.read` permit"
                .to_owned(),
        )]);
    }
    crate::source_command::validate_single_file_authority(program)
        .map_err(|diagnostic| vec![diagnostic])?;
    let clock_ms = crate::clock_ops::admit(&program.permits, clock_ms)
        .map_err(|message| vec![option_error(message)])?;
    if program.entrypoint.as_str() != entry_id {
        return Err(vec![selection_error(
            REASON_UNSUPPORTED_CALLEE,
            format!("command-line entry `{entry_id}` is not the program entry point"),
        )]);
    }
    evaluate_admitted(
        program, entry_id, arguments, stdin, None, files, clock_ms, max_steps,
    )
}

/// Run one test function on the answers it declares for itself. Every channel
/// is a value of the caller: there is no operating-system provider here.
pub(crate) fn evaluate_declared_inputs(
    program: &hir::ResolvedProgram,
    entry_id: &str,
    arguments: &[String],
    stdin: &[u8],
    environment: Option<crate::environment_snapshot::EnvironmentSnapshot>,
    files: &mut dyn FileProvider,
    clock_ms: Option<i64>,
    max_steps: usize,
) -> Result<SourceCommandEvaluation, Vec<Diagnostic>> {
    hir::validate(program).map_err(|diagnostic| vec![diagnostic])?;
    if !(1..=MAX_STEPS_LIMIT).contains(&max_steps) {
        return Err(vec![option_error(format!(
            "test max_steps must be between 1 and {MAX_STEPS_LIMIT}"
        ))]);
    }
    evaluate_admitted(
        program,
        entry_id,
        arguments,
        stdin,
        Some(environment::EnvironmentState::new(environment)),
        Some(files),
        clock_ms,
        max_steps,
    )
}

/// Evaluate an entry whose authority and inputs the caller has checked.
fn evaluate_admitted(
    program: &hir::ResolvedProgram,
    entry_id: &str,
    arguments: &[String],
    stdin: &[u8],
    environment: Option<environment::EnvironmentState>,
    files: Option<&mut dyn FileProvider>,
    clock_ms: Option<i64>,
    max_steps: usize,
) -> Result<SourceCommandEvaluation, Vec<Diagnostic>> {
    let admitted = program
        .functions
        .iter()
        .filter(|function| super::source_entry::identity_is_admitted(program, function, entry_id))
        .filter(|function| internal_strings::signature_is_admitted(function, &program.declarations))
        .map(|function| (function.id.as_str(), function))
        .chain(super::admitted_instances(program))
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

    // Only a declared test supplies an environment here, and only it keeps its
    // host calls.
    let calls = environment.is_some().then(Vec::new);
    let command_input = CommandInputState {
        network: None,
        // A closure, not the bare constructor path: the provider's trait-object
        // lifetime shortens to the evaluator's only at this call.
        #[allow(clippy::redundant_closure)]
        filesystem: files.map(|provider| filesystem::FileState::new(provider)),
        environment,
        process: None,
        arguments: arguments
            .iter()
            .map(|value| Arc::<[u8]>::from(value.as_bytes()))
            .collect(),
        stdin: Arc::from(stdin),
        stdin_consumed: false,
        clock_ms,
        hosted_budget: None,
        calls,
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
        live_vectors: Default::default(),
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
        frame_facts: Default::default(),
        checked_allocation: None,
        observer: crate::interpreter::observation::recorder(),
    };
    let evaluated = evaluator.call_frame(entry, Vec::new(), 0);
    let calls = evaluator
        .command_input
        .as_mut()
        .and_then(|input| input.calls.take())
        .unwrap_or_default();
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
    if !matches!(outcome, ResolvedEvaluationOutcome::ReturnedI64(_)) {
        stdout.clear();
        stderr.clear();
    }
    Ok(SourceCommandEvaluation {
        evaluation: ResolvedEvaluation {
            outcome,
            steps_used: evaluator.steps,
            max_steps,
            failure: evaluator.failure_detail.take(),
            decision: None,
        },
        stdout,
        stderr,
        calls,
    })
}
