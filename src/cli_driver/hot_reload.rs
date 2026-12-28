//! Bounded stdio control adapter for an explicitly selected development session.
//!
//! This is deliberately a thin owner of the stdio vocabulary.  Project
//! admission, watching, compatibility and replacement remain in `project`.

use std::io::{self, BufRead, Write};
use std::path::PathBuf;
use std::time::Instant;

use semaprax::project::{
    HotReloadAdmissionTimings, HotReloadPlan, HotReloadWatcher, HotReloadWatcherUpdate,
    PreparedProjectExecutionOptions, PreparedProjectInterpreterOptions,
    ProjectExecutionCancellation, ProjectPreparedExecutionOutcome,
};
use serde::de::{self, MapAccess, Visitor};
use serde::Deserialize;
use serde_json::{json, Value};

const SCHEMA: &str = "semaprax.hot-reload-control.v1";
const MAX_FRAME_BYTES: usize = 4096;
const MAX_RESPONSES: usize = 64;
const MAX_RESPONSE_BYTES: usize = 8192;

#[derive(Clone, Copy)]
enum OutputMode {
    Jsonl,
    Human,
}

enum Lane {
    Interpreter,
    SourceAgentUnsupported,
    SourceAgent {
        hook: super::SourceAgentDevHook,
        arguments: Vec<String>,
    },
}

/// Owns the in-process state which must be released before any stdio exit.
///
/// In particular, a slow or disconnected consumer can make response writing
/// fail after `start`. The control adapter has no background work, so dropping
/// the retained plan and explicitly stopping its watcher is the complete,
/// bounded shutdown path for that case as well as EOF and `stop`.
struct ControlSession {
    watcher: Option<HotReloadWatcher>,
    retained_plan: Option<HotReloadPlan>,
}

impl ControlSession {
    fn stop(&mut self) {
        self.retained_plan = None;
        if let Some(watcher) = self.watcher.as_mut() {
            watcher.stop();
        }
    }
}

impl Drop for ControlSession {
    fn drop(&mut self) {
        self.stop();
    }
}

#[derive(Debug)]
struct Request {
    id: u64,
    op: String,
}

impl<'de> Deserialize<'de> for Request {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        struct RequestVisitor;
        impl<'de> Visitor<'de> for RequestVisitor {
            type Value = Request;
            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("a closed hot-reload control request")
            }
            fn visit_map<M>(self, mut map: M) -> Result<Request, M::Error>
            where
                M: MapAccess<'de>,
            {
                let mut schema = None;
                let mut id = None;
                let mut op = None;
                while let Some(key) = map.next_key::<String>()? {
                    match key.as_str() {
                        "schema" => {
                            if schema.is_some() {
                                return Err(de::Error::duplicate_field("schema"));
                            }
                            schema = Some(map.next_value::<String>()?);
                        }
                        "id" => {
                            if id.is_some() {
                                return Err(de::Error::duplicate_field("id"));
                            }
                            id = Some(map.next_value::<u64>()?);
                        }
                        "op" => {
                            if op.is_some() {
                                return Err(de::Error::duplicate_field("op"));
                            }
                            op = Some(map.next_value::<String>()?);
                        }
                        _ => return Err(de::Error::unknown_field(&key, &["schema", "id", "op"])),
                    }
                }
                if schema.as_deref() != Some(SCHEMA) {
                    return Err(de::Error::custom("unsupported control schema"));
                }
                let id = id.ok_or_else(|| de::Error::missing_field("id"))?;
                let op = op.ok_or_else(|| de::Error::missing_field("op"))?;
                if !matches!(
                    op.as_str(),
                    "start" | "status" | "plan" | "activate" | "invoke" | "stop"
                ) {
                    return Err(de::Error::custom("unknown control operation"));
                }
                Ok(Request { id, op })
            }
        }
        deserializer.deserialize_map(RequestVisitor)
    }
}

