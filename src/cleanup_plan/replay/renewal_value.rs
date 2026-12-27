//! Whether a renewed owner can refer to storage that another owner holds.
//!
//! A same-owner renewal keeps its place in the initialization history, so a
//! later exit releases every owner created for the new value before the renewed
//! one. That order is safe only when the renewed value owns everything it can
//! reach. This walk derives that from the declared types alone: scalars, inline
//! arrays, `string` and `Bytes` own their data, and a `Vec` or a plain record
//! does when each element or field does. Views, callables, resources, iterators
//! and every other type may refer elsewhere and are refused. Text that moves
//! into the new value leaves the live history with that transfer, so it is not
//! one of the owners released early.
use super::*;

/// The renewal profiles reach no deeper than a vector of records.
const DEPTH: usize = 4;

pub(super) fn owns_all_it_reaches(
    program: &dyn crate::cleanup::ReplayContext,
    function: &ResolvedFunction,
    ty: &crate::hir::ResolvedType,
    budget: &mut ReplayBudget,
) -> Result<bool, Diagnostic> {
    walk(program, function, ty, DEPTH, budget)
}

fn walk(
    program: &dyn crate::cleanup::ReplayContext,
    function: &ResolvedFunction,
    ty: &crate::hir::ResolvedType,
    depth: usize,
    budget: &mut ReplayBudget,
) -> Result<bool, Diagnostic> {
    use crate::hir::ResolvedType;
    budget.charge(function, 1, "renewed value type")?;
    let (declaration, arguments) = match ty {
        ResolvedType::I64
        | ResolvedType::I32
        | ResolvedType::U32
        | ResolvedType::U8
        | ResolvedType::Usize
        | ResolvedType::Char
        | ResolvedType::Bool
        | ResolvedType::F32
        | ResolvedType::F64
        | ResolvedType::ArrayU8(_)
        | ResolvedType::String
        | ResolvedType::Bytes => return Ok(true),
        ResolvedType::Nominal {
            declaration,
            arguments,
        } if depth != 0 => (declaration, arguments),
        _ => return Ok(false),
    };
    if declaration.as_str() == crate::prelude::VEC_ID {
        return match arguments.as_slice() {
            [element] => walk(program, function, element, depth - 1, budget),
            _ => Ok(false),
        };
    }
    let declarations = program.declarations();
    if !arguments.is_empty()
        || declarations
            .declaration(declaration)
            .is_none_or(|item| item.kind != crate::hir::DeclarationKind::Record)
    {
        return Ok(false);
    }
    let Some(fields) = declarations.record_fields(declaration) else {
        return Ok(false);
    };
    for field in fields {
        if !walk(program, function, &field.ty, depth - 1, budget)? {
            return Ok(false);
        }
    }
    Ok(!fields.is_empty())
}
