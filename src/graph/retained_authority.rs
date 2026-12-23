//! What the caller of a from-parts schema selection holds beside the parts.
use crate::hir::{ResolvedFunction, ResolvedProgram};

/// A function that only answers the renewal question holds no program, so a
/// lexical exit among its parts stays refused.
pub(crate) trait RetainedAuthority {
    /// Whether this function owes the ordinary `Vec` renewal.
    fn renews(&self, function: &ResolvedFunction) -> bool;

    /// The validated program that holds every one of the parts.
    fn program(&self) -> Option<&ResolvedProgram> {
        None
    }
}

impl<F: Fn(&ResolvedFunction) -> bool> RetainedAuthority for F {
    fn renews(&self, function: &ResolvedFunction) -> bool {
        self(function)
    }
}