pub(super) fn run(
    args: &[String],
    source_agent_hook: Option<super::SourceAgentDevHook>,
) -> Result<(), u8> {
    let (manifest, format, lane) = match args {
        [manifest, format] => (manifest, format, Lane::Interpreter),
        [manifest, format, lane] if lane == "--interpreter" => {
            (manifest, format, Lane::Interpreter)
        }
        [manifest, format, lane] if lane == "--source-agent" => {
            (manifest, format, Lane::SourceAgentUnsupported)
        }
        [manifest, format, lane, arguments @ ..] if lane == "--source-agent" => {
            match source_agent_hook {
                Some(hook) if !arguments.is_empty() => (
                    manifest,
                    format,
                    Lane::SourceAgent {
                        hook,
                        arguments: arguments.to_vec(),
                    },
                ),
                _ => (manifest, format, Lane::SourceAgentUnsupported),
            }
        }
        _ => {
            eprintln!(
                "dev requires <semaprax.toml> --jsonl|--human [--interpreter|--source-agent <explicit-source-live-migrate-operands>]"
            );
            return Err(2);
        }
    };
    let mode = match format.as_str() {
        "--jsonl" => OutputMode::Jsonl,
        "--human" => OutputMode::Human,
        _ => {
            eprintln!(
                "dev requires <semaprax.toml> --jsonl|--human [--interpreter|--source-agent <explicit-source-live-migrate-operands>]"
            );
            return Err(2);
        }
    };
    if manifest.is_empty() || manifest.starts_with('-') {
        eprintln!(
            "dev requires <semaprax.toml> --jsonl|--human [--interpreter|--source-agent <explicit-source-live-migrate-operands>]"
        );
        return Err(2);
    }
    let stdin = io::stdin();
    let mut output = io::stdout().lock();
    run_jsonl(
        PathBuf::from(manifest),
        stdin.lock(),
        &mut output,
        mode,
        lane,
    )
}

