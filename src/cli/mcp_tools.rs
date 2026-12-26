//! The MCP tools that teach, check, run and test.
//!
//! Source text is a call argument. The only files read are the manifest the
//! server was started with and the inputs it lists, through the authenticated
//! loader that `check` and `test` use. Nothing here writes a file, starts a
//! process or opens a connection.
//! `docs/PERSISTENT-SEMANTIC-SERVICE-MCP-V1.md` owns the tools and limits.
use std::fmt::Write as _;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use semaprax::diagnostic::{related, Diagnostic};
use semaprax::interpreter::{source_entry, InterpreterOptions};
use semaprax::parse;
use semaprax::project::type_detail::explain_saved;
use semaprax::project::{with_authenticated_project, ProjectExecutionOptions, ProjectRevision};
use semaprax::semantic_service_mcp::{McpToolAnswer, SemanticServiceMcpHost};
use serde_json::{json, Map, Value};

use super::super::source_execution::{contract_detail, interpretation_text};
use super::help;

const MAX_SOURCE: usize = 256 << 10;
const MAX_TOPIC: usize = 256;
/// A few seconds of interpretation, so one call cannot hold the session long.
const MAX_STEPS: usize = 20_000_000;
/// Bound of every answer; also the largest `max_bytes` a call may ask for.
const MAX_ANSWER: usize = 64 << 10;
/// Owned text one run may build; steps alone do not bound that memory.
const MAX_RUN_TEXT: usize = 64 << 20;
const MIN_HELP_BYTES: usize = 256;
const HELP_BYTES: usize = 16 << 10;
/// The name of a source argument in diagnostics.
const LABEL: &str = "source.spx";

const DEFECT: &str = "internal compiler failure; the session continues";
const CUT_ROWS: &str = "fix the first entries and call again";

const INSTRUCTIONS: &str = "Single-client server for the one Project it was started with. Read language_help before writing SEMAPRAX source and check_source after. check_project and test_project read that Project from disk again; the workspace tools keep one snapshot of it. No tool writes files, starts processes, uses the network or accepts a path to read.";

/// `Ok` is a success; `Err` sets the tool error flag.
type Answer = Result<String, String>;
type Arguments = Map<String, Value>;

pub(crate) struct ProjectTools {
    manifest: PathBuf,
}

impl ProjectTools {
    pub(crate) fn new(manifest: PathBuf) -> Self {
        Self { manifest }
    }

    fn check(&self, arguments: &Arguments) -> Answer {
        let detail = type_detail(arguments)?;
        with_authenticated_project(&self.manifest, |snapshot| {
            snapshot.check()?;
            Ok(format!("verified project {}", snapshot.manifest().name()))
        })
        .map_err(|errors| match detail {
            true => explain_saved(&self.manifest, errors),
            false => errors,
        })
        .map_err(|errors| self.refusal(errors))
    }

    /// The loader's rows. A directory without a manifest gets the next step,
    /// because the server runs there too.
    fn refusal(&self, mut errors: Vec<Diagnostic>) -> String {
        let missing = std::fs::symlink_metadata(&self.manifest)
            .is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound);
        if let Some(error) = errors.first_mut().filter(|_| missing) {
            error.help = Some(
                "this directory holds no `semaprax.toml`; add a project here and call again, the server needs no restart".to_owned(),
            );
        }
        rows(&errors)
    }

    fn test(&self, arguments: &Arguments) -> Answer {
        let defaults = ProjectExecutionOptions::default();
        let steps = number(arguments, "max_steps", defaults.max_steps, 1, MAX_STEPS)?;
        let options = ProjectExecutionOptions::new(defaults.max_bytes, steps)
            .map_err(|error| rows(&[error]))?;
        let (execution, laws) = with_authenticated_project(&self.manifest, |snapshot| {
            Ok((snapshot.execute_test(&options)?, snapshot.sample_laws()?))
        })
        .map_err(|errors| self.refusal(errors))?;
        let (passed, text) = super::project_runtime::test_text(&execution);
        let (failed, held, failures) = super::super::declared_tests::laws_text(&laws);
        let text = text + &held + &failures;
        if passed && failed == 0 {
            Ok(text)
        } else {
            Err(text)
        }
    }
}

