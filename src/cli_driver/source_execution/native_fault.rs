//! Where a native fault happened. Generated code keeps only the kind of a
//! failure, so that programs which do not fail pay nothing for positions. The
//! reference interpreter knows the expression: an effect-free program is
//! replayed there, as it was compiled and within the default budgets. `run
//! --native` then leaves with status 1, like `run`
//! ([`run_status`]).

use super::{interpreter, status_meaning, Diagnostic, ProgramRun};
use semaprax::ast::Program;
use semaprax::interpreter::{observation, FailureDetail};

/// What a failed command says under `run --native`. Its effects happened, so
/// nothing runs it again unasked. No character needs an escape in C.
/// [`ProgramRun::help`] names the input.
pub(super) const RUN_AGAIN: &str = "  help: `semaprax run <file>` with the same arguments and input reports where it failed; that performs the effects of the program again";

/// Exit codes of the generated `main` (`public_failure.c`).
const ARITHMETIC_EXIT: u8 = 71;
const OPERATION_EXIT: u8 = 73;
const CONTRACT_EXIT: u8 = 70;
const ARITHMETIC_DOMAIN: &str = "semaprax.arithmetic.v1";
/// Owned text one replay may build; steps do not bound it.
pub(super) const REPLAY_TEXT_BYTES: u64 = 16 * 1024 * 1024;

/// The status `run --native` leaves with after the program left with `exit`.
/// A language failure is 1 on every engine (`docs/TEXT-TOOLKIT-V1.md`, "Exit
/// status and the value of `main`"); the kind that the generated `main` encodes
/// in 70, 71 and 73 is already on standard error. Other statuses stay.
pub(super) fn run_status(exit: u8) -> u8 {
    if matches!(exit, ARITHMETIC_EXIT | OPERATION_EXIT | CONTRACT_EXIT) {
        1
    } else {
        exit
    }
}

/// Lines for standard error after a native failure, or nothing for a failure
/// that has no place. The program itself already named a failed contract clause
/// and its arguments, so a contract gets only the position. `replay` evaluates
/// `main` with its identity, the limits and at most [`REPLAY_TEXT_BYTES`].
pub(super) fn location(
    run: &ProgramRun<'_>,
    program: &Program,
    exit: u8,
    replay: impl FnOnce(
        &str,
        &interpreter::InterpreterOptions,
    ) -> Result<interpreter::Interpretation, Vec<Diagnostic>>,
) -> String {
    let contract = exit == CONTRACT_EXIT;
    if !matches!(exit, ARITHMETIC_EXIT | OPERATION_EXIT)
        && !(contract && program.permits.is_empty())
    {
        return String::new();
    }
    if !program.permits.is_empty() {
        return format!("{}\n", run.help(RUN_AGAIN));
    }
    let entry = program
        .functions
        .iter()
        .find(|function| function.name == "main")
        .map_or("app.main", |main| main.stable_id.as_str());
    let options = interpreter::InterpreterOptions::default();
    let replay = observation::unobserved(|| replay(entry, &options));
    if contract {
        return replay
            .ok()
            .and_then(|replay| {
                replay.failure.as_ref()?.contract()?;
                // The last line of the detail is the position of the clause.
                let detail = (run.detail)(replay.failure.as_ref());
                Some(format!("{}\n", detail.lines().last()?))
            })
            .unwrap_or_default();
    }
    let Ok(replay) = replay else {
        return "  the interpreter cannot replay this program, so its place is unknown\n"
            .to_owned();
    };
    let envelope: serde_json::Value = serde_json::from_str(&replay.envelope).unwrap_or_default();
    let outcome = &envelope["payload"]["outcome"];
    if outcome["kind"] == "fuel_exhausted" {
        return run.help(&format!(
            "  help: a replay of {} steps did not reach the failure; `semaprax run <file> --max-steps N` reports the expression\n",
            options.max_steps
        ));
    }
    let domain = outcome["status"]["domain_id"].as_str().unwrap_or_default();
    let same_kind = (domain == ARITHMETIC_DOMAIN) == (exit == ARITHMETIC_EXIT);
    match &replay.failure {
        Some(failure @ FailureDetail::Fault(_)) if same_kind => format!(
            "  located by replaying the program in the interpreter{}:\n{}",
            status_meaning(domain, outcome["status"]["code"].as_u64().unwrap_or(0)),
            (run.detail)(Some(failure))
        ),
        _ => String::new(),
    }
}
