//! Explicit grants and bounds for the Language Command I/O entry, independent
//! of the ambient source-command adapter and of the manifest inventory.
use super::{checked_with_text, cli, compile_native, report};
use cli::execution::{CommandPolicy, ExecutionInput, ExecutionOptions};
use semaprax::audit_capsule::sha256_digest;
use semaprax::hosted_interpreter::{
    self as host, BudgetFailureKind, CommandEffect, CommandEffectLimits, EffectLimit,
    HostedCommandBudget, HostedCommandInput, HostedPolicyCommandResult, HostedPublicationPolicy,
};
use semaprax::interpreter::{CommandEvaluationOutcome, InterpreterOptions};
use semaprax::{codegen, hir, wasm};
use serde::Deserialize;
use serde_json::{json, Value};
use std::io::{Read, Write};

#[path = "command_policy/policy_wasm.rs"]
mod policy_wasm;

const EFFECTS: [&str; 4] = [
    "process.args.read",
    "process.stdin.read",
    "process.stdout.write",
    "process.stderr.write",
];
const MAX_INPUT: usize = 65536;
const MAX_POLICY: usize = 65536;

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Limit {
    #[serde(default)]
    min: u64,
    max: Option<u64>,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Limits {
    args: Limit,
    stdin: Limit,
    stdout: Limit,
    stderr: Limit,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Frame {
    function: String,
    limits: Limits,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Release {
    stdout: Option<usize>,
    stderr: Option<usize>,
    total: Option<usize>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Policy {
    schema: String,
    entry: String,
    #[serde(default)]
    invocation: Limits,
    #[serde(default)]
    calls: Vec<Frame>,
    #[serde(default)]
    publication: Release,
}

struct Plan {
    policy_bytes: Vec<u8>,
    granted: [bool; 4],
    entry: String,
    budget: HostedCommandBudget,
    publication: HostedPublicationPolicy,
}

fn refuse(message: &str) -> u8 {
    eprintln!("command policy refused: {message}");
    2
}

fn grants(input: &str) -> Result<[bool; 4], u8> {
    let mut granted = [false; 4];
    if input != "none" {
        for name in input.split(',') {
            let i = EFFECTS
                .iter()
                .position(|&s| s == name)
                .ok_or_else(|| refuse("unknown capability"))?;
            if std::mem::replace(&mut granted[i], true) {
                return Err(refuse("duplicate capability"));
            }
        }
    }
    Ok(granted)
}

impl Limits {
    fn bind(self, caps: [bool; 4]) -> Result<CommandEffectLimits, u8> {
        let one = |limit: Limit, granted: bool| {
            if limit.max.is_some_and(|max| max < limit.min)
                || (!granted && (limit.min != 0 || limit.max.unwrap_or(0) != 0))
            {
                return Err(refuse("inverted limit or ungranted capability"));
            }
            Ok(EffectLimit {
                minimum: limit.min,
                maximum: if granted { limit.max } else { Some(0) },
            })
        };
        Ok(CommandEffectLimits {
            arguments_read: one(self.args, caps[0])?,
            stdin_read: one(self.stdin, caps[1])?,
            stdout_write: one(self.stdout, caps[2])?,
            stderr_write: one(self.stderr, caps[3])?,
        })
    }
}

// Serde also accepts positional arrays for structs and null for Option<T>.
// Require named fields and reject null explicitly, then deserialize the original
// bytes so duplicate keys cannot disappear in a map.
fn named(value: &Value, root: bool) -> bool {
    match value {
        Value::Object(map) => map.iter().all(|(key, field)| {
            if root && key == "calls" {
                field.as_array().is_some_and(|rows| {
                    rows.len() <= 256 && rows.iter().all(|row| row.is_object() && named(row, false))
                })
            } else {
                named(field, false)
            }
        }),
        Value::String(_) | Value::Number(_) => true,
        _ => false,
    }
}

fn plan(options: &CommandPolicy) -> Result<Plan, u8> {
    let caps = grants(&options.caps)?;
    let policy_file = &options.path;
    if !policy_file.is_file() {
        return Err(refuse("expected a regular policy file"));
    }
    let mut bytes = Vec::new();
    std::fs::File::open(policy_file)
        .and_then(|f| f.take(MAX_POLICY as u64 + 1).read_to_end(&mut bytes))
        .map_err(|_| refuse("cannot read policy"))?;
    if bytes.len() > MAX_POLICY
        || !serde_json::from_slice::<Value>(&bytes).is_ok_and(|v| v.is_object() && named(&v, true))
    {
        return Err(refuse("invalid policy shape or size"));
    }
    let policy: Policy =
        serde_json::from_slice(&bytes).map_err(|_| refuse("invalid policy fields"))?;
    if policy.schema != "semaprax.command-policy.v1" || policy.entry.is_empty() {
        return Err(refuse("policy schema or entry"));
    }
    let mut budget = HostedCommandBudget {
        invocation: policy.invocation.bind(caps)?,
        ..HostedCommandBudget::default()
    };
    for frame in policy.calls {
        if frame.function.is_empty()
            || budget
                .functions
                .insert(frame.function, frame.limits.bind(caps)?)
                .is_some()
        {
            return Err(refuse("empty or duplicate function scope"));
        }
    }
    let publication = HostedPublicationPolicy {
        allow_stdout: caps[2],
        allow_stderr: caps[3],
        max_stdout_bytes: policy.publication.stdout,
        max_stderr_bytes: policy.publication.stderr,
        max_total_bytes: policy.publication.total,
    };
    Ok(Plan {
        policy_bytes: bytes,
        granted: caps,
        entry: policy.entry,
        budget,
        publication,
    })
}

pub(crate) fn run_with_policy(
    options: &ExecutionOptions,
    policy: &CommandPolicy,
) -> Result<(), u8> {
    let ExecutionInput::Source(path) = &options.input else {
        return Err(refuse("single source required"));
    };
    let plan = plan(policy)?;
    let limits = &plan.budget.invocation;
    if !options.arguments.is_empty() && limits.arguments_read.maximum == Some(0) {
        return Err(refuse(
            "arguments require a positive process.args.read grant",
        ));
    }
    let arg_bytes = options.arguments.iter().map(String::len).sum::<usize>();
    if options.arguments.len() > 16 || arg_bytes > MAX_INPUT {
        return Err(refuse("argument snapshot exceeds profile"));
    }
    let allow_stdin = limits.stdin_read.maximum != Some(0);
    if policy.preview && !path.is_file() {
        return Err(refuse("expected a regular source file for preview"));
    }
    let (source, text) = checked_with_text(path, options.json)?;
    let program = hir::resolve(&source).map_err(|errors| report(&errors, options.json))?;
    let compiled = if options.native {
        Some(Artifact::Native(
            codegen::emit_hir_c_with_line_command_frames(
                &program,
                &plan.entry,
                &plan.budget,
                &plan.publication,
            )
            .map_err(|error| report(&[error], false))?,
        ))
    } else if policy.wasm {
        Some(Artifact::Wasm(
            wasm::emit_line_command_frames(&program, &plan.entry, &plan.budget, &plan.publication)
                .map_err(|error| report(&[error], false))?,
        ))
    } else {
        None
    };

    let defaults = InterpreterOptions::default();
    let fuel = InterpreterOptions::new(
        defaults.max_bytes,
        options.max_steps.unwrap_or(defaults.max_steps),
    )
    .map_err(|error| report(&[error], options.json))?;
    // The emitters above perform target-specific admission entirely in memory.
    // Stop before input acquisition, frame cross-checks, scratch or tool access.
    if policy.preview {
        let backend = match &compiled {
            Some(Artifact::Native(_)) => "native",
            Some(Artifact::Wasm(_)) => "wasm",
            None => {
                semaprax::interpreter::hosted_budget::preview_command_budget(
                    &program,
                    &plan.entry,
                    &options.arguments,
                    fuel.max_steps,
                    &plan.budget,
                )
                .map_err(|errors| report(&errors, options.json))?;
                "interpreter"
            }
        };
        let uses_interpreter = compiled.is_none() || !plan.budget.functions.is_empty();
        return preview(
            &plan,
            &program,
            &text,
            backend,
            uses_interpreter.then_some(fuel.max_steps),
        );
    }
    drop(text);
    let mut input = HostedCommandInput {
        arguments: options.arguments.clone(),
        stdin: Vec::new(),
    };
    if allow_stdin {
        let capacity = MAX_INPUT - arg_bytes;
        std::io::stdin()
            .lock()
            .take(capacity as u64 + 1)
            .read_to_end(&mut input.stdin)
            .map_err(|_| refuse("cannot snapshot stdin"))?;
        if input.stdin.len() > capacity {
            return Err(refuse("input snapshot exceeds profile"));
        }
    }
    // Keep an independent check of the compiled frame implementation. Both
    // executions use one snapshot and neither may release its own transcript.
    if let Some(artifact) = compiled {
        let expected = if plan.budget.functions.is_empty() {
            None
        } else {
            let checked = host::execute_language_command_with_publication_policy(
                &program,
                &plan.entry,
                &input,
                fuel.max_steps,
                plan.budget,
                &plan.publication,
            )
            .map_err(|errors| report(&errors, false))?;
            if !checked.result.completed {
                cli::help::mark_program_exit_status();
                return publish(checked, false);
            }
            Some(checked)
        };
        cli::help::mark_program_exit_status();
        let actual = match artifact {
            Artifact::Native(c) => {
                let scratch = compile_native(&c)?;
                let result = run_native(scratch.path(), &input);
                let _ = scratch.cleanup();
                result
            }
            Artifact::Wasm(bytes) => policy_wasm::execute(&bytes, &plan.entry, &input),
        };
        let Ok(actual) = actual else {
            return denied();
        };
        if let Some(expected) = expected {
            let command = expected.result.command;
            if !matches!(command.evaluation.outcome,
                CommandEvaluationOutcome::ReturnedBool(value) if value == actual.matched)
                || actual.stdout != command.stdout
                || actual.stderr != command.stderr
            {
                return denied();
            }
        }
        return actual.release();
    }
    let output = host::execute_language_command_with_publication_policy(
        &program,
        &plan.entry,
        &input,
        fuel.max_steps,
        plan.budget,
        &plan.publication,
    )
    .map_err(|errors| report(&errors, options.json))?;
    cli::help::mark_program_exit_status();
    publish(output, options.json)
}

fn preview_limits(limits: &CommandEffectLimits) -> Value {
    let count = |limit: EffectLimit| json!({"min":limit.minimum,"max":limit.maximum});
    json!({
        "args":count(limits.arguments_read),
        "stdin":count(limits.stdin_read),
        "stdout":count(limits.stdout_write),
        "stderr":count(limits.stderr_write)
    })
}

fn preview(
    plan: &Plan,
    program: &hir::ResolvedProgram,
    source: &str,
    backend: &str,
    interpreter_max_steps: Option<usize>,
) -> Result<(), u8> {
    let entry = program
        .functions
        .iter()
        .find(|f| f.id.as_str() == plan.entry)
        .ok_or_else(|| refuse("missing command entry"))?;
    let granted: Vec<_> = EFFECTS
        .into_iter()
        .zip(plan.granted)
        .filter_map(|(effect, allowed)| allowed.then_some(effect))
        .collect();
    let calls: Vec<_> = plan
        .budget
        .functions
        .iter()
        .map(|(function, limits)| json!({"function":function,"limits":preview_limits(limits)}))
        .collect();
    let publication = plan.publication;
    let summary = json!({
        "schema":"semaprax.command-policy-preview.v1",
        "authority":"none",
        "source_digest":sha256_digest(source.as_bytes()),
        "policy_digest":sha256_digest(&plan.policy_bytes),
        "entry":plan.entry,
        "backend":backend,
        "interpreter_max_steps":interpreter_max_steps,
        "permits":program.permits,
        "declared":entry.effects,
        "granted":granted,
        "invocation":preview_limits(&plan.budget.invocation),
        "calls":calls,
        "publication":{
            "allow_stdout":publication.allow_stdout,
            "allow_stderr":publication.allow_stderr,
            "stdout":publication.max_stdout_bytes,
            "stderr":publication.max_stderr_bytes,
            "total":publication.max_total_bytes
        }
    });
    writeln!(std::io::stdout().lock(), "{summary}").map_err(|_| 2u8)
}

fn publish(output: HostedPolicyCommandResult, as_json: bool) -> Result<(), u8> {
    let result = output.result;
    let command = result.command;
    let (outcome, status) = match command.evaluation.outcome {
        CommandEvaluationOutcome::ReturnedBool(true) => ("true", 0),
        CommandEvaluationOutcome::ReturnedBool(false) => ("false", 1),
        CommandEvaluationOutcome::LanguageFailure(_) => ("language_failure", 2),
        CommandEvaluationOutcome::FuelExhausted => ("fuel_exhausted", 2),
        CommandEvaluationOutcome::CallDepthExceeded => ("depth_exceeded", 2),
        CommandEvaluationOutcome::GuardError(_) if result.budget.failure.is_some() => {
            ("budget_denied", 2)
        }
        CommandEvaluationOutcome::GuardError(_) if output.publication_failure.is_some() => {
            ("publication_denied", 2)
        }
        CommandEvaluationOutcome::GuardError(_) => ("guard_failure", 2),
    };
    if as_json {
        let failure = result.budget.failure.map(|f| {
            let kind = match f.kind {
                BudgetFailureKind::Maximum => "maximum",
                BudgetFailureKind::Minimum => "minimum",
                BudgetFailureKind::CounterOverflow => "counter_overflow",
            };
            let effect = match f.effect {
                CommandEffect::ArgumentsRead => EFFECTS[0],
                CommandEffect::StdinRead => EFFECTS[1],
                CommandEffect::StdoutWrite => EFFECTS[2],
                CommandEffect::StderrWrite => EFFECTS[3],
            };
            json!({"kind":kind,"function":f.function,"effect":effect,"used":f.used,"limit":f.limit})
        });
        let [args, stdin, stdout, stderr] = result.budget.used;
        let receipt = json!({
            "schema":"semaprax.command-run.v1","authority":"none","entry":result.entry_id,
            "outcome":outcome,"steps":command.evaluation.steps_used,
            "used":{"args":args,"stdin":stdin,"stdout":stdout,"stderr":stderr},
            "failure":failure,
            "stdout_bytes":command.stdout.len(),"stderr_bytes":command.stderr.len()
        });
        writeln!(std::io::stdout().lock(), "{receipt}").map_err(|_| 2u8)?;
    } else if result.completed {
        std::io::stderr()
            .lock()
            .write_all(&command.stderr)
            .map_err(|_| 2u8)?;
        std::io::stdout()
            .lock()
            .write_all(&command.stdout)
            .map_err(|_| 2u8)?;
    } else {
        eprintln!("SEMAPRAX language command failed");
    }
    if status == 0 {
        Ok(())
    } else {
        Err(status)
    }
}

enum Artifact {
    Native(String),
    Wasm(Vec<u8>),
}

struct Transcript {
    matched: bool,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
}

impl Transcript {
    fn release(self) -> Result<(), u8> {
        std::io::stderr()
            .lock()
            .write_all(&self.stderr)
            .map_err(|_| 2u8)?;
        std::io::stdout()
            .lock()
            .write_all(&self.stdout)
            .map_err(|_| 2u8)?;
        if self.matched {
            Ok(())
        } else {
            Err(1)
        }
    }
}

fn denied() -> Result<(), u8> {
    eprintln!("SEMAPRAX language command failed");
    Err(2)
}

fn run_native(path: &std::path::Path, input: &HostedCommandInput) -> std::io::Result<Transcript> {
    use std::process::{Command, Stdio};
    // The line adapter reads the entire bounded snapshot before writing.
    let mut child = Command::new(path)
        .args(&input.arguments)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let sent = child
        .stdin
        .take()
        .expect("piped stdin")
        .write_all(&input.stdin);
    let output = child.wait_with_output()?;
    sent?;
    if !matches!(output.status.code(), Some(0 | 1))
        || output.stdout.len().saturating_add(output.stderr.len()) > MAX_INPUT
    {
        return Err(std::io::ErrorKind::InvalidData.into());
    }
    Ok(Transcript {
        matched: output.status.success(),
        stdout: output.stdout,
        stderr: output.stderr,
    })
}
