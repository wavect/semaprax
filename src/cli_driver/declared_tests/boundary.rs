//! `semaprax test <file|project> --boundary-answers`: the tests on boundary
//! answers in place of the ones they declare.
use super::*;
use cli::execution::ExecutionInput;
use semaprax::declared_inputs::boundary::{self, BoundaryRun, Ending};

const OPTION: &str = "--boundary-answers";

/// A run, and the failing expression or contract, already located.
type Located = (BoundaryRun, String);

/// Run `tests` on the interpreter and locate each failure with `detail`.
pub(crate) fn located(
    program: &ResolvedProgram,
    tests: &[DeclaredTest],
    options: &ExecutionOptions,
    detail: impl Fn(&interpreter::FailureDetail) -> String,
) -> Result<Vec<Located>, Vec<Diagnostic>> {
    let steps = declared_inputs::CommandSteps::named(options.max_steps);
    let runs = boundary::run(program, tests, steps)?;
    let locate = |run: BoundaryRun| {
        let text = run.detail.as_ref().map(&detail).unwrap_or_default();
        (run, text)
    };
    Ok(runs.into_iter().map(locate).collect())
}

pub(super) fn run_boundary(args: &[String]) -> Result<(), u8> {
    let mut rest = args.to_vec();
    if let Some(index) = rest.iter().position(|argument| argument == OPTION) {
        rest.remove(index);
    }
    let options = cli::execution::parse_test(&rest)?;
    if options.summary
        || options.coverage
        || options.max_bytes.is_some()
        || options.native_test.is_some()
        || options.test_selection.is_some()
    {
        eprintln!(
            "`{OPTION}` runs all tests on the interpreter and takes only --max-steps and --json"
        );
        return Err(2);
    }
    let runs = match &options.input {
        ExecutionInput::Source(path) => source(path, &options)?,
        ExecutionInput::Project(path) => cli::project_runtime::boundary_answers(path, &options)?,
    };
    if runs.is_empty() {
        eprintln!("no test here declares an input with `@given_…`");
        return Err(1);
    }
    publish(&runs, options.json)
}

fn source(path: &Path, options: &ExecutionOptions) -> Result<Vec<Located>, u8> {
    let refuse = |errors: Vec<Diagnostic>| report(&errors, options.json);
    let (program, text) = source_execution::checked_with_text(path, options.json)?;
    let tests = declared_inputs::tests(&program, false).map_err(refuse)?;
    let resolved = match super::tested_part(&program, &tests) {
        Some(part) => part,
        None => hir::resolve(&program).map_err(refuse)?,
    };
    located(&resolved, &tests, options, |detail| {
        contract_detail::single_file(path, &text, Some(detail))
    })
    .map_err(refuse)
}

fn publish(runs: &[Located], json: bool) -> Result<(), u8> {
    let count = |ending: Ending| runs.iter().filter(|(run, _)| run.ending == ending).count();
    let [returned, refused, failed] =
        [Ending::Returned, Ending::Refused, Ending::Failed].map(count);
    if json {
        let rows: Vec<_> = runs
            .iter()
            .map(|(run, _)| {
                serde_json::json!({
                    "stable_id": run.stable_id,
                    "input": run.input.text(),
                    "answer": run.boundary.text(),
                    "bytes": run.bytes,
                    "ending": run.ending.text(),
                    "outcome": run.outcome.kind(),
                    "detail": run.text(),
                })
            })
            .collect();
        println!(
            "{}",
            serde_json::json!({
                "schema": "semaprax.boundary-answers.v1",
                "passed": failed == 0,
                "returned": returned,
                "refused": refused,
                "failed": failed,
                "runs": rows,
            })
        );
    } else {
        for (run, detail) in runs {
            println!(
                "boundary {} {}, {} {} ({} bytes): {}",
                run.ending.text(),
                terminal_field(&run.stable_id),
                terminal_field(&run.input.text()),
                run.boundary.text(),
                run.bytes,
                terminal_field(&run.text())
            );
            if run.ending == Ending::Failed {
                print!("{detail}");
            }
        }
        println!("boundary answers: {returned} returned, {refused} refused, {failed} failed");
    }
    if failed == 0 {
        Ok(())
    } else {
        Err(1)
    }
}