impl SemanticServiceMcpHost for ProjectTools {
    fn tools(&self) -> Vec<Value> {
        let steps = json!({"type":"integer","minimum":1,"maximum":MAX_STEPS});
        let source = json!({"type":"string","maxLength":MAX_SOURCE});
        let help_bytes = json!({"type":"integer","minimum":MIN_HELP_BYTES,"maximum":MAX_ANSWER});
        vec![
            tool(
                "language_help",
                "Language guide, or one topic or SPX- code; `topics` and `codes` list them.",
                json!({"topic":{"type":"string"},"max_bytes":help_bytes.clone()}),
                &[],
            ),
            tool(
                "library_help",
                "Library modules, or signatures by module, name or ID; `find:<words>:0` searches.",
                json!({"query":{"type":"string"},"max_bytes":help_bytes}),
                &[],
            ),
            tool(
                "check_source",
                "Check one complete module.",
                json!({"source":source.clone(),"type_detail":{"type":"boolean"}}),
                &["source"],
            ),
            tool(
                "run_source",
                "Run `main` of one effect-free module; max_bytes bounds its text.",
                json!({
                    "source":source,
                    "max_steps":steps.clone(),
                    "max_bytes":{"type":"integer","minimum":1,"maximum":MAX_RUN_TEXT},
                }),
                &["source"],
            ),
            tool(
                "check_project",
                "Check the Project on disk.",
                json!({"type_detail":{"type":"boolean"}}),
                &[],
            ),
            tool(
                "test_project",
                "Run the Project's tests; max_steps bounds each test.",
                json!({"max_steps":steps}),
                &[],
            ),
        ]
    }

    fn instructions(&self) -> &str {
        INSTRUCTIONS
    }

    fn open_project(&self) -> Result<Arc<ProjectRevision>, String> {
        catch_unwind(AssertUnwindSafe(|| {
            with_authenticated_project(&self.manifest, |snapshot| Ok(snapshot.retain_revision()))
        }))
        .map_err(|_| DEFECT.to_owned())?
        .map_err(|errors| {
            let text = format!(
                "the workspace opens when the Project checks\n{}",
                self.refusal(errors)
            );
            bounded(text, MAX_ANSWER, CUT_ROWS)
        })
    }

    fn call(&self, name: &str, arguments: &Arguments) -> Option<McpToolAnswer> {
        let accepted: &[&str] = match name {
            "language_help" => &["topic", "max_bytes"],
            "library_help" => &["query", "max_bytes"],
            "check_source" => &["source", "type_detail"],
            "run_source" => &["source", "max_steps", "max_bytes"],
            "check_project" => &["type_detail"],
            "test_project" => &["max_steps"],
            _ => return None,
        };
        let kept = related::inspect(|kept| kept);
        // A compiler defect must not end the session of a long-lived client.
        let answer = catch_unwind(AssertUnwindSafe(|| {
            closed(name, arguments, accepted)?;
            match name {
                "language_help" => help_text(arguments, "topic", language),
                "library_help" => help_text(arguments, "query", library),
                "check_source" => check_source(arguments),
                "run_source" => run_source(arguments),
                "check_project" => self.check(arguments),
                _ => self.test(arguments),
            }
        }))
        .unwrap_or_else(|_| Err(DEFECT.to_owned()));
        let is_error = answer.is_err();
        let text = answer.unwrap_or_else(|error| error);
        // The answer is text now, so no diagnostic of this call may keep a location.
        debug_assert_eq!(related::inspect(|kept| kept), kept);
        Some(McpToolAnswer {
            text: bounded(text, MAX_ANSWER, CUT_ROWS),
            is_error,
        })
    }
}

fn tool(name: &str, description: &str, properties: Value, required: &[&str]) -> Value {
    let mut schema = json!({"type":"object","properties":properties,"additionalProperties":false});
    if !required.is_empty() {
        schema["required"] = json!(required);
    }
    json!({
        "name":name,
        "description":description,
        "inputSchema":schema,
        "annotations":{"readOnlyHint":true},
    })
}

fn closed(name: &str, arguments: &Arguments, accepted: &[&str]) -> Result<(), String> {
    match arguments
        .keys()
        .find(|key| !accepted.contains(&key.as_str()))
    {
        None => Ok(()),
        Some(_) => Err(format!("{name} accepts only {}", accepted.join(", "))),
    }
}

fn number(
    arguments: &Arguments,
    name: &str,
    default: usize,
    minimum: usize,
    maximum: usize,
) -> Result<usize, String> {
    let Some(value) = arguments.get(name) else {
        return Ok(default);
    };
    value
        .as_u64()
        .and_then(|value| usize::try_from(value).ok())
        .filter(|value| (minimum..=maximum).contains(value))
        .ok_or_else(|| format!("{name} must be an integer from {minimum} to {maximum}"))
}

fn source(arguments: &Arguments) -> Result<&str, String> {
    let source = arguments
        .get("source")
        .and_then(Value::as_str)
        .ok_or("source must be a string")?;
    if source.len() > MAX_SOURCE {
        return Err(format!("source exceeds {MAX_SOURCE} bytes"));
    }
    Ok(source)
}

/// The rows `check` prints: severity, code, message, position and help.
fn rows(diagnostics: &[Diagnostic]) -> String {
    let mut text = String::new();
    for diagnostic in diagnostics {
        // Enough to show that the final bound applies; the rest is not built.
        if text.len() > MAX_ANSWER {
            break;
        }
        writeln!(text, "{diagnostic}").expect("writing to a string cannot fail");
    }
    text
}

