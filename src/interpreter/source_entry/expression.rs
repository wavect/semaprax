//! Evaluation of one explicit zero-argument function of a checked, caller-owned
//! module. The result may be any admitted scalar or an owned `string`, as for
//! `interpret`. No file is read and no effect provider exists on this route.

use super::{exhausted, on_evaluation_thread, CheckedSource, EnvelopeUse};
use crate::hir::{ResolvedExprKind, ResolvedProgram, ResolvedStatement};
use crate::interpreter::{
    interpret_program_on_current_thread, Diagnostic, EntryMode, Interpretation, InterpreterOptions,
    SourceProfile, Utf8MaterializationBudget,
};
use std::path::Path;

/// Evaluate `entry_id` with the canonical profile, or with the internal String
/// profile where that refuses. `text_bytes` bounds all owned text of the run.
/// The envelope names no graph revision; callers read only its outcome.
pub fn evaluate(
    label: &Path,
    checked: CheckedSource<'_>,
    entry_id: &str,
    options: &InterpreterOptions,
    text_bytes: u64,
) -> Result<Interpretation, Vec<Diagnostic>> {
    InterpreterOptions::new(options.max_bytes, options.max_steps).map_err(|error| vec![error])?;
    let attempt = |profile| {
        on_evaluation_thread(|| {
            interpret_program_on_current_thread(
                checked.program,
                label,
                checked.text,
                None,
                Utf8MaterializationBudget::Bytes(text_bytes),
                entry_id,
                &[],
                options,
                profile,
                EntryMode::Explicit,
                EnvelopeUse::OutcomeOnly,
            )
        })
    };
    attempt(SourceProfile::Legacy).or_else(|errors| {
        attempt(SourceProfile::InternalStrings)
            // Keep a budget refusal of the profile that did run the program.
            .map_err(|second| if exhausted(&second) { second } else { errors })
    })
}

/// The checked type of the last outermost `let name` of `entry_id`, in source
/// spelling. This is the checker's own binding type, never a second inference.
pub fn binding_type(program: &ResolvedProgram, entry_id: &str, name: &str) -> Option<String> {
    let function = program
        .functions
        .iter()
        .find(|function| function.id.as_str() == entry_id)?;
    let ResolvedExprKind::Block { statements, .. } = &function.body.kind else {
        return None;
    };
    statements
        .iter()
        .rev()
        .find_map(|statement| match statement {
            ResolvedStatement::Let { binding, .. } if binding.name == name => {
                Some(crate::build_refusal::type_text(program, &binding.ty))
            }
            _ => None,
        })
}