fn run_jsonl(
    manifest: PathBuf,
    mut input: impl BufRead,
    output: &mut impl Write,
    mode: OutputMode,
    lane: Lane,
) -> Result<(), u8> {
    let mut session = ControlSession {
        watcher: None,
        retained_plan: None,
    };
    let mut previous_id = None;
    for _ in 0..MAX_RESPONSES {
        let frame = match read_frame(&mut input) {
            Ok(frame) => frame,
            Err(message) => {
                write_error(output, mode, 0, message)?;
                return Err(2);
            }
        };
        let Some(frame) = frame else {
            return Ok(());
        };
        let request: Request = match serde_json::from_slice(&frame) {
            Ok(request) => request,
            Err(_) => {
                write_error(output, mode, 0, "malformed control frame")?;
                continue;
            }
        };
        if previous_id.is_some_and(|last| request.id <= last) {
            write_error(output, mode, request.id, "request id is stale")?;
            continue;
        }
        previous_id = Some(request.id);
        match request.op.as_str() {
            "start" => {
                if matches!(&lane, Lane::SourceAgentUnsupported) {
                    write_error(
                        output,
                        mode,
                        request.id,
                        "source-Agent development sessions require the authenticated source-live migration adapter",
                    )?;
                    continue;
                }
                if session.watcher.is_some() {
                    write_error(output, mode, request.id, "session already started")?;
                    continue;
                }
                match HotReloadWatcher::start(
                    &manifest,
                    PreparedProjectInterpreterOptions::default(),
                ) {
                    Ok(value) => {
                        session.watcher = Some(value);
                        write_status(
                            output,
                            request.id,
                            session.watcher.as_ref().unwrap(),
                            "started",
                            None,
                            mode,
                        )?;
                    }
                    Err(_) => write_error(output, mode, request.id, "session startup rejected")?,
                }
            }
            "status" => match session.watcher.as_ref() {
                Some(value) => write_status(output, request.id, value, "status", None, mode)?,
                None => write_error(output, mode, request.id, "session is not started")?,
            },
            "plan" => match session.watcher.as_mut() {
                Some(value) => {
                    let update = value.poll();
                    let event = match update {
                        HotReloadWatcherUpdate::CandidateAdmitted => "candidate_admitted",
                        HotReloadWatcherUpdate::CandidateRejected => "candidate_rejected",
                        HotReloadWatcherUpdate::Unchanged => "unchanged",
                        HotReloadWatcherUpdate::Idle => "waiting_safe_point",
                        HotReloadWatcherUpdate::Stopped => "stopped",
                    };
                    let phase_timings = admission_timings_json(value.last_admission_timings());
                    match value.session().plan() {
                        Ok(plan) => {
                            let rendered: Value =
                                serde_json::from_str(&plan.to_json()).expect("plan JSON is closed");
                            session.retained_plan = Some(plan);
                            write_status_with_timings(
                                output,
                                request.id,
                                value,
                                event,
                                Some(rendered),
                                mode,
                                Some(phase_timings),
                            )?;
                        }
                        Err(_) => {
                            // No current candidate: an earlier retained plan is
                            // obsolete and must not be offered for activation.
                            if value
                                .session()
                                .observation()
                                .pending_project_revision()
                                .is_none()
                            {
                                session.retained_plan = None;
                            }
                            write_status_with_timings(
                                output,
                                request.id,
                                value,
                                event,
                                None,
                                mode,
                                Some(phase_timings),
                            )?
                        }
                    }
                }
                None => write_error(output, mode, request.id, "session is not started")?,
            },
            "activate" => match (session.watcher.as_mut(), session.retained_plan.take()) {
                (Some(value), Some(plan)) => {
                    let retained_source_agent_plan =
                        matches!(&lane, Lane::SourceAgent { .. }).then(|| plan.clone());
                    let mut refusal = None;
                    let activation_started = Instant::now();
                    let activation = match &lane {
                        Lane::Interpreter | Lane::SourceAgentUnsupported => value.activate(plan),
                        Lane::SourceAgent { hook, arguments } => {
                            let result = value.activate_source_agent(plan, |supervisor, plan| {
                                match hook(supervisor, plan, arguments) {
                                    Ok(()) => Ok(()),
                                    Err((message, _)) => {
                                        refusal = Some(message);
                                        Err(())
                                    }
                                }
                            });
                            if let Err(error) = result {
                                Err(error)
                            } else {
                                Ok(())
                            }
                        }
                    };
                    let pivot_ns =
                        matches!(&lane, Lane::Interpreter).then(|| elapsed_ns(activation_started));
                    match activation {
                        Ok(()) => write_status_with_timings(
                            output,
                            request.id,
                            value,
                            "activated",
                            None,
                            mode,
                            Some(
                                json!({"source_admission_check_ns": null, "candidate_preparation_ns": null, "activation_pivot_ns": pivot_ns}),
                            ),
                        )?,
                        Err(_) if value.session().terminal() => write_status(
                            output,
                            request.id,
                            value,
                            "terminal_uncertainty",
                            None,
                            mode,
                        )?,
                        Err(_) => {
                            if let Some(plan) = retained_source_agent_plan {
                                session.retained_plan = Some(plan);
                            }
                            if let Some(message) = refusal {
                                write_error(output, mode, request.id, &message)?;
                            } else {
                                write_status(
                                    output,
                                    request.id,
                                    value,
                                    "activation_rejected",
                                    None,
                                    mode,
                                )?;
                            }
                        }
                    }
                }
                (Some(_), None) => {
                    write_error(output, mode, request.id, "no retained activation plan")?
                }
                (None, _) => write_error(output, mode, request.id, "session is not started")?,
            },
            "invoke" if matches!(&lane, Lane::SourceAgent { .. }) => write_error(
                output,
                mode,
                request.id,
                "source-Agent execution remains owned by the authenticated source-live session",
            )?,
            "invoke" => match session.watcher.as_ref() {
                Some(value) => match value.session().execute_entry(
                    &PreparedProjectExecutionOptions::default(),
                    &ProjectExecutionCancellation::new(),
                ) {
                    Ok(execution) => write_status(
                        output,
                        request.id,
                        value,
                        "invoked",
                        Some(invocation(
                            execution.outcome(),
                            execution.steps_used(),
                            execution.depth_site(),
                            mode,
                        )),
                        mode,
                    )?,
                    Err(_) => write_status(
                        output,
                        request.id,
                        value,
                        "runtime_terminal_failure",
                        None,
                        mode,
                    )?,
                },
                None => write_error(output, mode, request.id, "session is not started")?,
            },
            "stop" => {
                session.stop();
                write_json(
                    mode,
                    output,
                    json!({"schema": SCHEMA, "id": request.id, "event": "stopped"}),
                )?;
                return Ok(());
            }
            _ => unreachable!("request parser closes the operation set"),
        }
    }
    write_error(output, mode, 0, "control request limit exceeded")
}

