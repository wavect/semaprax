//! Explicit bounded observation of completed and interrupted contract clauses.

use std::cell::RefCell;

#[derive(Clone, Debug, serde::Serialize)]
pub(crate) struct Event {
    function: String,
    phase: &'static str,
    clause: String,
    outcome: &'static str,
}

#[derive(Default)]
pub(crate) struct Collector {
    events: Vec<Event>,
    dropped: usize,
    limit: usize,
    bytes_left: usize,
}

thread_local! {
    static ACTIVE: RefCell<Option<Collector>> = const { RefCell::new(None) };
}

pub(super) fn begin(limit: usize, byte_limit: usize) {
    ACTIVE.with(|active| {
        *active.borrow_mut() = Some(Collector {
            limit,
            bytes_left: byte_limit,
            ..Collector::default()
        })
    });
}

pub(super) fn is_active() -> bool {
    ACTIVE.with(|active| active.borrow().is_some())
}

pub(super) fn finish() -> Collector {
    ACTIVE.with(|active| active.borrow_mut().take().expect("contract trace active"))
}

pub(super) fn record(function: &str, phase: &'static str, clause: &str, outcome: &'static str) {
    ACTIVE.with(|active| {
        if let Some(collector) = active.borrow_mut().as_mut() {
            let cost = function
                .len()
                .checked_add(clause.len())
                .and_then(|n| n.checked_mul(6))
                .and_then(|n| n.checked_add(200));
            if collector.dropped == 0
                && function.len() <= 512
                && clause.len() <= 512
                && collector.events.len() < collector.limit
                && cost.is_some_and(|n| n <= collector.bytes_left)
            {
                collector.bytes_left -= cost.expect("checked event size");
                collector.events.push(Event {
                    function: function.to_owned(),
                    phase,
                    clause: clause.to_owned(),
                    outcome,
                });
            } else {
                collector.dropped = collector.dropped.saturating_add(1);
            }
        }
    });
}

/// Evaluate one explicit, zero-argument i64 function against an unchanged source snapshot.
pub fn run(
    path: &std::path::Path,
    function: &str,
    options: &super::InterpreterOptions,
) -> Result<(String, bool), Vec<crate::diagnostic::Diagnostic>> {
    run_profile(path, function, options, super::SourceProfile::Legacy)
}

/// Trace a scalar entry with explicitly selected internal String signatures.
pub fn run_internal_strings(
    path: &std::path::Path,
    function: &str,
    options: &super::InterpreterOptions,
) -> Result<(String, bool), Vec<crate::diagnostic::Diagnostic>> {
    run_profile(
        path,
        function,
        options,
        super::SourceProfile::InternalStrings,
    )
}

fn run_profile(
    path: &std::path::Path,
    function: &str,
    options: &super::InterpreterOptions,
    profile: super::SourceProfile,
) -> Result<(String, bool), Vec<crate::diagnostic::Diagnostic>> {
    super::InterpreterOptions::new(options.max_bytes, options.max_steps)
        .map_err(|error| vec![error])?;
    if function.len() > 512 {
        return Err(vec![super::option_error(
            "contract trace function id exceeds 512 bytes".to_owned(),
        )]);
    }
    let canonical = crate::patch::canonical_source_path(path)?;
    let snapshot = crate::patch::read_source_snapshot_bounded(&canonical, 1024 * 1024, "SPX-F104")?;
    let program = crate::check(snapshot.source(), path)?;
    let revision = crate::graph::revision(&program);
    let resolved = crate::hir::resolve(&program)?;
    let (result, trace) = super::resolved_case::evaluate_contract_trace(
        &resolved,
        function,
        options.max_steps,
        4096,
        options.max_bytes.saturating_sub(4096),
        profile,
    )
    .map_err(|errors| match profile {
        super::SourceProfile::Legacy => {
            suggest_internal_strings(errors, &resolved, path, function, options)
        }
        super::SourceProfile::InternalStrings => errors,
    })?;
    crate::patch::validate_source_unchanged_bounded(&canonical, &snapshot, 1024 * 1024)?;
    let returned = matches!(
        result.outcome,
        super::PreparedResolvedEvaluationOutcome::ReturnedI64(_)
    );
    let outcome = match result.outcome {
        super::PreparedResolvedEvaluationOutcome::ReturnedI64(value) => {
            serde_json::json!({"kind":"returned", "value":value})
        }
        super::PreparedResolvedEvaluationOutcome::LanguageFailure(status) => {
            serde_json::json!({"kind":"failed", "status":serde_json::from_str::<serde_json::Value>(&status.to_json()).map_err(|_| vec![super::guard_error("contract status serialization failed")])?})
        }
        super::PreparedResolvedEvaluationOutcome::FuelExhausted => {
            serde_json::json!({"kind":"fuel_exhausted"})
        }
        super::PreparedResolvedEvaluationOutcome::CallDepthExceeded => {
            serde_json::json!({"kind":"call_depth_exceeded"})
        }
        _ => return Err(vec![super::guard_error("contract trace execution refused")]),
    };
    let schema = match profile {
        super::SourceProfile::Legacy => "semaprax.contract-trace.v1",
        super::SourceProfile::InternalStrings => INTERNAL_STRINGS_SCHEMA,
    };
    let report = serde_json::json!({"schema":schema, "revision":revision,
        "source":super::source_digest(snapshot.source()), "function":function,
        "outcome":outcome, "events":trace.events, "dropped":trace.dropped});
    let envelope = report.to_string();
    if envelope.len() >= options.max_bytes {
        return Err(vec![super::option_error(
            "contract trace exceeds max-bytes".to_owned(),
        )]);
    }
    Ok((envelope, returned))
}

