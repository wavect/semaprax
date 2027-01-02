//! Independent Core-Wasm admission for fully substituted generic records.

use std::collections::BTreeSet;

use crate::diagnostic::Diagnostic;
use crate::hir::{
    self, OwnershipMode, ResolvedExpr, ResolvedExprKind, ResolvedFunction, ResolvedMatchPattern,
    ResolvedProgram, ResolvedType, ResolvedTypeDeclarationKind,
};

use super::error;

enum Frame {
    Enter(ResolvedType, usize),
    Leave(String),
}

pub(super) fn match_result_is_admitted(
    program: &ResolvedProgram,
    function: &ResolvedFunction,
    expression: &ResolvedExpr,
) -> bool {
    let generic = hir::bounded_owned_record_template_for_function(program, function).is_some();
    let ordinary = program.functions.iter().any(|item| item.id == function.id);
    if !generic && !ordinary {
        return false;
    }
    let ResolvedExprKind::Match {
        mode,
        scrutinee,
        arms,
    } = &expression.kind
    else {
        return false;
    };
    let [arm] = arms.as_slice() else { return false };
    let ResolvedMatchPattern::Record {
        record, instance, ..
    } = &arm.pattern
    else {
        return false;
    };
    if ordinary
        && hir::owned_record_subtree::independent_match_result(&program.declarations, expression)
    {
        return true;
    }
    let ordinary_shape = ordinary
        && (hir::is_admitted_nested_owned_byte_record(&program.declarations, &scrutinee.ty)
            || hir::owned_text_record::runtime_admitted(&scrutinee.ty, &program.declarations))
        && (matches!(expression.ty, ResolvedType::Bytes | ResolvedType::String)
            || crate::map_ops::is_collection(&expression.ty)
            || crate::hir::owned_collection_record::vector(&program.declarations, &expression.ty)
            || (hir::is_admitted_nested_owned_byte_record(&program.declarations, &expression.ty)
                || hir::owned_text_record::runtime_admitted(
                    &expression.ty,
                    &program.declarations,
                )));
    *mode == hir::ResolvedMatchMode::Own
        && expression.ty == arm.value.ty
        && expression.ownership == OwnershipMode::Own
        && scrutinee.ownership == OwnershipMode::Own
        && arm.value.ownership == OwnershipMode::Own
        && instance == &scrutinee.ty
        && matches!(&scrutinee.ty, ResolvedType::Nominal { declaration, .. }
            if declaration == record)
        && (ordinary_shape || (generic && is_admitted(program, &expression.ty).unwrap_or(false)))
}

pub(super) fn is_admitted(
    program: &ResolvedProgram,
    root: &ResolvedType,
) -> Result<bool, Diagnostic> {
    let mut pending = vec![Frame::Enter(root.clone(), 1)];
    let mut active = BTreeSet::new();
    let mut visited_fields = 0usize;
    let vector_root = hir::owned_collection_record::vector_instance(&program.declarations, root);
    let mut owned_leaves = 0usize;
    while let Some(frame) = pending.pop() {
        match frame {
            Frame::Enter(ref ty, 2)
                if vector_root
                    && hir::owned_collection_record::vector(&program.declarations, ty) =>
            {
                owned_leaves += 1;
                if owned_leaves > crate::cleanup::MAX_CLEANUP_OWNED_LEAVES {
                    return Ok(false);
                }
            }
            Frame::Enter(ResolvedType::Bytes, _) => {
                owned_leaves = owned_leaves
                    .checked_add(1)
                    .ok_or_else(|| error("Wasm generic owned-leaf count overflowed"))?;
                if owned_leaves > crate::cleanup::MAX_CLEANUP_OWNED_LEAVES {
                    return Ok(false);
                }
            }
            Frame::Enter(ty, _)
                if crate::hir::generic_result::copy_carrier(&program.declarations, &ty) => {}
            Frame::Enter(
                ResolvedType::I64
                | ResolvedType::I32
                | ResolvedType::Char
                | ResolvedType::U8
                | ResolvedType::Usize
                | ResolvedType::F32
                | ResolvedType::F64
                | ResolvedType::Bool,
                _,
            ) => {}
            Frame::Enter(ty @ ResolvedType::Nominal { .. }, depth) => {
                if depth > crate::cleanup::MAX_CLEANUP_SHAPE_DEPTH {
                    return Ok(false);
                }
                let ResolvedType::Nominal {
                    declaration,
                    arguments,
                } = &ty
                else {
                    unreachable!()
                };
                let Some(item) = program.types.iter().find(|item| item.id == *declaration) else {
                    return Ok(false);
                };
                let ResolvedTypeDeclarationKind::Record { fields } = &item.kind else {
                    return Ok(false);
                };
                if arguments.len() != item.type_parameters.len() {
                    return Ok(false);
                }
                let identity = ty.identity_key();
                if !active.insert(identity.clone()) {
                    return Ok(false);
                }
                visited_fields = visited_fields
                    .checked_add(fields.len())
                    .ok_or_else(|| error("Wasm generic visited-field count overflowed"))?;
                if visited_fields > crate::cleanup::MAX_CLEANUP_VISITED_FIELDS {
                    return Ok(false);
                }
                pending.push(Frame::Leave(identity));
                for field in fields.iter().rev() {
                    pending.push(Frame::Enter(
                        crate::hir::substitute_type(&field.ty, declaration, arguments)?,
                        depth + 1,
                    ));
                }
            }
            Frame::Enter(_, _) => return Ok(false),
            Frame::Leave(identity) => {
                active.remove(&identity);
            }
        }
    }
    Ok(true)
}