fn read_frame(input: &mut impl BufRead) -> Result<Option<Vec<u8>>, &'static str> {
    let mut frame = Vec::new();
    loop {
        let available = input.fill_buf().map_err(|_| "control input failed")?;
        if available.is_empty() {
            return if frame.is_empty() {
                Ok(None)
            } else {
                Err("unterminated control frame")
            };
        }
        let take = available
            .iter()
            .position(|byte| *byte == b'\n')
            .map_or(available.len(), |index| index + 1);
        if frame.len() + take > MAX_FRAME_BYTES {
            return Err("control frame exceeds its bound");
        }
        frame.extend_from_slice(&available[..take]);
        input.consume(take);
        if frame.last() == Some(&b'\n') {
            frame.pop();
            return Ok(Some(frame));
        }
    }
}

fn write_status(
    output: &mut impl Write,
    id: u64,
    watcher: &HotReloadWatcher,
    event: &str,
    plan: Option<Value>,
    mode: OutputMode,
) -> Result<(), u8> {
    write_status_with_timings(output, id, watcher, event, plan, mode, None)
}

fn write_status_with_timings(
    output: &mut impl Write,
    id: u64,
    watcher: &HotReloadWatcher,
    event: &str,
    plan: Option<Value>,
    mode: OutputMode,
    phase_timings: Option<Value>,
) -> Result<(), u8> {
    let session = watcher.session();
    let mut value = json!({
        "schema": SCHEMA,
        "id": id,
        "event": event,
        "generation": session.generation(),
        "active_project_revision": session.active_project_revision(),
        "terminal_uncertainty": session.terminal(),
        "watch_state": format!("{:?}", watcher.state()).to_lowercase(),
    });
    if let Some(plan) = plan {
        if event == "invoked" {
            value["invocation"] = plan;
        } else {
            value["plan"] = plan;
        }
    }
    if let Some(timings) = phase_timings {
        value["phase_timings_ns"] = timings;
    }
    write_json(mode, output, value)
}

fn admission_timings_json(timings: Option<HotReloadAdmissionTimings>) -> Value {
    json!({
        "source_admission_check_ns": timings.map(|value| value.source_admission_check_ns),
        "candidate_preparation_ns": timings.map(|value| value.candidate_preparation_ns),
        "activation_pivot_ns": null,
    })
}

fn elapsed_ns(started: Instant) -> u64 {
    u64::try_from(started.elapsed().as_nanos()).unwrap_or(u64::MAX)
}

fn write_error(
    output: &mut impl Write,
    mode: OutputMode,
    id: u64,
    message: &str,
) -> Result<(), u8> {
    write_json(
        mode,
        output,
        json!({"schema": SCHEMA, "id": id, "event": "rejected", "message": message}),
    )
}

