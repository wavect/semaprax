//! Default source execution follows the verified declaration named main.
//! Automatic entry identities are permitted here only; the explicit-ID
//! interpretation and retained-call profiles keep their entry admission.
//! Callee identities are internal to one evaluation, so `run` and `interpret`
//! also call functions written without `@id`.

use super::{Diagnostic, Interpretation, InterpreterOptions, SourceProfile};
use std::path::Path;

pub mod expression;

pub fn interpret(
    source_path: &Path,
    entry_id: &str,
    options: &InterpreterOptions,
) -> Result<Interpretation, Vec<Diagnostic>> {
    execute(source_path, entry_id, options, SourceProfile::Legacy)
}

pub fn interpret_internal_strings(
    source_path: &Path,
    entry_id: &str,
    options: &InterpreterOptions,
) -> Result<Interpretation, Vec<Diagnostic>> {
    execute(
        source_path,
        entry_id,
        options,
        SourceProfile::InternalStrings,
    )
}

/// Evaluate caller-owned text with the profiles `run` uses for a file. No file
/// is read; `label` only names the source in diagnostics and the envelope.
/// `text_bytes` bounds all owned text the run builds, which steps do not.
/// Refusal by both profiles reports the effect-free profile's diagnostics.
pub fn interpret_text(
    source: &str,
    label: &Path,
    entry_id: &str,
    options: &InterpreterOptions,
    text_bytes: u64,
) -> Result<Interpretation, Vec<Diagnostic>> {
    execute_source(
        Some((source, text_bytes)),
        label,
        entry_id,
        options,
        SourceProfile::Legacy,
    )
    .or_else(|errors| {
        execute_source(
            Some((source, text_bytes)),
            label,
            entry_id,
            options,
            SourceProfile::InternalStrings,
        )
        // Keep a budget refusal of the profile that did run the program.
        .map_err(|second| if exhausted(&second) { second } else { errors })
    })
}

fn exhausted(errors: &[Diagnostic]) -> bool {
    errors.iter().any(|error| error.code == "SPX-F104")
}

fn execute(
    source_path: &Path,
    entry_id: &str,
    options: &InterpreterOptions,
    profile: SourceProfile,
) -> Result<Interpretation, Vec<Diagnostic>> {
    execute_source(None, source_path, entry_id, options, profile)
}

fn execute_source(
    text: Option<(&str, u64)>,
    source_path: &Path,
    entry_id: &str,
    options: &InterpreterOptions,
    profile: SourceProfile,
) -> Result<Interpretation, Vec<Diagnostic>> {
    InterpreterOptions::new(options.max_bytes, options.max_steps).map_err(|error| vec![error])?;
    let mode = super::EntryMode::AutomaticMain;
    on_evaluation_thread(|| match text {
        Some((text, bytes)) => super::interpret_source_on_current_thread(
            source_path,
            text,
            None,
            super::Utf8MaterializationBudget::Bytes(bytes),
            entry_id,
            &[],
            options,
            profile,
            mode,
        ),
        None => {
            super::interpret_on_current_thread(source_path, entry_id, &[], options, profile, mode)
        }
    })
}

/// A program that the caller has parsed and verified, with its text.
#[derive(Clone, Copy)]
pub struct CheckedSource<'a> {
    pub program: &'a crate::ast::Program,
    pub text: &'a str,
}

/// What becomes of the envelope of an evaluation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EnvelopeUse {
    Published,
    /// Only the outcome is read from it, so it names no graph revision. The
    /// revision takes most of the time of a short run: its formatter first
    /// proves the renderer of the canonical text.
    OutcomeOnly,
}

impl EnvelopeUse {
    pub(super) fn revision(self, program: &crate::ast::Program) -> String {
        match self {
            Self::Published => crate::graph::revision(program),
            // As long as a revision, so a byte budget admits the same runs.
            Self::OutcomeOnly => format!("{:<71}", "not computed"),
        }
    }
}

