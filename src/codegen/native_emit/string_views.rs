//! Reachability and C runtime fragments for rooted owned-String views.

use std::collections::BTreeSet;

use crate::hir::{
    ResolvedExpr, ResolvedExprKind, ResolvedProgram, ResolvedStatement, ResolvedType,
};

pub(super) fn program_has_owned_string_byte_view(program: &ResolvedProgram) -> bool {
    if program
        .declarations
        .byte_slice_provenances()
        .any(|(_, provenance)| provenance.root_kind == crate::hir::ByteSliceRootKind::OwnedString)
    {
        return true;
    }
    // An inline fused view has no local Slice binding and hence no binding
    // provenance entry. Its authenticated field path still needs the Str ABI.
    let mut pending = Vec::new();
    for function in super::string_runtime_functions(program, true) {
        pending.push(&function.body);
        pending.extend(function.requires.iter().chain(&function.ensures));
    }
    while let Some(expression) = pending.pop() {
        if crate::vec_ops::string_slot::inspect(expression).is_some_and(|slot| slot.bytes)
            || is_projected_string_byte_view(program, expression)
            || matches!(
                &expression.kind,
                ResolvedExprKind::VecFieldRead { bytes: true, .. }
            )
        {
            return true;
        }
        pending.extend(super::resolved_expr_children(expression));
    }
    false
}

fn is_projected_string_byte_view(program: &ResolvedProgram, expression: &ResolvedExpr) -> bool {
    matches!(&expression.kind,
        ResolvedExprKind::BorrowPlace { operation, place }
            if operation.as_str() == crate::byte_ops::STR_AS_BYTES_ID
                && expression.ty == crate::hir::ResolvedType::SliceU8
                && crate::hir::projected_string_view::path_admitted(
                    &program.declarations, &place.projections))
}

pub(super) fn program_uses_string_as_str(
    program: &ResolvedProgram,
    include_instances: bool,
) -> bool {
    // A text of a node is as long as the string that it copies, so its views
    // take the same checks as a view of a string.
    if crate::recursive_variants::program_holds_texts(program) {
        return true;
    }
    // Every other `str` name comes from a parameter or a `let`. A fused byte view
    // passed straight to a call has no provenance entry, so a root outside this
    // set is an owned String.
    let mut borrowed = BTreeSet::new();
    let mut pending = Vec::new();
    for function in super::string_runtime_functions(program, include_instances) {
        let views = function.params.iter().filter(|p| p.ty == ResolvedType::Str);
        borrowed.extend(views.map(|param| &param.id));
        pending.push(&function.body);
        pending.extend(function.requires.iter().chain(&function.ensures));
    }
    while let Some(expression) = pending.pop() {
        if let ResolvedExprKind::Block { statements, .. }
        | ResolvedExprKind::VecConstructor { statements, .. } = &expression.kind
        {
            borrowed.extend(statements.iter().filter_map(|statement| match statement {
                ResolvedStatement::Let { binding, .. } if binding.ty == ResolvedType::Str => {
                    Some(&binding.id)
                }
                _ => None,
            }));
        }
        if crate::vec_ops::string_slot::inspect(expression).is_some()
            || matches!(&expression.kind,
                ResolvedExprKind::BorrowPlace { operation, place }
                    if operation.as_str() == crate::byte_ops::STR_AS_BYTES_ID
                        && expression.ty == ResolvedType::SliceU8
                        && place.projections.is_empty()
                        && !borrowed.contains(&place.root))
            || is_projected_string_byte_view(program, expression)
            || matches!(&expression.kind, ResolvedExprKind::VecFieldRead { element, field, .. }
                if crate::hir::vec_field::field(&program.declarations, element, field)
                    .is_some_and(|selected| selected.declaration.ty == crate::hir::ResolvedType::String))
            || matches!(&expression.kind,
            ResolvedExprKind::BorrowPlace { operation, .. }
                if operation.as_str() == crate::byte_ops::STRING_AS_STR_ID
                    || operation.as_str() == crate::byte_ops::STR_AS_BYTES_ID
                        && expression.ty == crate::hir::ResolvedType::SliceU8
                        && program.declarations.byte_slice_provenances().any(
                            |(_, provenance)| {
                                provenance.producer.as_ref() == Some(&expression.id)
                                    && provenance.root_kind
                                        == crate::hir::ByteSliceRootKind::OwnedString
                            }
                        ))
        {
            return true;
        }
        pending.extend(super::resolved_expr_children(expression));
    }
    false
}

pub(super) const TERMINATED_RUNTIME_C: &str = r#"static __attribute__((unused)) spx_str_v1 spx_string_as_str(const char *value) {
    spx_str_v1 view = { .data = (const uint8_t *)value, .len = (uint64_t)strlen(value) };
    spx_str_require_valid(view);
    return view;
}
"#;

pub(super) const LENGTH_DELIMITED_RUNTIME_C: &str = r#"static __attribute__((unused)) spx_str_v1 spx_string_as_str(const char *value) {
    spx_str_v1 view = { .data = (const uint8_t *)value, .len = spx_string_length_v10(value) };
    spx_str_require_valid(view);
    return view;
}
"#;

// Selected only when typed reachability includes an owned String view.
pub(super) const OWNED_RUNTIME_C: &str = include_str!("string_views/owned_runtime.c");
