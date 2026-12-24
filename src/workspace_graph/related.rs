//! The file of a related location that another module declares.
//!
//! A module is verified with copies of the signatures it imports, so the
//! verifier reports a parameter of an imported function as if the caller's
//! file declared it. Only the graph holds every authored module.

use crate::ast::{Function, Program, TypeDeclarationKind};
use crate::diagnostic::{Diagnostic, RelatedLocation};

pub(super) fn place(mut errors: Vec<Diagnostic>, programs: &[Program]) -> Vec<Diagnostic> {
    for error in &mut errors {
        let Some(related) = &mut error.related else {
            continue;
        };
        related.update(|locations| {
            locations.retain_mut(|location| {
                let Some(owner) = location.owner.as_deref() else {
                    return true;
                };
                let provider = programs
                    .iter()
                    .find(|program| declares(program, owner, location));
                location.path = provider.map(|program| program.path.clone());
                provider.is_some()
            })
        });
    }
    errors
}

/// Identities are unique in a workspace. A copy that does not keep the
/// authored position of the parameter is not shown at all.
fn declares(program: &Program, owner: &str, location: &RelatedLocation) -> bool {
    let methods = program.types.iter().flat_map(|ty| match &ty.kind {
        TypeDeclarationKind::Class { methods, .. } => methods.as_slice(),
        _ => &[],
    });
    let declared = |function: &Function| {
        let mut spans = function.params.iter().map(|param| param.span);
        function.stable_id == owner && spans.any(|span| span == location.span)
    };
    program.functions.iter().chain(methods).any(declared)
}
