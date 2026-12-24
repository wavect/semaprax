//! Where a native fault happened. Generated code keeps only the kind of a
//! failure, so that programs which do not fail pay nothing for positions. The
//! reference interpreter knows the expression: an effect-free program is
//! replayed there, from the text that was compiled and within the default
//! budgets. `run --native` then leaves with status 1, like `run`
//! ([`run_status`]).

use super::{contract_detail, interpreter, status_meaning};
use semaprax::ast::Program;
use semaprax::interpreter::{observation, source_entry, FailureDetail};
use std::path::Path;

/// Exit codes of the generated `main` (`public_failure.c`).
const ARITHMETIC_EXIT: u8 = 71;
const OPERATION_EXIT: u8 = 73;
const CONTRACT_EXIT: u8 = 70;
const ARITHMETIC_DOMAIN: &str = "semaprax.arithmetic.v1";
/// Owned text one replay may build; steps do not bound it.
const REPLAY_TEXT_BYTES: u64 = 16 * 1024 * 1024;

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
/// and its arguments, so a contract gets only the position.
pub(super) fn location(path: &Path, text: &str, program: &Program, exit: u8) -> String {
    // A program that prints runs in the command-line profile, whose failures
    // all leave with status 1.
    let prints = semaprax::source_command::prints_only(&program.permits);
    let contract = exit == CONTRACT_EXIT;
    if !matches!(exit, ARITHMETIC_EXIT | OPERATION_EXIT)
        && !(prints && exit == 1)
        && !(contract && program.permits.is_empty())
    {
        return String::new();
    }
    if !program.permits.is_empty() {
        return "  help: a program with effects is not replayed to locate its failure; `semaprax run <file>` reports the expression\n".to_owned();
    }
    let entry = program
        .functions
        .iter()
        .find(|function| function.name == "main")
        .map_or("app.main", |main| main.stable_id.as_str());
    let options = interpreter::InterpreterOptions::default();
    let replay = observation::unobserved(|| {
        source_entry::interpret_text(text, path, entry, &options, REPLAY_TEXT_BYTES)
    });
    if contract {
        return replay
            .ok()
            .and_then(|replay| {
                let failure = replay.failure.as_ref()?.contract()?;
                Some(contract_detail::source_line(path, failure.clause_span))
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
        return format!(
            "  help: a replay of {} steps did not reach the failure; `semaprax run <file> --max-steps N` reports the expression\n",
            options.max_steps
        );
    }
    let domain = outcome["status"]["domain_id"].as_str().unwrap_or_default();
    let same_kind = (domain == ARITHMETIC_DOMAIN) == (exit == ARITHMETIC_EXIT);
    match &replay.failure {
        Some(failure @ FailureDetail::Fault(_)) if same_kind => format!(
            "  located by replaying the program in the interpreter{}:\n{}",
            status_meaning(domain, outcome["status"]["code"].as_u64().unwrap_or(0)),
            contract_detail::single_file(path, text, Some(failure))
        ),
        _ => String::new(),
    }
}
