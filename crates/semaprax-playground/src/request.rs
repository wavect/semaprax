//! `check`, `run` and `fmt` of one file in memory, as the command line does
//! them (`src/cli_driver/source_execution.rs`).

use std::path::Path;

use semaprax::ast::Program;
use semaprax::diagnostic::Diagnostic;
use semaprax::hosted_interpreter::{execute_source_command_with_stdin, CommandSteps};
use semaprax::interpreter::{
    self, source_entry, InterpreterOptions, ResolvedEvaluationOutcome, RUN_MAX_STEPS,
};
use semaprax::source_command;
use serde_json::{json, Value};

#[allow(dead_code, reason = "the command line uses the rest")]
#[path = "../../../src/cli_driver/source_execution/contract_detail.rs"]
mod contract_detail;
#[path = "../../../src/cli_driver/source_execution/status_meaning.rs"]
mod status_meaning;

/// The name of the file in every diagnostic.
const LABEL: &str = "main.spx";
/// The limits of the MCP tool `run_source`, which also runs text of a caller.
const MAX_SOURCE_BYTES: usize = 256 << 10;
const MAX_RUN_TEXT_BYTES: u64 = 64 << 20;

/// The answer to one request, both JSON. A request that is not understood gets
/// `{"refused": "<why>"}`.
pub fn answer(request: &[u8]) -> String {
    respond(request)
        .unwrap_or_else(|why| json!({ "refused": why }))
        .to_string()
}

fn respond(request: &[u8]) -> Result<Value, String> {
    let request: Value =
        serde_json::from_slice(request).map_err(|error| format!("request: {error}"))?;
    let source = request["source"]
        .as_str()
        .ok_or("source must be a string")?;
    if source.len() > MAX_SOURCE_BYTES {
        return Err(format!("the source exceeds {MAX_SOURCE_BYTES} bytes"));
    }
    match request["command"].as_str() {
        Some("check") => Ok(match semaprax::check_with_diagnostics(source, LABEL) {
            Ok((_, warnings)) => json!({ "ok": true, "diagnostics": rows(&warnings) }),
            Err(errors) => failed(&errors),
        }),
        Some("fmt") => Ok(match semaprax::formatted(source, LABEL) {
            Ok(text) => json!({ "ok": true, "diagnostics": [], "source": text }),
            Err(error) => failed(&[error]),
        }),
        Some("run") => run(source, &request),
        _ => Err("command must be `check`, `fmt` or `run`".to_owned()),
    }
}

fn rows(diagnostics: &[Diagnostic]) -> Vec<Value> {
    diagnostics
        .iter()
        .map(|item| {
            json!({
                "severity": item.severity.as_str(),
                "code": item.code,
                "line": item.span.map(|span| span.line),
                "column": item.span.map(|span| span.column),
                "text": item.to_string(),
            })
        })
        .collect()
}

fn failed(errors: &[Diagnostic]) -> Value {
    json!({ "ok": false, "diagnostics": rows(errors) })
}

/// What a run gave: a value, an exit status or neither, and its two channels.
#[derive(Default)]
struct Outcome {
    value: Option<String>,
    exit: Option<u8>,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
    failure: Option<String>,
    steps: Option<usize>,
}

fn run(source: &str, request: &Value) -> Result<Value, String> {
    let arguments = match &request["arguments"] {
        Value::Null => Vec::new(),
        Value::Array(items) => items
            .iter()
            .map(|item| item.as_str().map(str::to_owned))
            .collect::<Option<Vec<_>>>()
            .ok_or("arguments must be strings")?,
        _ => return Err("arguments must be a list".to_owned()),
    };
    let stdin = request["stdin"].as_str().unwrap_or_default();
    let clock_ms = request["clock_ms"].as_i64();
    let (program, warnings) = match semaprax::check_with_diagnostics(source, LABEL) {
        Ok(checked) => checked,
        Err(errors) => return Ok(failed(&errors)),
    };
    let ran = if program.permits.is_empty() {
        run_value(source, &program, &arguments)
    } else {
        run_command(source, &program, &arguments, stdin, clock_ms)
    };
    Ok(match ran {
        Err(errors) => failed(&errors),
        Ok(outcome) => json!({
            "ok": outcome.failure.is_none(),
            "diagnostics": rows(&warnings),
            "value": outcome.value,
            "exit": outcome.exit,
            "stdout": String::from_utf8_lossy(&outcome.stdout),
            "stderr": String::from_utf8_lossy(&outcome.stderr),
            "failure": outcome.failure,
            "steps": outcome.steps,
        }),
    })
}

fn entry(program: &Program) -> String {
    let main = program.functions.iter().find(|item| item.name == "main");
    main.map_or_else(|| "app.main".to_owned(), |main| main.stable_id.clone())
}