/// Evaluate a checked file as `run` does: with the canonical profile, or with
/// the internal String profile where that refuses. Refusal by both reports the
/// canonical profile's diagnostics. The file is parsed again only when it no
/// longer has the checked text.
pub fn interpret_checked(
    source_path: &Path,
    checked: CheckedSource<'_>,
    entry_id: &str,
    options: &InterpreterOptions,
    envelope_use: EnvelopeUse,
) -> Result<Interpretation, Vec<Diagnostic>> {
    InterpreterOptions::new(options.max_bytes, options.max_steps).map_err(|error| vec![error])?;
    let attempt = |profile| {
        on_evaluation_thread(|| {
            let mode = super::EntryMode::AutomaticMain;
            let held = super::HeldSource::read(source_path, profile, mode)?;
            let budget = super::Utf8MaterializationBudget::UnlimitedLegacy;
            if held.snapshot.source() != checked.text {
                super::observation::bind_source(held.snapshot.source());
                return super::interpret_source_on_current_thread(
                    source_path,
                    held.snapshot.source(),
                    Some(&held),
                    budget,
                    entry_id,
                    &[],
                    options,
                    profile,
                    mode,
                );
            }
            super::interpret_program_on_current_thread(
                checked.program,
                source_path,
                checked.text,
                Some(&held),
                budget,
                entry_id,
                &[],
                options,
                profile,
                mode,
                envelope_use,
            )
        })
    };
    attempt(SourceProfile::Legacy)
        .or_else(|errors| attempt(SourceProfile::InternalStrings).map_err(|_| errors))
}

/// Evaluate a program that was joined from several files, so that no one file
/// has its text (`crate::project::ProjectProgram`). `text_bytes` bounds all
/// owned text the run builds; without it the run has the bounds of `run`.
pub fn interpret_linked(
    label: &Path,
    checked: CheckedSource<'_>,
    entry_id: &str,
    options: &InterpreterOptions,
    text_bytes: Option<u64>,
    envelope_use: EnvelopeUse,
) -> Result<Interpretation, Vec<Diagnostic>> {
    InterpreterOptions::new(options.max_bytes, options.max_steps).map_err(|error| vec![error])?;
    let attempt = |profile| {
        on_evaluation_thread(|| {
            super::interpret_program_on_current_thread(
                checked.program,
                label,
                checked.text,
                None,
                text_bytes.map_or(
                    super::Utf8MaterializationBudget::UnlimitedLegacy,
                    super::Utf8MaterializationBudget::Bytes,
                ),
                entry_id,
                &[],
                options,
                profile,
                super::EntryMode::AutomaticMain,
                envelope_use,
            )
        })
    };
    attempt(SourceProfile::Legacy).or_else(|errors| {
        attempt(SourceProfile::InternalStrings)
            // Keep a budget refusal of the profile that did run the program.
            .map_err(|second| if exhausted(&second) { second } else { errors })
    })
}

pub(super) fn on_evaluation_thread<T: Send>(
    evaluate: impl FnOnce() -> Result<T, Vec<Diagnostic>> + Send,
) -> Result<T, Vec<Diagnostic>> {
    // A WebAssembly host starts no thread. The caller's own stack serves, and
    // the depth check of each call measures it.
    if cfg!(any(target_arch = "wasm32", target_arch = "wasm64")) {
        return evaluate();
    }
    let observed = super::observation::current();
    let refusal = super::evaluation_stack::current();
    let deadline = super::private_deadline::current();
    std::thread::scope(|scope| {
        std::thread::Builder::new()
            .name("semaprax-source-entry".to_owned())
            .stack_size(super::evaluation_stack_bytes())
            .spawn_scoped(scope, move || {
                super::observation::adopt(observed);
                super::evaluation_stack::adopt(refusal);
                super::private_deadline::adopt(deadline);
                evaluate()
            })
            .map_err(|error| {
                vec![super::guard_error(&format!(
                    "source entry evaluation thread failed: {error}"
                ))]
            })?
            .join()
            .unwrap_or_else(|_| {
                Err(vec![super::guard_error(
                    "source entry evaluation thread panicked",
                )])
            })
    })
}

pub(super) fn admit_automatic(function: &crate::ast::Function, allow_automatic_main: bool) -> bool {
    allow_automatic_main && function.name == "main" && !function.explicit_id
}

pub(super) fn include_entry<'a>(
    admitted: &mut std::collections::BTreeMap<&'a str, &'a crate::hir::ResolvedFunction>,
    entry: &'a crate::hir::ResolvedFunction,
    automatic_main: bool,
) {
    if automatic_main {
        admitted.insert(entry.id.as_str(), entry);
    }
}

/// Admits reachable functions that were written without `@id`.
///
/// The identity of a callee never reaches the caller of these routes: their
/// envelopes name the selected entry only, and the evaluator uses the
/// revision's own automatic identity as a lookup key. Routes that record,
/// export or replay a callee's identity do not call this.
pub(super) fn include_automatic_callees<'a>(
    admitted: &mut std::collections::BTreeMap<&'a str, &'a crate::hir::ResolvedFunction>,
    program: &'a crate::hir::ResolvedProgram,
    profile: SourceProfile,
) {
    for function in &program.functions {
        if has_origin(program, function, crate::hir::IdentityOrigin::Automatic)
            && super::profile_signature_is_admitted(function, program, profile)
        {
            admitted.insert(function.id.as_str(), function);
        }
    }
}

