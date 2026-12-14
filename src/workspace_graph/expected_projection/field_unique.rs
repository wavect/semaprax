//! Independent source-derived field-uniqueness callee replay at exact source
//! paths. It shares SPX-G173 with explicit sort keys: both are compiler-owned
//! literal descriptors that must equal retained HIR at each source identity.
#[path = "field_update.rs"]
mod field_update;
use super::sort_keys::{verify_descriptor, Descriptor};
use crate::ast::{ExprKind, Program};
use crate::diagnostic::Diagnostic;
use crate::hir;
use crate::workspace_graph::AuthoredDeclaration;
use std::collections::BTreeMap;

pub(super) fn verify(
    program: &Program,
    resolved: &hir::ResolvedProgram,
    authored: &BTreeMap<&str, AuthoredDeclaration<'_>>,
) -> Result<(), Vec<Diagnostic>> {
    field_update::verify(program, resolved, authored)?;
    verify_descriptor(
        program,
        resolved,
        authored,
        Descriptor {
            name: crate::vec_ops::field_unique::NAME,
            prefix: crate::vec_ops::field_unique::PREFIX,
            mismatch: "borrowed field uniqueness source descriptor disagrees with retained HIR",
            derive: |declaration, args| {
                let [source, literal] = args else { return None };
                if !matches!(source.kind, ExprKind::Var(_)) {
                    return None;
                }
                let ExprKind::String(field) = &literal.kind else {
                    return None;
                };
                crate::vec_ops::field_unique::source(declaration, field)?.identity()
            },
        },
    )
}

#[cfg(test)]
#[path = "field_unique/tests.rs"]
mod tests;