fn write_json(mode: OutputMode, output: &mut impl Write, value: Value) -> Result<(), u8> {
    let text = if matches!(mode, OutputMode::Human) {
        let event = value["event"].as_str().unwrap_or("rejected");
        let generation = value["generation"]
            .as_u64()
            .map(|value| value.to_string())
            .unwrap_or_else(|| "-".to_owned());
        let revision = value["active_project_revision"].as_str().unwrap_or("-");
        let message = value["message"]
            .as_str()
            .or_else(|| value["invocation"].as_str())
            .unwrap_or("");
        let terminal = value["terminal_uncertainty"].as_bool().unwrap_or(false);
        let terminal = if terminal {
            "terminal_uncertainty; "
        } else {
            ""
        };
        format!(
            "SEMAPRAX dev {event}: generation {generation}; active {revision}; {terminal}{message}\n"
        )
    } else {
        format!("{value}\n")
    };
    // The consumer bounds the complete UTF-8 frame, including its terminating LF.
    if text.len() > MAX_RESPONSE_BYTES {
        return Err(1);
    }
    output.write_all(text.as_bytes()).map_err(|_| 1)?;
    output.flush().map_err(|_| 1)
}

fn invocation(
    outcome: &ProjectPreparedExecutionOutcome,
    steps: usize,
    depth_site: Option<&str>,
    mode: OutputMode,
) -> Value {
    use ProjectPreparedExecutionOutcome as Outcome;
    if matches!(mode, OutputMode::Jsonl) {
        return json!({"outcome": outcome_json(outcome), "steps_used": steps});
    }
    let summary = match outcome {
        Outcome::Returned(value) => format!("returned {value}"),
        Outcome::LanguageFailure(status) => format!(
            "language failure {}/{}{}",
            semaprax::diagnostic::terminal_field(status.domain_id()),
            status.code(),
            super::source_execution::status_meaning(status.domain_id(), u64::from(status.code()))
        ),
        Outcome::FuelExhausted => "step budget exhausted".to_owned(),
        Outcome::CallDepthExceeded => match depth_site {
            Some(site) => format!("call-depth bound exceeded, {}", site.trim_start()),
            None => "call-depth bound exceeded".to_owned(),
        },
        Outcome::Cancelled { before_step } => format!("cancelled before step {before_step}"),
    };
    Value::String(format!("{summary}, steps used {steps}"))
}