/// Identity rule of the single-file host routes: a callee may be automatic or
/// the check that a record's `requires` clauses synthesize,
/// but an automatic entry must be the declared `main`.
pub(super) fn identity_is_admitted(
    program: &crate::hir::ResolvedProgram,
    function: &crate::hir::ResolvedFunction,
    entry_id: &str,
) -> bool {
    use crate::hir::IdentityOrigin::{Automatic, Explicit};
    has_origin(program, function, Explicit)
        || resolved_main(program, function, entry_id)
        || (function.id.as_str() != entry_id
            && (has_origin(program, function, Automatic)
                || crate::hir::record_invariants::is_synthesized(&function.name)))
}

fn has_origin(
    program: &crate::hir::ResolvedProgram,
    function: &crate::hir::ResolvedFunction,
    origin: crate::hir::IdentityOrigin,
) -> bool {
    program
        .declarations
        .declaration(&function.id)
        .is_some_and(|declaration| declaration.identity_origin == origin)
}

fn resolved_main(
    program: &crate::hir::ResolvedProgram,
    function: &crate::hir::ResolvedFunction,
    entry_id: &str,
) -> bool {
    function.name == "main" && function.id.as_str() == entry_id && program.entrypoint == function.id
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOURCE: &str = "module app.main;\n\n@id(\"main\")\nfn main() -> i64\n{\n    1 + 2\n}\n";

    #[test]
    fn the_evaluation_thread_observes_the_deadline_of_its_caller() {
        use crate::interpreter::private_deadline::{CaseBudget, CaseRun};
        use std::time::Duration;
        let returned = || {
            let options = InterpreterOptions::default();
            interpret_text(SOURCE, Path::new("app.spx"), "main", &options, 0)
                .unwrap()
                .returned
        };
        let mut stopped = None;
        let passed = CaseBudget::with_clock(Duration::ZERO, || Duration::ZERO);
        let run = passed.run(|| stopped = Some(returned()));
        assert_eq!(run, CaseRun::TimedOut);
        assert_eq!(stopped, Some(false));
        let ample = CaseBudget::with_clock(Duration::MAX, || Duration::ZERO);
        assert_eq!(ample.run(returned), CaseRun::Finished(true));
        assert!(returned());
    }

    #[test]
    fn a_checked_file_runs_as_it_does_from_its_path() {
        let path = std::env::temp_dir().join(format!("spx-checked-{}.spx", std::process::id()));
        std::fs::write(&path, SOURCE).unwrap();
        let options = InterpreterOptions::default();
        let program = crate::parse(SOURCE, &path).unwrap();
        let run = |text, envelope_use| {
            let checked = CheckedSource {
                program: &program,
                text,
            };
            interpret_checked(&path, checked, "main", &options, envelope_use)
                .unwrap()
                .envelope
        };
        let published = interpret(&path, "main", &options).unwrap().envelope;
        assert_eq!(run(SOURCE, EnvelopeUse::Published), published);
        // A file that changed after the check runs with its own text.
        assert_eq!(run("", EnvelopeUse::OutcomeOnly), published);
        let outcome = run(SOURCE, EnvelopeUse::OutcomeOnly);
        let _ = std::fs::remove_file(&path);
        assert_eq!(outcome.len(), published.len());
        let read = |text: &str| serde_json::from_str::<serde_json::Value>(text).unwrap();
        assert_eq!(
            read(&outcome)["payload"]["outcome"],
            read(&published)["payload"]["outcome"]
        );
    }
}

#[cfg(test)]
mod checked_u32 {
    use super::*;
    use crate::interpreter::{verify_envelope, MAX_STEPS_LIMIT};
    use serde_json::{json, Value};

    fn run(source: &str, id: &str) -> (Interpretation, Value) {
        let options = InterpreterOptions::new(65_536, 160_000_000).unwrap();
        let label = Path::new("word.spx");
        let run = interpret_text(source, label, id, &options, 0).unwrap();
        verify_envelope(&run.envelope).unwrap();
        let envelope: Value = serde_json::from_str(&run.envelope).unwrap();
        let payload = &envelope["payload"];
        assert_eq!(payload["schema"], "semaprax.interpret.v1");
        assert_eq!(
            payload["function"],
            json!({"stable_id": id, "name": "main"})
        );
        assert_eq!(payload["arguments"], json!([]));
        assert_eq!(payload["source"]["path"], "word.spx");
        let program = crate::parse(source, label).unwrap();
        assert_eq!(
            payload["source"]["revision"],
            crate::graph::revision(&program)
        );
        assert_eq!(
            payload["source"]["sha256"],
            super::super::source_digest(source)
        );
        assert_eq!(
            payload["limits"],
            json!({"max_bytes": 65536, "max_steps": 160000000})
        );
        let steps = payload["fuel"]["steps_used"].as_u64().unwrap();
        assert!((1..=160_000_000).contains(&steps));
        assert_eq!(
            payload["fuel"],
            json!({"budget": 160000000, "steps_used": steps, "exhausted": false})
        );
        (run, payload["outcome"].clone())
    }

