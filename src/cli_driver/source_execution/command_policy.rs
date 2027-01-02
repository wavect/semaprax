//! Explicit grants and bounds for the Language Command I/O entry, independent
//! of the ambient source-command adapter and of the manifest inventory.
use super::{checked_with_text, cli, compile_native, report};
use cli::execution::{CommandJournalFile, CommandPolicy, ExecutionInput, ExecutionOptions};
use semaprax::audit_capsule::sha256_digest;
use semaprax::filesystem_provider::{
    module_effects, FileGrant, FileOperation, FileReadAllowlist, FileReadDenial, FileUpdateReason,
    FileUpdateSpec, FileUpdates,
};
use semaprax::hosted_interpreter::{
    self as host, BudgetFailureKind, CommandEffect, CommandEffectLimits, EffectLimit,
    HostedCommandAccess, HostedCommandBudget, HostedCommandInput, HostedCommandResult,
    HostedPolicyCommandResult, HostedPublicationFailure, HostedPublicationPolicy,
};
use semaprax::interpreter::command_journal::{CommandJournal, JournalStop};
use semaprax::interpreter::{CommandEvaluationOutcome, InterpreterOptions};
use semaprax::{codegen, hir, wasm};
use serde::Deserialize;
use serde_json::{json, Value};
use std::io::{Read, Write};

#[cfg(any(unix, windows))]
#[path = "command_policy/deadline.rs"]
mod deadline;
#[path = "command_policy/policy_files.rs"]
mod policy_files;
#[path = "command_policy/policy_wasm.rs"]
mod policy_wasm;
#[path = "command_policy/recording.rs"]
mod recording;
use recording::Recording;
#[path = "command_policy/recorded_case.rs"]
mod recorded_case;
pub(crate) use recorded_case::print_case;

const EFFECTS: [&str; 9] = [
    "process.args.read",
    "process.stdin.read",
    "process.stdout.write",
    "process.stderr.write",
    FILE_READ,
    CLOCK_READ,
    FILE_STAT,
    FILE_LIST,
    FILE_WRITE,
];
/// One flag for each entry of `EFFECTS`.
type Grants = [bool; EFFECTS.len()];
const FILE_READ: &str = "fs.read";
/// Names of grants, not of language effects: a module permits `fs.read` for
/// metadata and listings as well.
const FILE_STAT: &str = "fs.stat";
const FILE_LIST: &str = "fs.list";
const FILE_WRITE: &str = "fs.write";
const CLOCK_READ: &str = "clock.read";
const MAX_INPUT: usize = 65536;
const MAX_POLICY: usize = 65536;

/// Runs one command with the caller's stdin inside an operating-system lifetime
/// boundary until the instant, with a byte limit for each output stream and a
/// shutdown allowance. The command's explicit environment is complete. A
/// failure says whether every process and both pipes are confirmed gone.
///
/// The Windows boundary needs the audited platform crate, on which the
/// published compiler cannot depend, so the private toolchain supplies it.
pub type SupervisedCommandHook =
    fn(
        &std::process::Command,
        std::time::Instant,
        u64,
        std::time::Duration,
    ) -> Result<(std::process::ExitStatus, [Vec<u8>; 2]), (std::io::Error, bool)>;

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

/// Directories below the working directory that the program may read from. All
/// three fields are required: the file states every bound it grants.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Files {
    directories: Vec<String>,
    max_reads: usize,
    max_bytes: usize,
}

/// Directories whose entries the program may inspect, without their contents.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Metadata {
    directories: Vec<String>,
    max_calls: usize,
}

/// The scope of listings, or of the single write.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Transfer {
    directories: Vec<String>,
    max_calls: usize,
    max_bytes: usize,
}

impl From<Metadata> for FileGrant {
    fn from(scope: Metadata) -> Self {
        Self {
            directories: scope.directories,
            max_calls: scope.max_calls,
            max_bytes: 0,
        }
    }
}

impl From<Transfer> for FileGrant {
    fn from(scope: Transfer) -> Self {
        Self {
            directories: scope.directories,
            max_calls: scope.max_calls,
            max_bytes: scope.max_bytes,
        }
    }
}