fn outcome_json(outcome: &ProjectPreparedExecutionOutcome) -> Value {
    match outcome {
        ProjectPreparedExecutionOutcome::Returned(value) => {
            json!({"kind":"returned","value":value})
        }
        ProjectPreparedExecutionOutcome::LanguageFailure(status) => {
            let normalized: Value = serde_json::from_str(&status.to_json())
                .expect("normalized status must be valid JSON");
            json!({"kind":"language_failure","status":normalized})
        }
        ProjectPreparedExecutionOutcome::FuelExhausted => json!({"kind":"fuel_exhausted"}),
        ProjectPreparedExecutionOutcome::CallDepthExceeded => json!({"kind":"call_depth_exceeded"}),
        ProjectPreparedExecutionOutcome::Cancelled { before_step } => {
            json!({"kind":"cancelled","before_step":before_step})
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::atomic::{AtomicU64, Ordering};

    static SERIAL: AtomicU64 = AtomicU64::new(0);

    fn fixture() -> PathBuf {
        let root = std::env::temp_dir().canonicalize().unwrap().join(format!(
            "semaprax-dev-cli-{}-{}",
            std::process::id(),
            SERIAL.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(root.join("src")).unwrap();
        // Embed the same fixture bytes for the root CLI and toolchain crate;
        // their CARGO_MANIFEST_DIR values point at different directories.
        for (relative, bytes) in [
            (
                "semaprax.toml",
                include_bytes!("../../examples/calculator-project/semaprax.toml").as_slice(),
            ),
            (
                "src/app.spx",
                include_bytes!("../../examples/calculator-project/src/app.spx").as_slice(),
            ),
            (
                "src/core.spx",
                include_bytes!("../../examples/calculator-project/src/core.spx").as_slice(),
            ),
            (
                "src/tests.spx",
                include_bytes!("../../examples/calculator-project/src/tests.spx").as_slice(),
            ),
        ] {
            fs::write(root.join(relative), bytes).unwrap();
        }
        root
    }

    #[test]
    fn jsonl_session_is_explicit_bounded_and_rejects_hostile_frames() {
        let root = fixture();
        let input = concat!(
            "{\"schema\":\"semaprax.hot-reload-control.v1\",\"id\":1,\"op\":\"start\"}\n",
            "{\"schema\":\"semaprax.hot-reload-control.v1\",\"id\":2,\"op\":\"status\"}\n",
            "{\"schema\":\"semaprax.hot-reload-control.v1\",\"id\":2,\"op\":\"status\"}\n",
            "{\"schema\":\"semaprax.hot-reload-control.v1\",\"id\":3,\"op\":\"stop\",\"op\":\"stop\"}\n"
        );
        let mut output = Vec::new();
        run_jsonl(
            root.join("semaprax.toml"),
            io::Cursor::new(input),
            &mut output,
            OutputMode::Jsonl,
            Lane::Interpreter,
        )
        .unwrap();
        let rows: Vec<Value> = String::from_utf8(output)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(rows.len(), 4);
        assert_eq!(rows[0]["event"], "started");
        assert_eq!(rows[1]["event"], "status");
        assert_eq!(rows[2]["message"], "request id is stale");
        assert_eq!(rows[3]["message"], "malformed control frame");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn jsonl_plan_and_activation_keep_the_session_in_process() {
        let root = fixture();
        let frames = [
            "{\"schema\":\"semaprax.hot-reload-control.v1\",\"id\":1,\"op\":\"start\"}\n",
            "{\"schema\":\"semaprax.hot-reload-control.v1\",\"id\":2,\"op\":\"plan\"}\n",
            "{\"schema\":\"semaprax.hot-reload-control.v1\",\"id\":3,\"op\":\"activate\"}\n",
            "{\"schema\":\"semaprax.hot-reload-control.v1\",\"id\":4,\"op\":\"stop\"}\n",
        ];
        let mut output = Vec::new();
        run_jsonl(
            root.join("semaprax.toml"),
            RewriteBeforePlan::new(&root, frames),
            &mut output,
            OutputMode::Jsonl,
            Lane::Interpreter,
        )
        .unwrap();
        let rows: Vec<Value> = String::from_utf8(output)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(rows[1]["event"], "candidate_admitted");
        assert_eq!(rows[1]["plan"]["decision"], "eligible_code_replacement");
        assert!(rows[1]["phase_timings_ns"]["source_admission_check_ns"]
            .as_u64()
            .is_some_and(|value| value > 0));
        assert!(rows[1]["phase_timings_ns"]["candidate_preparation_ns"]
            .as_u64()
            .is_some_and(|value| value > 0));
        assert_eq!(rows[2]["event"], "activated");
        assert_eq!(rows[2]["generation"], 1);
        assert!(rows[2]["phase_timings_ns"]["activation_pivot_ns"]
            .as_u64()
            .is_some());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn dev_invocation_summaries_keep_all_outcomes_distinct() {
        use semaprax::cleanup_plan::{ContractPhase, StatusCase};
        use semaprax::conformance::NormalizedStatus;
        use ProjectPreparedExecutionOutcome as Outcome;
        for (outcome, text) in [
            (Outcome::Returned(-12), "returned -12"),
            (Outcome::FuelExhausted, "step budget exhausted"),
            (Outcome::CallDepthExceeded, "call-depth bound exceeded"),
            (
                Outcome::Cancelled { before_step: 8 },
                "cancelled before step 8",
            ),
            (
                Outcome::LanguageFailure(NormalizedStatus::arithmetic(StatusCase::DivisionByZero)),
                "language failure semaprax.arithmetic.v1/4 (division by zero)",
            ),
            (
                Outcome::LanguageFailure(NormalizedStatus::contract(ContractPhase::Requires)),
                "language failure semaprax.contract.v1/1 (a `requires` precondition was false)",
            ),
        ] {
            let value = invocation(&outcome, 7, None, OutputMode::Human);
            assert_eq!(value, Value::String(format!("{text}, steps used 7")));
        }
    }

    #[test]
    fn dev_response_limit_counts_utf8_bytes_and_final_lf_in_both_modes() {
        for mode in [OutputMode::Jsonl, OutputMode::Human] {
            let mut output = Vec::new();
            write_error(&mut output, mode, 1, "é").unwrap();
            let padding = MAX_RESPONSE_BYTES - output.len();
            let exact = format!("é{}", "a".repeat(padding));
            output.clear();
            write_error(&mut output, mode, 1, &exact).unwrap();
            assert_eq!(output.len(), MAX_RESPONSE_BYTES);
            assert_eq!(output.last(), Some(&b'\n'));
            assert!(std::str::from_utf8(&output).unwrap().contains(&exact));
            output.clear();
            assert_eq!(write_error(&mut output, mode, 1, &(exact + "a")), Err(1));
            assert!(output.is_empty());
        }
    }

    #[test]
    fn human_mode_renders_saved_session_status_without_json() {
        let root = fixture();
        let input = concat!(
            "{\"schema\":\"semaprax.hot-reload-control.v1\",\"id\":1,\"op\":\"start\"}\n",
            "{\"schema\":\"semaprax.hot-reload-control.v1\",\"id\":2,\"op\":\"status\"}\n",
            "{\"schema\":\"semaprax.hot-reload-control.v1\",\"id\":3,\"op\":\"stop\"}\n"
        );
        let mut output = Vec::new();
        run_jsonl(
            root.join("semaprax.toml"),
            io::Cursor::new(input),
            &mut output,
            OutputMode::Human,
            Lane::Interpreter,
        )
        .unwrap();
        let rendered = String::from_utf8(output).unwrap();
        assert!(rendered.contains("SEMAPRAX dev started"));
        assert!(rendered.contains("SEMAPRAX dev status"));
        assert!(!rendered.contains('{'));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn source_agent_lane_refuses_start_without_creating_a_session() {
        let root = fixture();
        let input = concat!(
            "{\"schema\":\"semaprax.hot-reload-control.v1\",\"id\":1,\"op\":\"start\"}\n",
            "{\"schema\":\"semaprax.hot-reload-control.v1\",\"id\":2,\"op\":\"status\"}\n",
            "{\"schema\":\"semaprax.hot-reload-control.v1\",\"id\":3,\"op\":\"stop\"}\n"
        );
        let mut output = Vec::new();
        run_jsonl(
            root.join("semaprax.toml"),
            io::Cursor::new(input),
            &mut output,
            OutputMode::Jsonl,
            Lane::SourceAgentUnsupported,
        )
        .unwrap();
        let rows = String::from_utf8(output)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).unwrap())
            .collect::<Vec<_>>();
        assert_eq!(rows[0]["event"], "rejected");
        assert_eq!(
            rows[0]["message"],
            "source-Agent development sessions require the authenticated source-live migration adapter"
        );
        assert_eq!(rows[1]["message"], "session is not started");
        assert_eq!(rows[2]["event"], "stopped");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn human_terminal_uncertainty_matches_the_machine_field() {
        let value = json!({
            "schema": SCHEMA,
            "id": 7,
            "event": "activation_rejected",
            "generation": 3,
            "active_project_revision": "sha256:active",
            "terminal_uncertainty": true,
            "watch_state": "failed",
        });
        let mut output = Vec::new();
        write_json(OutputMode::Human, &mut output, value).unwrap();
        let rendered = String::from_utf8(output).unwrap();
        assert!(rendered.contains("activation_rejected"));
        assert!(rendered.contains("terminal_uncertainty"));
        assert!(rendered.contains("sha256:active"));
    }

    #[test]
    fn slow_consumer_receives_complete_ordered_bounded_frames() {
        let root = fixture();
        let input = concat!(
            "{\"schema\":\"semaprax.hot-reload-control.v1\",\"id\":1,\"op\":\"start\"}\n",
            "{\"schema\":\"semaprax.hot-reload-control.v1\",\"id\":2,\"op\":\"status\"}\n",
            "{\"schema\":\"semaprax.hot-reload-control.v1\",\"id\":3,\"op\":\"stop\"}\n"
        );
        let mut output = SlowWriter::default();
        run_jsonl(
            root.join("semaprax.toml"),
            io::Cursor::new(input),
            &mut output,
            OutputMode::Jsonl,
            Lane::Interpreter,
        )
        .unwrap();
        assert!(output.writes > 3, "fixture must force partial writes");
        assert_eq!(output.flushes, 3);
        let rows = String::from_utf8(output.bytes)
            .unwrap()
            .lines()
            .map(|line| {
                assert!(line.len() <= MAX_RESPONSE_BYTES);
                serde_json::from_str::<Value>(line).unwrap()
            })
            .collect::<Vec<_>>();
        assert_eq!(
            rows.iter()
                .map(|row| row["event"].as_str())
                .collect::<Vec<_>>(),
            vec![Some("started"), Some("status"), Some("stopped")]
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn disconnected_consumer_exits_through_bounded_session_shutdown() {
        let root = fixture();
        let input = "{\"schema\":\"semaprax.hot-reload-control.v1\",\"id\":1,\"op\":\"start\"}\n";
        let mut output = RefusingWriter;
        assert_eq!(
            run_jsonl(
                root.join("semaprax.toml"),
                io::Cursor::new(input),
                &mut output,
                OutputMode::Jsonl,
                Lane::Interpreter,
            )
            .unwrap_err(),
            1
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[derive(Default)]
    struct SlowWriter {
        bytes: Vec<u8>,
        writes: usize,
        flushes: usize,
    }

    impl Write for SlowWriter {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            let count = bytes.len().min(3);
            self.bytes.extend_from_slice(&bytes[..count]);
            self.writes += 1;
            Ok(count)
        }

        fn flush(&mut self) -> io::Result<()> {
            self.flushes += 1;
            Ok(())
        }
    }

    struct RefusingWriter;

    impl Write for RefusingWriter {
        fn write(&mut self, _bytes: &[u8]) -> io::Result<usize> {
            Err(io::Error::new(
                io::ErrorKind::BrokenPipe,
                "fixture disconnect",
            ))
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    struct RewriteBeforePlan {
        root: PathBuf,
        frames: Vec<Vec<u8>>,
        index: usize,
        current: Vec<u8>,
    }

    impl RewriteBeforePlan {
        fn new(root: &std::path::Path, frames: [&str; 4]) -> Self {
            Self {
                root: root.to_path_buf(),
                frames: frames
                    .into_iter()
                    .map(str::as_bytes)
                    .map(Vec::from)
                    .collect(),
                index: 0,
                current: Vec::new(),
            }
        }
    }

    impl io::Read for RewriteBeforePlan {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            let available = self.fill_buf()?;
            let count = available.len().min(buffer.len());
            buffer[..count].copy_from_slice(&available[..count]);
            self.consume(count);
            Ok(count)
        }
    }

    impl BufRead for RewriteBeforePlan {
        fn fill_buf(&mut self) -> io::Result<&[u8]> {
            if self.current.is_empty() && self.index < self.frames.len() {
                if self.index == 1 {
                    let path = self.root.join("src/app.spx");
                    let source = fs::read_to_string(&path)?;
                    let changed = source.replacen("multiply(6, 7)", "multiply(6, 8)", 1);
                    assert_ne!(source, changed);
                    fs::write(
                        path,
                        semaprax::format::canonical(
                            &semaprax::parse(&changed, std::path::Path::new("src/app.spx"))
                                .unwrap(),
                        ),
                    )?;
                }
                self.current = self.frames[self.index].clone();
                self.index += 1;
            }
            Ok(&self.current)
        }

        fn consume(&mut self, amount: usize) {
            self.current.drain(..amount);
        }
    }
}
