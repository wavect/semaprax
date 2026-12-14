//! Independent source-derived scalar-field-update callee replay at exact source
//! paths. It shares SPX-G173 with explicit sort keys: both are compiler-owned
//! literal descriptors that must equal retained HIR at each source identity.
use super::super::sort_keys::{verify_descriptor, Descriptor};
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
    verify_descriptor(
        program,
        resolved,
        authored,
        Descriptor {
            name: crate::vec_ops::field_update::NAME,
            prefix: crate::vec_ops::field_update::PREFIX,
            mismatch: "scalar field update source descriptor disagrees with retained HIR",
            derive: |declaration, args| {
                let [_, _, _, literal] = args else {
                    return None;
                };
                let ExprKind::String(field) = &literal.kind else {
                    return None;
                };
                crate::vec_ops::field_update::source(declaration, field)?.identity()
            },
        },
    )
}