/// The time that a granted clock shows. Without `fixed_ms` it is the host's.
#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Clock {
    fixed_ms: Option<i64>,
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
    files: Option<Files>,
    stat: Option<Metadata>,
    list: Option<Transfer>,
    write: Option<Transfer>,
    clock: Option<Clock>,
    flow: Option<host::flow::Policy>,
}

struct Plan {
    policy_bytes: Vec<u8>,
    granted: Grants,
    files: Option<Files>,
    updates: FileUpdateSpec,
    fixed_ms: Option<i64>,
    flow: Option<host::flow::Policy>,
    entry: String,
    budget: HostedCommandBudget,
    publication: HostedPublicationPolicy,
}

fn refuse(message: &str) -> u8 {
    eprintln!("command policy refused: {message}");
    2
}

/// The entry a policy names, judged once for the three engines.
fn check_entry(program: &hir::ResolvedProgram, entry: &str) -> Result<(), u8> {
    let function = program.functions.iter().find(|f| f.id.as_str() == entry);
    if function.is_some_and(|f| f.params.is_empty() && f.return_type == hir::ResolvedType::Bool) {
        return Ok(());
    }
    let found = match function {
        Some(_) => format!("the policy entry `{entry}` is not a `fn() -> bool`"),
        None => format!("no function has the identity `{entry}` that the policy names as `entry`"),
    };
    Err(refuse(&format!(
        "{found}\n  help: `entry` is the `@id` of a function without parameters that returns \
         `bool`, where `true` publishes its output; an ordinary `main` runs without a policy: \
         `semaprax run <file>`, with `--allow-read`, `--allow-write` and `--allow-env` as its \
         grants"
    )))
}

