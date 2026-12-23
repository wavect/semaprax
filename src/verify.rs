//! Compatibility facade for source-level semantic verification.
//!
//! New compiler stages should consume [`crate::hir`] so resolved identities and
//! validated types remain the shared semantic boundary. This module stays
//! public for callers that need the established parsed-source diagnostics.

use crate::ast::Program;
use crate::diagnostic::Diagnostic;

/// Verify parsed source while preserving the established diagnostic contract.
pub fn verify(program: &Program) -> Vec<Diagnostic> {
    let mut diagnostics = crate::source_verify::verify(program);
    // Reports and editors stop here without resolving, so the one refusal that
    // needs the class of a receiver joins the source diagnostics.
    let mut errors = diagnostics.iter().filter(|item| item.severity.is_error());
    let library = match (errors.next(), errors.next()) {
        (None, _) => false,
        (Some(only), None) if only.code == "SPX-T105" => true,
        _ => return without_main_warning(program, diagnostics),
    };
    diagnostics.extend(crate::hir::loop_method_refusal(program, library));
    without_main_warning(program, diagnostics)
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