const INTERNAL_STRINGS_SCHEMA: &str = "semaprax.contract-trace.internal-strings.v1";

/// Replace the help of an ordinary trace refusal when the internal-strings
/// trace admits the same selection. Nothing is evaluated here, and the code and
/// message stay those of the ordinary route.
fn suggest_internal_strings(
    mut errors: Vec<crate::diagnostic::Diagnostic>,
    program: &crate::hir::ResolvedProgram,
    path: &std::path::Path,
    function: &str,
    options: &super::InterpreterOptions,
) -> Vec<crate::diagnostic::Diagnostic> {
    let [error] = errors.as_mut_slice() else {
        return errors;
    };
    if error.code != "SPX-F102" {
        return errors;
    }
    let Some(name) = owned_string_blocker(program, function) else {
        return errors;
    };
    let (Some(file), Some(selection)) = (path.to_str().and_then(shell_word), shell_word(function))
    else {
        return errors;
    };
    let mut command =
        format!("semaprax interpret-strings {file} --function {selection} --contract-trace");
    if options.max_bytes != super::InterpreterOptions::default().max_bytes {
        command.push_str(&format!(" --max-bytes {}", options.max_bytes));
    }
    error.help = Some(format!(
        "function `{name}` takes or returns an owned `string`, which this trace does not admit; \
         run `{command}`, which reports the separate schema `{INTERNAL_STRINGS_SCHEMA}`"
    ));
    errors
}

/// The reachable function with an owned `string` signature that only the
/// internal-strings profile admits, provided that profile admits the whole
/// selection.
fn owned_string_blocker<'a>(
    program: &'a crate::hir::ResolvedProgram,
    selection: &str,
) -> Option<&'a str> {
    use crate::hir::ResolvedType;

    let widened = super::admitted_resolved_functions_with_profile(
        program,
        super::SourceProfile::InternalStrings,
    );
    let entry = widened.get(selection)?;
    if !entry.params.is_empty() || entry.return_type != ResolvedType::I64 {
        return None;
    }
    let closure = super::scan_closure(selection, &widened, program).ok()?;
    crate::hir::validate(program).ok()?;
    let ordinary = super::admitted_resolved_functions(program);
    closure
        .iter()
        .filter(|id| !ordinary.contains_key(id.as_str()))
        .filter_map(|id| widened.get(id.as_str()).copied())
        .find(|callee| {
            callee.return_type == ResolvedType::String
                || callee
                    .params
                    .iter()
                    .any(|parameter| parameter.ty == ResolvedType::String)
        })
        .map(|callee| callee.name.as_str())
}

/// One POSIX shell word, or `None` for text a terminal would not print as is.
fn shell_word(text: &str) -> Option<String> {
    if text.chars().any(|character| {
        character.is_control()
            || matches!(character, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
    }) {
        return None;
    }
    let plain = !text.is_empty()
        && text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"/._-+:@,".contains(&byte));
    Some(if plain {
        text.to_owned()
    } else {
        format!("'{}'", text.replace('\'', "'\\''"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contract_trace_records_nested_failure_and_truncation() {
        let source = r#"
module trace.test;
@id("test.helper") fn helper(x: i64) -> i64 requires x > 0 ensures result > 0 { x }
@id("test.pass") fn pass() -> i64 ensures result == 1 { helper(1) }
@id("test.fail") fn fail() -> i64 ensures result == 1 { helper(0) }
@id("app.main") fn main() -> i64 { 0 }
"#;
        let ast = crate::parse(source, "contract-trace.spx").unwrap();
        assert!(crate::verify::verify(&ast).is_empty());
        let program = crate::hir::resolve(&ast).unwrap();
        let (_, pass) = super::super::resolved_case::evaluate_contract_trace(
            &program,
            "test.pass",
            10000,
            32,
            65536,
            super::super::SourceProfile::Legacy,
        )
        .unwrap();
        assert_eq!(pass.events.len(), 3);
        assert!(pass.events.iter().all(|e| e.outcome == "passed"));
        let (_, failure) = super::super::resolved_case::evaluate_contract_trace(
            &program,
            "test.fail",
            10000,
            32,
            65536,
            super::super::SourceProfile::Legacy,
        )
        .unwrap();
        assert_eq!(failure.events.len(), 1);
        assert_eq!(failure.events[0].function, "test.helper");
        assert_eq!(failure.events[0].phase, "requires");
        assert_eq!(failure.events[0].outcome, "failed");
        let (_, truncated) = super::super::resolved_case::evaluate_contract_trace(
            &program,
            "test.pass",
            10000,
            1,
            65536,
            super::super::SourceProfile::Legacy,
        )
        .unwrap();
        assert_eq!(truncated.events.len(), 1);
        assert_eq!(truncated.dropped, 2);
        let (exhausted, _) = super::super::resolved_case::evaluate_contract_trace(
            &program,
            "test.pass",
            1,
            32,
            65536,
            super::super::SourceProfile::Legacy,
        )
        .unwrap();
        assert!(matches!(
            exhausted.outcome,
            super::super::PreparedResolvedEvaluationOutcome::FuelExhausted
        ));
        begin(1, 65536);
        record("f", "requires", &"x".repeat(513), "passed");
        let oversized = finish();
        assert!(oversized.events.is_empty());
        assert_eq!(oversized.dropped, 1);
    }
}