fn grants(input: &str) -> Result<Grants, u8> {
    let mut granted = [false; EFFECTS.len()];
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
    fn bind(self, caps: Grants) -> Result<CommandEffectLimits, u8> {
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
            } else if root && key == "flow" {
                field.is_object()
                    && field["release"]
                        .as_array()
                        .is_some_and(|rows| rows.iter().all(Value::is_object))
                    && field.get("confine").is_none_or(|rows| {
                        rows.as_array()
                            .is_some_and(|rows| rows.iter().all(Value::is_object))
                    })
            } else if root && ["files", "stat", "list", "write"].contains(&key.as_str()) {
                field.as_object().is_some_and(|files| {
                    files.iter().all(|(key, field)| match field {
                        Value::Array(rows) => {
                            key == "directories" && rows.iter().all(Value::is_string)
                        }
                        field => field.is_number(),
                    })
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
    if caps[4] != policy.files.is_some() {
        return Err(refuse("fs.read and the files allowlist require each other"));
    }
    for (granted, scoped, message) in [
        (
            caps[6],
            policy.stat.is_some(),
            "fs.stat and the stat scope require each other",
        ),
        (
            caps[7],
            policy.list.is_some(),
            "fs.list and the list scope require each other",
        ),
        (
            caps[8],
            policy.write.is_some(),
            "fs.write and the write scope require each other",
        ),
    ] {
        if granted != scoped {
            return Err(refuse(message));
        }
    }
    let updates = FileUpdateSpec {
        stat: policy.stat.map(FileGrant::from),
        list: policy.list.map(FileGrant::from),
        write: policy.write.map(FileGrant::from),
    };
    if updates.validate().is_err() {
        return Err(refuse("invalid stat, list or write scope"));
    }
    if policy.clock.is_some() && !caps[5] {
        return Err(refuse("the clock setting requires a clock.read grant"));
    }
    let fixed_ms = policy.clock.unwrap_or_default().fixed_ms;
    if fixed_ms.is_some_and(|time| !(0..=host::MAX_CLOCK_MS).contains(&time)) {
        return Err(refuse("fixed_ms is outside the years 1970 to 9999"));
    }
    if policy.files.as_ref().is_some_and(|files| {
        FileReadAllowlist::validate(&files.directories, files.max_reads, files.max_bytes).is_err()
    }) {
        return Err(refuse("invalid files allowlist"));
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
        files: policy.files,
        updates,
        fixed_ms,
        flow: policy.flow,
        entry: policy.entry,
        budget,
        publication,
    })
}

/// The compiled command adapters exist for the four command permits together.
/// A module that permits fewer runs in the same adapter: its functions declare
/// no other effect, and an absent operation has nothing to meter.
fn permit_every_command_effect(program: &mut hir::ResolvedProgram) -> Result<(), u8> {
    let known = |permit: &str| permit == CLOCK_READ || EFFECTS[..4].contains(&permit);
    let other: Vec<&str> = program
        .permits
        .iter()
        .map(String::as_str)
        .filter(|permit| !known(permit))
        .collect();
    if !other.is_empty() {
        return Err(refuse(&format!(
            "`--native` and `--wasm` do not admit the module's permit of {}",
            other.join(", ")
        )));
    }
    let mut permits: Vec<String> = EFFECTS[..4].iter().map(|&effect| effect.into()).collect();
    if program.permits.iter().any(|permit| permit == CLOCK_READ) {
        permits.push(CLOCK_READ.to_owned());
    }
    permits.sort_unstable();
    program.permits = permits;
    Ok(())
}

pub(crate) fn run_with_policy(
    options: &ExecutionOptions,
    policy: &CommandPolicy,
    private_host: Option<&super::super::PrivateHost>,
) -> Result<(), u8> {
    let supervisor = private_host.and_then(|private| private.supervise_command);
    let ExecutionInput::Source(path) = &options.input else {
        return Err(refuse("single source required"));
    };
    if let Some(_ms) = policy.deadline_ms {
        // The supervisor could stop the worker between publishing the file and
        // reporting it, and would then deny a run that had its effect.
        if policy.caps.split(',').any(|name| name == FILE_WRITE) {
            return Err(refuse("fs.write cannot run under --deadline-ms"));
        }
        #[cfg(any(unix, windows))]
        return deadline::run(options, policy, _ms, supervisor);
        #[cfg(not(any(unix, windows)))]
        let _ = supervisor;
        #[cfg(not(any(unix, windows)))]
        return Err(refuse(
            "command deadlines require Unix process groups or Windows jobs",
        ));
    }
    let plan = plan(policy)?;
    if plan.flow.is_some() && policy.journal.is_some() {
        return Err(refuse("flow incomplete for journal capture or replay"));
    }
    if !plan.updates.is_empty() {
        if policy.journal.is_some() {
            return Err(refuse(
                "recordings do not cover fs.stat, fs.list or fs.write",
            ));
        }
        if options.native || policy.wasm {
            return Err(refuse(
                "fs.stat, fs.list and fs.write require the interpreter",
            ));
        }
    }
    // A replay takes its arguments, stdin and fuel from the recording, and each
    // passes the checks below like live input.
    let mut replayed = match &policy.journal {
        Some(CommandJournalFile::Replay { path, denials }) => Some(Recording::load(
            path,
            &sha256_digest(&plan.policy_bytes),
            plan.granted,
            *denials,
        )?),
        _ => None,
    };
    let (arguments, max_steps) = match &replayed {
        Some(recording) => (&recording.arguments, Some(recording.max_steps)),
        None => (&options.arguments, options.max_steps),
    };
    let arguments = arguments.clone();
    let limits = &plan.budget.invocation;
    if !arguments.is_empty() && limits.arguments_read.maximum == Some(0) {
        return Err(refuse(
            "arguments require a positive process.args.read grant",
        ));
    }
    let arg_bytes = arguments.iter().map(String::len).sum::<usize>();
    if arguments.len() > 16 || arg_bytes > MAX_INPUT {
        return Err(refuse("argument snapshot exceeds profile"));
    }
    let grants_stdin = limits.stdin_read.maximum != Some(0);
    let compiled_files = plan.files.is_some() && (options.native || policy.wasm);
    if compiled_files {
        policy_files::admit(&plan, &arguments)?;
    }
    if policy.preview && !path.is_file() {
        return Err(refuse("expected a regular source file for preview"));
    }
    let (source, text) = checked_with_text(path, options.json)?;
    let mut program = if let Some(flow) = &plan.flow {
        flow.resolve(&source, &plan.entry).map_err(|error| {
            for note in flow.confinement_notes(&source, &plan.entry) {
                eprintln!("command policy flow: {note}");
            }
            refuse(match error {
                host::flow::Denial::Denied => "flow denied",
                _ => "flow incomplete",
            })
        })?
    } else {
        hir::resolve(&source).map_err(|errors| report(&errors, options.json))?
    };
    // A policy may rewrite the compiled permit inventory. Never let it
    // erase a provider restriction, even during journal replay.
    if program.permits.iter().any(|effect| {
        matches!(
            effect.as_str(),
            "clock.pinned" | "fs.isolated" | "network.http.recorded"
        )
    }) {
        return Err(report(
            &[semaprax::diagnostic::Diagnostic::io(
                "SPX-E164",
                "this policy adapter cannot certify deterministic provider requirements",
            )],
            options.json,
        ));
    }
    if !plan.granted[5] && program.permits.iter().any(|permit| permit == CLOCK_READ) {
        return Err(refuse(
            "the program permits clock.read, which is not granted",
        ));
    }
    check_entry(&program, &plan.entry)?;
    let authored = program.permits.clone();
    let reads_stdin = authored.iter().any(|permit| permit == EFFECTS[1]);
    if !compiled_files && (options.native || policy.wasm) {
        permit_every_command_effect(&mut program)?;
    }
    let compiled = if compiled_files {
        Some(policy_files::emit(&program, &plan.entry, options.native)?)
    } else if options.native {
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
    let fuel = InterpreterOptions::new(defaults.max_bytes, max_steps.unwrap_or(defaults.max_steps))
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
                    &arguments,
                    fuel.max_steps,
                    &plan.budget,
                    module_effects(
                        plan.files.is_some()
                            || plan.updates.stat.is_some()
                            || plan.updates.list.is_some(),
                        plan.updates.write.is_some(),
                    ),
                    plan.granted[5].then_some(plan.fixed_ms.unwrap_or(0)),
                )
                .map_err(|errors| report(&errors, options.json))?;
                "interpreter"
            }
        };
        let uses_interpreter = compiled.is_none() || !plan.budget.functions.is_empty();
        return preview(
            &plan,
            &program,
            &authored,
            &text,
            backend,
            uses_interpreter.then_some(fuel.max_steps),
        );
    }
    // A module without the permit cannot read it, so do not wait for it.
    let allow_stdin = grants_stdin && reads_stdin;
    let source_digest = sha256_digest(text.as_bytes());
    drop(text);
    // One sample per run, like the other inputs, so that a compiled run and its
    // interpreter check see the same time.
    let clock_ms = if !plan.granted[5] {
        None
    } else if let Some(fixed) = plan.fixed_ms {
        Some(fixed)
    } else if let Some(recording) = &replayed {
        Some(recording.clock_ms())
    } else {
        let now = host::system_time_ms();
        Some(now.ok_or_else(|| refuse("cannot read the host clock"))?)
    };
    // Hold every allowed directory before the first input is acquired.
    let mut files = match &plan.files {
        None => None,
        Some(files) => Some(
            if replayed.is_some() {
                FileReadAllowlist::replay(&files.directories, files.max_reads, files.max_bytes)
            } else {
                FileReadAllowlist::open(
                    std::path::Path::new("."),
                    &files.directories,
                    files.max_reads,
                    files.max_bytes,
                )
            }
            .map_err(|_| refuse("cannot hold the allowed directories"))?,
        ),
    };
    // This profile reads no stdin and has no transcript to stage.
    if let (Some(artifact), Some(files), Some(limits)) = (&compiled, &mut files, &plan.files) {
        return policy_files::run(artifact, &plan.entry, files, limits);
    }
    let mut updates = if plan.updates.is_empty() {
        None
    } else {
        let held = FileUpdates::open(std::path::Path::new("."), &plan.updates);
        Some(held.map_err(|_| refuse("cannot hold the allowed directories"))?)
    };
    // Created before the first input, and removed again unless the run settles.
    let target = match &policy.journal {
        Some(CommandJournalFile::Record { path, denials }) => {
            Some((recording::Target::create(path)?, *denials))
        }
        _ => None,
    };
    let mut input = HostedCommandInput {
        arguments,
        stdin: Vec::new(),
    };
    if let Some(recording) = &mut replayed {
        input.stdin = recording.take_stdin();
    } else if allow_stdin {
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
        let interpret = |budget: HostedCommandBudget| {
            host::execute_language_command_with_access(
                &program,
                &plan.entry,
                &input,
                fuel.max_steps,
                budget,
                &plan.publication,
                HostedCommandAccess {
                    clock_ms,
                    ..HostedCommandAccess::default()
                },
            )
        };
        let expected = if plan.budget.functions.is_empty() {
            None
        } else {
            let checked =
                interpret(plan.budget.clone()).map_err(|errors| report(&errors, false))?;
            if !checked.result.completed {
                cli::help::mark_program_exit_status();
                let (receipt, status) = receipt(&checked, None, None);
                let denial = denial(&checked, &receipt, &plan.publication);
                return publish(&checked.result.command, None, denial.as_deref(), status);
            }
            Some(checked)
        };
        cli::help::mark_program_exit_status();
        let actual = match artifact {
            Artifact::Native(c) => {
                let scratch = compile_native(&with_time(c, clock_ms))?;
                let result = run_native(scratch.path(), &input);
                let _ = scratch.cleanup();
                result
            }
            Artifact::Wasm(bytes) => policy_wasm::execute(&bytes, &plan.entry, &input, clock_ms),
        };
        let actual = match actual {
            Ok(actual) => actual,
            Err(failure) => {
                // A compiled program names a status and no limit. Unless the
                // interpreter already completed this run, ask it for the denial
                // on the same inputs; the status stands where it has none.
                let reason = match expected {
                    Some(_) => None,
                    None => interpret(plan.budget.clone()).ok().and_then(|checked| {
                        let (receipt, _) = receipt(&checked, None, None);
                        denial(&checked, &receipt, &plan.publication)
                    }),
                };
                let reason = reason.or_else(|| failure.get_ref().map(ToString::to_string));
                return denied(reason.as_deref());
            }
        };
        if let Some(expected) = expected {
            let command = expected.result.command;
            if !matches!(command.evaluation.outcome,
                CommandEvaluationOutcome::ReturnedBool(value) if value == actual.matched)
                || actual.stdout != command.stdout
                || actual.stderr != command.stderr
            {
                return denied(None);
            }
        }
        return actual.release();
    }
    let journal = match &mut replayed {
        Some(recording) => Some(CommandJournal::replay(recording.take_calls()?)),
        None => target.is_some().then(CommandJournal::record),
    };
    let output = host::execute_language_command_with_access(
        &program,
        &plan.entry,
        &input,
        fuel.max_steps,
        plan.budget,
        &plan.publication,
        HostedCommandAccess {
            files: files.as_mut(),
            updates: updates.as_mut(),
            journal: journal.clone(),
            clock_ms,
        },
    )
    .map_err(|errors| report(&errors, options.json))?;
    cli::help::mark_program_exit_status();
    let (mut receipt, status) = receipt(
        &output,
        files.as_ref().zip(plan.files.as_ref()),
        updates.as_ref(),
    );
    let denial = denial(&output, &receipt, &plan.publication);
    let command = output.result.command;
    if let (Some((target, denials)), Some(journal)) = (target, &journal) {
        if journal.stop().is_some() {
            return Err(refuse("the run exceeds the bounds of a recording"));
        }
        let mut recording = Recording::new(
            source_digest,
            sha256_digest(&plan.policy_bytes),
            plan.granted,
            fuel.max_steps,
            input.arguments,
            input.stdin,
            journal.calls(),
            receipt.clone(),
        );
        if denials {
            recording.include_denials(journal)?;
        }
        target.write(&recording)?;
    } else if let (Some(recording), Some(journal)) = (&replayed, &journal) {
        let difference = recording
            .denial_difference(journal)
            .or_else(|| difference(journal, &receipt, &recording.result));
        if let Some(difference) = &difference {
            receipt["outcome"] = json!("replay_differs");
            receipt["stdout_bytes"] = json!(0);
            receipt["stderr_bytes"] = json!(0);
            if !options.json {
                // Names and a position only: operands may hold recorded data.
                let name = |side: &str| difference[side].as_str().unwrap_or("end").to_owned();
                eprintln!(
                    "command replay differs at call {}: recorded {}, program {}",
                    difference["call"],
                    name("recorded"),
                    name("actual")
                );
                return Err(2);
            }
        }
        let status = if difference.is_some() { 2 } else { status };
        receipt["replay"] = json!({
            "calls": journal.completed(),
            "source_changed": source_digest != recording.source_digest,
            "difference": difference
        });
        return publish(
            &command,
            options.json.then_some(&receipt),
            denial.as_deref(),
            status,
        );
    }
    publish(
        &command,
        options.json.then_some(&receipt),
        denial.as_deref(),
        status,
    )
}