/// A program without permits: `main`'s value is its result.
fn run_value(
    source: &str,
    program: &Program,
    arguments: &[String],
) -> Result<Outcome, Vec<Diagnostic>> {
    if !arguments.is_empty() {
        return Err(vec![Diagnostic::io(
            "SPX-F103",
            "this program reads no arguments; it needs `permit { process.args.read }`",
        )]);
    }
    let defaults = InterpreterOptions::default();
    let options =
        InterpreterOptions::new(defaults.max_bytes, RUN_MAX_STEPS).map_err(|error| vec![error])?;
    let label = Path::new(LABEL);
    let run =
        source_entry::interpret_text(source, label, &entry(program), &options, MAX_RUN_TEXT_BYTES)?;
    let envelope: Value = serde_json::from_str(&run.envelope).map_err(|error| {
        vec![Diagnostic::io(
            "SPX-F106",
            format!("interpreter returned an invalid execution envelope: {error}"),
        )]
    })?;
    let payload = &envelope["payload"];
    let mut outcome = Outcome {
        steps: payload["fuel"]["steps_used"]
            .as_u64()
            .and_then(|steps| usize::try_from(steps).ok()),
        ..Outcome::default()
    };
    let reported = &payload["outcome"];
    match reported["kind"].as_str() {
        Some("returned") => outcome.value = reported["value"].as_str().map(str::to_owned),
        Some("failed") => {
            let detail = contract_detail::single_file(label, source, run.failure.as_ref());
            let status = &reported["status"];
            outcome.failure = Some(language_failure(
                status["domain_id"].as_str().unwrap_or("unknown"),
                status["code"].as_u64().unwrap_or(0),
                &detail,
            ));
        }
        Some("fuel_exhausted") => outcome.failure = Some(exhausted(RUN_MAX_STEPS)),
        _ => outcome.failure = Some(interpreter::call_depth_refusal("single-file execution")),
    }
    Ok(outcome)
}

/// A program with permits: it prints, and may read arguments, standard input
/// and the clock. No file provider exists here, so `file_read_text` reports
/// that access is denied.
fn run_command(
    source: &str,
    program: &Program,
    arguments: &[String],
    stdin: &str,
    clock_ms: Option<i64>,
) -> Result<Outcome, Vec<Diagnostic>> {
    let resolved = semaprax::hir::resolve(program)?;
    // Standard input reaches only a program that permits reading it.
    let stdin = if source_command::reads_stdin(&program.permits) {
        stdin
    } else {
        ""
    };
    let prints_only = source_command::prints_only(&program.permits);
    let steps = if prints_only {
        CommandSteps::Exactly(RUN_MAX_STEPS)
    } else {
        CommandSteps::ForInput
    };
    let hosted = execute_source_command_with_stdin(
        &resolved,
        &entry(program),
        arguments,
        stdin.as_bytes(),
        None,
        clock_ms,
        steps,
    )?;
    let mut outcome = Outcome {
        stdout: hosted.stdout,
        stderr: hosted.stderr,
        steps: Some(hosted.evaluation.steps_used),
        ..Outcome::default()
    };
    match hosted.evaluation.outcome {
        ResolvedEvaluationOutcome::ReturnedI64(value) if prints_only => {
            outcome.value = Some(value.to_string());
        }
        ResolvedEvaluationOutcome::ReturnedI64(value) => {
            let Some(exit) = u8::try_from(value).ok() else {
                return Err(vec![Diagnostic::io(
                    "SPX-F116",
                    format!(
                        "command-line program `main` returned {value}, outside the exit status range 0..=255"
                    ),
                )]);
            };
            outcome.exit = Some(exit);
        }
        ResolvedEvaluationOutcome::LanguageFailure(status) => {
            let failure = hosted.evaluation.failure.as_ref();
            let detail = contract_detail::single_file(Path::new(LABEL), source, failure);
            outcome.failure = Some(language_failure(
                status.domain_id(),
                u64::from(status.code()),
                &detail,
            ));
        }
        ResolvedEvaluationOutcome::FuelExhausted => {
            outcome.failure = Some(exhausted(hosted.evaluation.max_steps));
        }
        ResolvedEvaluationOutcome::CallDepthExceeded => {
            outcome.failure = Some(interpreter::call_depth_refusal("single-file execution"));
        }
        ResolvedEvaluationOutcome::GuardError(detail) => {
            return Err(vec![Diagnostic::io("SPX-F105", detail)]);
        }
    }
    if let (Some(failure), Some(unpublished)) = (&mut outcome.failure, hosted.unpublished) {
        failure.push('\n');
        failure.push_str(&unpublished);
    }
    Ok(outcome)
}

fn language_failure(domain: &str, code: u64, detail: &str) -> String {
    let (sentence, _) = status_meaning::single_file_meaning(domain, code, detail);
    format!("{sentence}status {domain}/{code}\n{detail}")
        .trim_end()
        .to_owned()
}

fn exhausted(steps: usize) -> String {
    format!("the run used its budget of {steps} steps; the command line takes a larger one with `--max-steps`")
}
