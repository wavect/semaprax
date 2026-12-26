//! Default source execution follows the verified declaration named main.
//! Automatic entry identities are permitted here only; the explicit-ID
//! interpretation and retained-call profiles keep their entry admission.
//! Callee identities are internal to one evaluation, so `run` and `interpret`
//! also call functions written without `@id`.

use super::{Diagnostic, Interpretation, InterpreterOptions, SourceProfile};
use std::path::Path;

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

fn on_evaluation_thread(
    evaluate: impl FnOnce() -> Result<Interpretation, Vec<Diagnostic>> + Send,
) -> Result<Interpretation, Vec<Diagnostic>> {
    // A WebAssembly host starts no thread. The caller's own stack serves, and
    // the depth check of each call measures it.
    if cfg!(any(target_arch = "wasm32", target_arch = "wasm64")) {
        return evaluate();
    }
    let observed = super::observation::current();
    let refusal = super::evaluation_stack::current();
    std::thread::scope(|scope| {
        std::thread::Builder::new()
            .name("semaprax-source-entry".to_owned())
            .stack_size(super::evaluation_stack_bytes())
            .spawn_scoped(scope, move || {
                super::observation::adopt(observed);
                super::evaluation_stack::adopt(refusal);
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