/// The first call that left the recording. A run that matched every call may
/// still end early or with another result. Steps are not compared, because a
/// changed source may take another number of them.
fn difference(journal: &CommandJournal, receipt: &Value, recorded: &Value) -> Option<Value> {
    let (call, recorded, actual) = match (journal.stop(), journal.unreached()) {
        (
            Some(JournalStop::Differs {
                call,
                recorded,
                actual,
            }),
            _,
        ) => (call, recorded, Some(actual)),
        (_, Some(name)) => (journal.completed(), Some(name), None),
        _ => {
            let settled = |receipt: &Value| {
                let mut receipt = receipt.clone();
                receipt.as_object_mut().map(|fields| fields.remove("steps"));
                receipt
            };
            if settled(receipt) == settled(recorded) {
                return None;
            }
            (journal.completed(), None, None)
        }
    };
    Some(json!({"call":call,"recorded":recorded,"actual":actual}))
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
    permits: &[String],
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
    let mut summary = json!({
        "schema":"semaprax.command-policy-preview.v1",
        "authority":"none",
        "source_digest":sha256_digest(source.as_bytes()),
        "policy_digest":sha256_digest(&plan.policy_bytes),
        "entry":plan.entry,
        "backend":backend,
        "interpreter_max_steps":interpreter_max_steps,
        "permits":permits,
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
    if let Some(files) = &plan.files {
        summary["files"] = json!({
            "directories": files.directories.len(),
            "max_reads": files.max_reads,
            "max_bytes": files.max_bytes
        });
    }
    if let Some(stat) = &plan.updates.stat {
        summary["stat"] = json!({
            "directories": stat.directories.len(),
            "max_calls": stat.max_calls
        });
    }
    for (name, grant) in [("list", &plan.updates.list), ("write", &plan.updates.write)] {
        if let Some(grant) = grant {
            summary[name] = json!({
                "directories": grant.directories.len(),
                "max_calls": grant.max_calls,
                "max_bytes": grant.max_bytes
            });
        }
    }
    if plan.granted[5] {
        summary["clock"] = json!({"fixed_ms": plan.fixed_ms});
    }
    writeln!(std::io::stdout().lock(), "{summary}").map_err(|_| 2u8)
}

/// A refused read reports like a denied channel. It names no path, because the
/// program chose it and the operator may forward this receipt.
fn file_failure(files: &FileReadAllowlist, limits: &Files) -> Option<Value> {
    let (kind, used, limit) = match files.denial()? {
        FileReadDenial::Scope => ("scope", files.reads(), limits.max_reads),
        FileReadDenial::Operations => ("maximum", files.reads(), limits.max_reads),
        FileReadDenial::Bytes => ("maximum_bytes", files.bytes(), limits.max_bytes),
    };
    Some(json!({"kind":kind,"function":null,"effect":FILE_READ,"used":used,"limit":limit}))
}

/// A refused stat, listing or write, or a write that was not published. Like a
/// refused read it names no path.
fn update_failure(updates: &FileUpdates) -> Option<Value> {
    use FileUpdateReason as Reason;
    let denial = updates.denial()?;
    let effect = match denial.operation {
        FileOperation::Read => FILE_READ,
        FileOperation::Stat => FILE_STAT,
        FileOperation::List => FILE_LIST,
        FileOperation::WriteNew | FileOperation::OtherWrite => FILE_WRITE,
    };
    let usage = updates.usage(denial.operation);
    let calls = (usage.calls, usage.max_calls);
    let (kind, (used, limit)) = match denial.reason {
        Reason::Ungranted => ("ungranted", calls),
        Reason::Unsupported => ("unsupported", calls),
        Reason::Scope => ("scope", calls),
        Reason::Operations => ("maximum", calls),
        Reason::Bytes => ("maximum_bytes", (usage.bytes, usage.max_bytes)),
        Reason::Conflict => ("conflict", calls),
        Reason::Publication => ("publication", calls),
    };
    Some(json!({"kind":kind,"function":null,"effect":effect,"used":used,"limit":limit}))
}

/// The content-free summary of a settled run, and its exit status.
fn receipt(
    output: &HostedPolicyCommandResult,
    files: Option<(&FileReadAllowlist, &Files)>,
    updates: Option<&FileUpdates>,
) -> (Value, u8) {
    let unpublished = updates.and_then(FileUpdates::denial).is_some_and(|denial| {
        matches!(
            denial.reason,
            FileUpdateReason::Conflict | FileUpdateReason::Publication
        )
    });
    let file_failure = files
        .and_then(|(files, limits)| file_failure(files, limits))
        .or_else(|| updates.and_then(update_failure));
    let result = &output.result;
    let command = &result.command;
    let (outcome, status) = match command.evaluation.outcome {
        CommandEvaluationOutcome::ReturnedBool(true) => ("true", 0),
        CommandEvaluationOutcome::ReturnedBool(false) => ("false", 1),
        CommandEvaluationOutcome::LanguageFailure(_) => ("language_failure", 2),
        CommandEvaluationOutcome::FuelExhausted => ("fuel_exhausted", 2),
        CommandEvaluationOutcome::CallDepthExceeded => ("depth_exceeded", 2),
        CommandEvaluationOutcome::GuardError(_) if unpublished => ("write_failed", 2),
        CommandEvaluationOutcome::GuardError(_)
            if result.budget.failure.is_some() || file_failure.is_some() =>
        {
            ("budget_denied", 2)
        }
        CommandEvaluationOutcome::GuardError(_) if output.publication_failure.is_some() => {
            ("publication_denied", 2)
        }
        CommandEvaluationOutcome::GuardError(_) => ("guard_failure", 2),
    };
    let failure = result.budget.failure.as_ref().map(|f| {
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
    let mut receipt = json!({
        "schema":"semaprax.command-run.v1","authority":"none","entry":result.entry_id,
        "outcome":outcome,"steps":command.evaluation.steps_used,
        "used":{"args":args,"stdin":stdin,"stdout":stdout,"stderr":stderr},
        "failure":failure.or(file_failure),
        "stdout_bytes":command.stdout.len(),"stderr_bytes":command.stderr.len()
    });
    if let Some((files, _)) = files {
        receipt["used"]["files"] = json!(files.reads());
        receipt["used"]["file_bytes"] = json!(files.bytes());
    }
    if let Some(updates) = updates {
        let list = updates.usage(FileOperation::List);
        let write = updates.usage(FileOperation::WriteNew);
        receipt["used"]["stat"] = json!(updates.usage(FileOperation::Stat).calls);
        receipt["used"]["list"] = json!(list.calls);
        receipt["used"]["list_bytes"] = json!(list.bytes);
        receipt["used"]["write"] = json!(write.calls);
        receipt["used"]["write_bytes"] = json!(write.bytes);
        receipt["published_files"] = json!(u8::from(updates.published()));
    }
    (receipt, status)
}

/// The denied effect and its limit in one line. Like the receipt it holds no
/// path, operand or output.
fn denial(
    output: &HostedPolicyCommandResult,
    receipt: &Value,
    publication: &HostedPublicationPolicy,
) -> Option<String> {
    use HostedPublicationFailure as Refused;
    if let Some(refused) = output.publication_failure {
        let (what, limit) = match refused {
            Refused::StdoutDenied => ("standard output", Some(0)),
            Refused::StderrDenied => ("standard error", Some(0)),
            Refused::StdoutLimit => ("standard output", publication.max_stdout_bytes),
            Refused::StderrLimit => ("standard error", publication.max_stderr_bytes),
            Refused::TotalLimit | Refused::TotalOverflow => {
                ("both outputs together", publication.max_total_bytes)
            }
        };
        let limit = limit.map_or_else(String::new, |limit| format!(": limit {limit} bytes"));
        return Some(format!("denied publication of {what}{limit}"));
    }
    describe(&receipt["failure"])
}

/// The `failure` of a receipt as that line.
fn describe(failure: &Value) -> Option<String> {
    let effect = failure["effect"].as_str()?;
    let place = failure["function"]
        .as_str()
        .map_or_else(String::new, |function| format!(" in {function}"));
    let (used, limit) = (&failure["used"], &failure["limit"]);
    Some(match failure["kind"].as_str()? {
        "minimum" => format!("too few {effect}{place}: minimum {limit}, used {used}"),
        "scope" => format!("denied {effect}{place}: outside the allowed directories"),
        "maximum_bytes" => format!("denied {effect}{place}: limit {limit} bytes, used {used}"),
        "ungranted" => format!("denied {effect}{place}: not granted"),
        "unsupported" => format!("denied {effect}{place}: only file_write_new is supported"),
        "conflict" => format!("failed {effect}{place}: the destination changed during the run"),
        "publication" => format!("failed {effect}{place}: the file could not be published"),
        "counter_overflow" => format!("denied {effect}{place}: counter overflow"),
        _ => format!("denied {effect}{place}: limit {limit}, used {used}"),
    })
}

/// Release the receipt when one is given, and otherwise the transcripts, or why
/// they are withheld.
fn publish(
    command: &HostedCommandResult,
    receipt: Option<&Value>,
    denial: Option<&str>,
    status: u8,
) -> Result<(), u8> {
    if let Some(receipt) = receipt {
        writeln!(std::io::stdout().lock(), "{receipt}").map_err(|_| 2u8)?;
    } else if status < 2 {
        std::io::stderr()
            .lock()
            .write_all(&command.stderr)
            .map_err(|_| 2u8)?;
        std::io::stdout()
            .lock()
            .write_all(&command.stdout)
            .map_err(|_| 2u8)?;
    } else {
        return denied(denial);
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

/// The generated `main` samples the clock itself. This run already did, so it
/// compiles that time in.
fn with_time(source: String, clock_ms: Option<i64>) -> String {
    match clock_ms {
        Some(ms) => format!("#define SPX_HOST_CLOCK_MS_V1 INT64_C({ms})\n{source}"),
        None => source,
    }
}

fn denied(reason: Option<&str>) -> Result<(), u8> {
    eprintln!("SEMAPRAX language command failed");
    if let Some(reason) = reason {
        eprintln!("  {reason}");
    }
    Err(2)
}

/// The status line that a compiled command wrote below its failure sentence:
/// `language status semaprax.status.v1/<domain>/<code>`, and nothing else.
fn child_status(stderr: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(stderr).ok()?;
    let line = text
        .strip_prefix("SEMAPRAX language command failed\n  ")?
        .strip_suffix('\n')?;
    let (domain, code) = line
        .strip_prefix("language status semaprax.status.v1/")?
        .rsplit_once('/')?;
    let named = !domain.is_empty()
        && domain.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || b".-_".contains(&byte)
        });
    let counted =
        !code.is_empty() && code.len() <= 10 && code.bytes().all(|byte| byte.is_ascii_digit());
    (named && counted).then(|| line.to_owned())
}

fn run_native(path: &std::path::Path, input: &HostedCommandInput) -> std::io::Result<Transcript> {
    use std::process::Stdio;
    // The line adapter reads the entire bounded snapshot before writing.
    let mut child = super::super::native_child::command(path, &[])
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
    if output.status.code() == Some(2) {
        if let Some(status) = child_status(&output.stderr) {
            return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, status));
        }
    }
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