/// Whether a check explains its type mismatches, as `check --type-detail` does.
fn type_detail(arguments: &Arguments) -> Result<bool, String> {
    let value = arguments.get("type_detail");
    value.map_or(Ok(false), |value| {
        value
            .as_bool()
            .ok_or_else(|| "type_detail must be a boolean".to_owned())
    })
}

fn checked(source: &str, detail: bool) -> Result<(semaprax::ast::Program, String), String> {
    let program = parse(source, LABEL).map_err(|error| rows(&[error]))?;
    let mut diagnostics = semaprax::verify::analyze(&program).diagnostics;
    if detail {
        semaprax::typed_holes::explain_types(&program, &mut diagnostics);
    }
    let text = rows(&diagnostics);
    if diagnostics.iter().any(|item| item.severity.is_error()) {
        Err(text)
    } else {
        Ok((program, text))
    }
}

fn check_source(arguments: &Arguments) -> Answer {
    let detail = type_detail(arguments)?;
    checked(source(arguments)?, detail).map(|(_, warnings)| format!("verified\n{warnings}"))
}

fn run_source(arguments: &Arguments) -> Answer {
    let source = source(arguments)?;
    let defaults = InterpreterOptions::default();
    let steps = number(arguments, "max_steps", defaults.max_steps, 1, MAX_STEPS)?;
    let bytes = number(arguments, "max_bytes", MAX_RUN_TEXT, 1, MAX_RUN_TEXT)?;
    let options =
        InterpreterOptions::new(defaults.max_bytes, steps).map_err(|error| rows(&[error]))?;
    let (program, _) = checked(source, false)?;
    if !program.permits.is_empty() {
        let refusal = Diagnostic::io(
            "SPX-F102",
            format!(
                "run_source runs effect-free modules only; this module permits {}",
                program.permits.join(", ")
            ),
        )
        .with_help("return the result from `main` instead of writing it, or run the file with `semaprax run`");
        return Err(rows(&[refusal]));
    }
    let entry = program
        .functions
        .iter()
        .find(|function| function.name == "main")
        .ok_or("run_source needs `fn main() -> i64`")?;
    let label = Path::new(LABEL);
    let run = source_entry::interpret_text(source, label, &entry.stable_id, &options, bytes as u64)
        .map_err(|errors| rows(&errors))?;
    let detail = contract_detail::single_file(label, source, run.failure.as_ref());
    interpretation_text("single-file", &run.envelope, &detail, || {
        let advice = if steps < MAX_STEPS {
            format!("max_steps accepts at most {MAX_STEPS}")
        } else {
            "that is the largest max_steps".to_owned()
        };
        format!("step budget of {steps} exhausted; {advice}")
    })
    .map_err(|error| rows(&[error]))?
    .map(|value| format!("returned {value}"))
}

fn language(topic: Option<&str>) -> Answer {
    let Some(topic) = topic else {
        return Ok(help::AUTHORING_GUIDE.to_owned());
    };
    if topic == "codes" || topic.starts_with("SPX-") {
        return help::diagnostic_entry(topic);
    }
    help::language_topic(topic).map_err(|error| format!("{error}\n{}", help::language_topics()))
}

fn library(query: Option<&str>) -> Answer {
    help::library_help(query).map_err(|error| {
        format!("{error}\nomit query for the module list, or search with `find:<words>:0`")
    })
}

fn help_text(arguments: &Arguments, key: &str, lookup: fn(Option<&str>) -> Answer) -> Answer {
    let limit = number(
        arguments,
        "max_bytes",
        HELP_BYTES,
        MIN_HELP_BYTES,
        MAX_ANSWER,
    )?;
    let selector = match arguments.get(key) {
        None => None,
        Some(Value::String(selector)) if selector.len() <= MAX_TOPIC => Some(selector.as_str()),
        Some(_) => {
            return Err(format!(
                "{key} must be a string of at most {MAX_TOPIC} bytes"
            ))
        }
    };
    let advice = "raise max_bytes or ask for a narrower topic";
    lookup(selector)
        .map(|text| bounded(text, limit, advice))
        .map_err(|text| bounded(text, limit, advice))
}

/// Keep whole lines of an over-long text and say how much is missing.
fn bounded(mut text: String, limit: usize, advice: &str) -> String {
    if text.len() <= limit {
        return text;
    }
    let note = format!("[cut: {} bytes exceed {limit}; {advice}]", text.len());
    let mut end = limit.saturating_sub(note.len() + 1);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    end = text[..end].rfind('\n').unwrap_or(end);
    text.truncate(end);
    text.push('\n');
    text.push_str(&note);
    text
}
