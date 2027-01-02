//! Interpreter seam for one checked test and one caller-owned private root.
//! The caller remains responsible for creating, settling and removing the root.
use super::*;

/// Run one test with the supplied per-case filesystem. This accepts no declared
/// input or output expectations: those have fixture semantics and must not be
/// silently mixed with physical files. The provider deadline is cooperative.
#[cfg(unix)]
pub fn interpret_private(
    program: &ResolvedProgram,
    test: &DeclaredTest,
    files: &mut crate::filesystem_provider::PrivateCaseFiles,
    steps: CommandSteps,
) -> Result<TestRun, Vec<Diagnostic>> {
    admit(program).map_err(|error| vec![error])?;
    if test.inputs != DeclaredInputs::default() {
        return Err(vec![guard(
            "private filesystem tests cannot declare fixture inputs or expectations".to_owned(),
        )]);
    }
    let deadline = files
        .deadline()
        .ok_or_else(|| vec![guard("private filesystem deadline is required".to_owned())])?;
    let observed = crate::interpreter::observation::current();
    let settled = std::thread::scope(|scope| {
        std::thread::Builder::new()
            .name("semaprax-private-test".to_owned())
            .stack_size(evaluation_stack_bytes())
            .spawn_scoped(scope, || {
                crate::interpreter::observation::adopt(observed);
                crate::interpreter::private_deadline::with(deadline, || {
                    crate::interpreter::source_command::evaluate_declared_inputs(
                        program,
                        &test.stable_id,
                        &[],
                        &[],
                        None,
                        files,
                        None,
                        steps,
                    )
                })
            })
            .map_err(|error| vec![guard(format!("cannot start the test thread: {error}"))])?
            .join()
            .map_err(|_| vec![guard("the test thread panicked".to_owned())])?
    })?;
    let outcome = match settled.evaluation.outcome {
        ResolvedEvaluationOutcome::ReturnedI64(value) => TestOutcome::Returned(value),
        ResolvedEvaluationOutcome::LanguageFailure(status) => TestOutcome::LanguageFailure {
            domain: status.domain_id().to_owned(),
            code: status.code(),
        },
        ResolvedEvaluationOutcome::FuelExhausted => TestOutcome::FuelExhausted,
        ResolvedEvaluationOutcome::CallDepthExceeded => TestOutcome::CallDepthExceeded,
        ResolvedEvaluationOutcome::GuardError(detail) => return Err(vec![guard(detail)]),
    };
    Ok(TestRun {
        outcome,
        stdout: settled.stdout,
        stderr: settled.stderr,
        files: BTreeMap::new(),
        calls: Vec::new(),
        more_calls: false,
        detail: settled.evaluation.failure,
        unpublished: settled.output_note,
    })
}