    #[test]
    fn staged_u32_pinned_calls_keep_the_i64_envelope_and_checked_overflow() {
        for (case, source, expected) in [
            (
                "success",
                include_str!(
                    "../../benchmarks/bend2-law-v1/fixtures/semaprax-checked-u32-success-v1.spx"
                ),
                Some("0"),
            ),
            (
                "boundary",
                include_str!(
                    "../../benchmarks/bend2-law-v1/fixtures/semaprax-checked-u32-boundary-v2.spx"
                ),
                Some("4294967295"),
            ),
            (
                "overflow",
                include_str!(
                    "../../benchmarks/bend2-law-v1/fixtures/semaprax-checked-u32-overflow-v1.spx"
                ),
                None,
            ),
        ] {
            let (run, outcome) = run(source, &format!("law16.checked_u32_{case}.main"));
            assert_eq!(run.returned, expected.is_some());
            if let Some(value) = expected {
                assert!(run.failure.is_none());
                assert_eq!(
                    outcome,
                    json!({"kind":"returned", "type":"i64", "value":value})
                );
            } else {
                assert_eq!(
                    outcome,
                    json!({"kind":"failed", "status":{
                        "schema":"semaprax.status.v1", "domain_id":"semaprax.arithmetic.v1",
                        "code":1, "class":"arithmetic", "retryable":false
                    }})
                );
                let fault = run.failure.as_ref().unwrap().fault().unwrap();
                assert_eq!(fault.function_id, "law16.checked_u32_overflow.overflow");
                let span = fault.span.unwrap();
                assert_eq!(&source[span.start..span.end], "4294967295u32 + 1u32");
                assert_eq!(fault.operands.as_deref(), Some("4294967295u32 + 1u32"));
            }
        }
    }

    #[test]
    fn staged_u32_contract_failure_retains_phase_and_unsigned_values() {
        for (clause, phase, code, result) in [
            ("requires x < 4294967295u32", "requires", 1, None),
            ("ensures result < x", "ensures", 2, Some("4294967295u32")),
        ] {
            let source = format!(
                r#"module words;
                @id("checked") fn checked(x: u32) -> u32 {clause} {{ x }}
                @id("main") fn main() -> i64 {{ let ignored = checked(4294967295u32); 0 }}"#
            );
            let (run, outcome) = run(&source, "main");
            assert!(!run.returned);
            assert_eq!(outcome["status"]["domain_id"], "semaprax.contract.v1");
            assert_eq!(outcome["status"]["code"], code);
            let failure = run.failure.as_ref().unwrap().contract().unwrap();
            assert_eq!(failure.phase_text(), phase);
            assert_eq!(failure.function_id, "checked");
            assert_eq!(failure.arguments[0].ty, "u32");
            assert_eq!(failure.arguments[0].value, "4294967295u32");
            assert_eq!(failure.result.as_deref(), result);
        }
    }

    #[test]
    fn staged_u32_test_assertion_keeps_both_unsigned_operands() {
        use crate::interpreter::prepared::{
            PreparedCancellation, PreparedResolvedEvaluationOutcome,
        };
        let source = r#"module words;
            @id("test.words") fn test_words() -> i64 {
                assert(0u32 < 2147483648u32);
                assert_eq(4294967294u32 + 1u32, 0u32);
                0
            }
            @id("main") fn main() -> i64 { 0 }"#;
        let program = crate::check(source, "word.spx").unwrap();
        let resolved = crate::hir::resolve(&program).unwrap();
        let result = crate::interpreter::resolved_case::evaluate_resolved_zero_arg_i64_function(
            &resolved,
            "test.words",
            MAX_STEPS_LIMIT,
            false,
            PreparedCancellation::Never,
        )
        .unwrap();
        assert_eq!(
            result.outcome,
            PreparedResolvedEvaluationOutcome::ReturnedI64(2)
        );
        let comparison = result.decision.unwrap().comparison.unwrap();
        assert_eq!(comparison.left, "4294967295u32");
        assert_eq!(comparison.right, "0u32");
    }
}
