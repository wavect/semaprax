//! Compatibility facade for source-level semantic verification.
//!
//! New compiler stages should consume [`crate::hir`] so resolved identities and
//! validated types remain the shared semantic boundary. This module stays
//! public for callers that need the established parsed-source diagnostics.

use crate::ast::Program;
use crate::diagnostic::Diagnostic;

/// Verify parsed source while preserving the established diagnostic contract.
pub fn verify(program: &Program) -> Vec<Diagnostic> {
    without_main_warning(program, crate::source_verify::verify(program))
}

/// [`crate::hir::analyze`] with the diagnostics of [`verify`].
pub fn analyze(program: &Program) -> crate::hir::Analysis {
    let mut analysis = crate::hir::analyze(program);
    analysis.diagnostics = without_main_warning(program, analysis.diagnostics);
    analysis
}

/// The warning for a missing `@id` says that a rename changes the identity.
/// The entry function must be named `main`, so it does not apply there.
fn without_main_warning(program: &Program, mut found: Vec<Diagnostic>) -> Vec<Diagnostic> {
    let main = program
        .functions
        .iter()
        .find(|function| function.name == "main" && !function.explicit_id);
    if let Some(main) = main {
        found.retain(|item| item.code != "SPX-S103" || item.span != Some(main.name_span));
    }
    found
}
