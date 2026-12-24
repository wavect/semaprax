//! Exact standalone failure locations from the same evaluation as the outcome.
use super::*;
use serde_json::{json, Value as Json};

pub(super) const MAX_SOURCE: usize = 1024 * 1024;

/// Interpret one explicitly identified function and retain the failing frame.
/// Receipt values have no authority to alter evaluation or commit a repair.
pub fn run(
    path: &Path,
    function: &str,
    arguments: &[String],
    options: &InterpreterOptions,
) -> Result<Interpretation, Vec<Diagnostic>> {
    InterpreterOptions::new(options.max_bytes, options.max_steps).map_err(|e| vec![e])?;
    if function.len() > 512 || arguments.len() > 256 || arguments.iter().any(|arg| arg.len() > 256)
    {
        return Err(vec![option_error(
            "failure-site selector or argument limit exceeded".into(),
        )]);
    }
    if arguments.iter().any(|arg| arg.starts_with(['[', '"'])) {
        return Err(vec![argument_error(
            "failure-site takes only scalar arguments".into(),
        )]);
    }
    interpret_worker(
        path,
        function,
        arguments,
        options,
        SourceProfile::Legacy,
        EntryMode::FailureSite,
    )
}

pub(super) struct Facts<'a> {
    pub(super) source: &'a str,
    pub(super) revision: &'a str,
    pub(super) function: &'a str,
    pub(super) arguments: &'a [(String, ArgumentValue)],
    pub(super) steps_used: usize,
    pub(super) options: &'a InterpreterOptions,
    pub(super) outcome: OutcomeJson,
    pub(super) failure: Option<FailureDetail>,
}

fn position(prefix: &str) -> Json {
    // LSP recognizes LF, CRLF and bare CR as line endings.
    let mut line = 0;
    let mut column = 0;
    let mut previous_cr = false;
    for ch in prefix.chars() {
        match ch {
            '\r' | '\n' => {
                if ch != '\n' || !previous_cr {
                    line += 1;
                }
                column = 0;
            }
            _ => column += ch.len_utf16(),
        }
        previous_cr = ch == '\r';
    }
    json!({"line": line, "character": column})
}

fn site(
    source: &str,
    fail: &ContractFailureDetail,
    status: &Json,
) -> Result<Json, Vec<Diagnostic>> {
    let expected = crate::runtime_status::normalize_contract(fail.phase);
    let normalized: Json = serde_json::from_str(&expected.to_json())
        .map_err(|_| vec![guard_error("invalid contract status")])?;
    if &normalized != status {
        return Err(vec![guard_error(
            "contract frame disagrees with selected failure",
        )]);
    }
    let start = fail.clause_span.start;
    let end = fail.clause_span.end;
    let text = source
        .get(start..end)
        .filter(|text| !text.is_empty())
        .ok_or_else(|| vec![guard_error("contract clause outside checked source")])?;
    let arguments: Vec<_> = fail
        .arguments
        .iter()
        .map(|a| json!({"name":a.name, "type":a.ty, "value":a.value}))
        .collect();
    Ok(json!({
        "function":fail.function_id, "phase":fail.phase_text(), "index":fail.clause_index,
        "clause":fail.clause_id, "arguments":arguments, "text":text, "start":start, "end":end,
        "range":{"start":position(&source[..start]), "end":position(&source[..end])}
    }))
}

impl Facts<'_> {
    pub(super) fn render(self) -> Result<Interpretation, Vec<Diagnostic>> {
        let outcome: Json = serde_json::from_str(&self.outcome.json)
            .map_err(|_| vec![guard_error("invalid interpreter outcome")])?;
        // v1 locates contract clauses only; `run` reports the other failures.
        let location = match self.failure.as_ref().and_then(FailureDetail::contract) {
            Some(fail) => site(self.source, fail, &outcome["status"])?,
            None if outcome["status"]["class"] == "contract" => {
                return Err(vec![guard_error("missing selected contract frame")])
            }
            None => Json::Null,
        };
        let arguments: Vec<_> = self
            .arguments
            .iter()
            .map(|(name, v)| json!({"name":name, "type":v.type_text(), "value":v.render()}))
            .collect();
        let envelope = json!({
            "schema":"semaprax.failure-site.v1","authority":"none","source":source_digest(self.source),
            "revision":self.revision,"function":self.function,"arguments":arguments,
            "max_steps":self.options.max_steps,"steps_used":self.steps_used,"max_bytes":self.options.max_bytes,
            "outcome":outcome,"site":location
        }).to_string();
        if envelope.len() >= self.options.max_bytes {
            return Err(vec![Diagnostic::io(
                "SPX-F104",
                "failure-site exceeds max-bytes",
            )]);
        }
        Ok(Interpretation {
            envelope,
            failure: None,
            returned: self.outcome.kind == OUTCOME_RETURNED,
        })
    }
}
