//! Nested vectors: `Vec<Vec<T>>` for a Copy scalar `T`.
//!
//! A row is one owned leaf of the outer vector, stored and settled by the same
//! path as a `string` element. Rows are never lent out, so the two reads here
//! take the outer vector and copy one scalar (`vec_cell`) or one length
//! (`vec_row_len`) without cloning the row. See `docs/NESTED-VEC-V1.md`.
use crate::ast::Type;
use crate::hir::ResolvedType;

pub(crate) const CELL_NAME: &str = "vec_cell";
pub(crate) const ROW_LEN_NAME: &str = "vec_row_len";
pub(crate) const CELL_ID: &str = "core.vec.cell";
pub(crate) const ROW_LEN_ID: &str = "core.vec.row-len";

/// The scalar inside an admitted row. An inadmissible element keeps itself, so
/// an ill-typed call still has a type to report after its own diagnostic.
pub(crate) fn resolved_cell(row: &ResolvedType) -> ResolvedType {
    match row {
        ResolvedType::Nominal { arguments, .. } if super::resolved_copy_vec(row) => {
            arguments[0].clone()
        }
        _ => row.clone(),
    }
}

pub(super) fn ast_cell(row: &Type) -> Type {
    match row {
        Type::Named { arguments, .. } if super::ast_copy_vec(row) => arguments[0].clone(),
        _ => row.clone(),
    }
}

/// `true` for `Vec<Vec<T>>` and for the iterator carriers over its rows.
fn ast_carrier(ty: &Type) -> bool {
    matches!(ty, Type::Named { name, arguments }
        if matches!(name.as_str(), "Vec" | "Iter" | "IterStep")
            && matches!(arguments.as_slice(), [element] if super::ast_copy_vec(element)))
}

fn resolved_carrier(ty: &ResolvedType, stored: &dyn Fn(&ResolvedType) -> bool) -> bool {
    matches!(ty, ResolvedType::Nominal { declaration, arguments }
        if matches!(declaration.as_str(), crate::prelude::VEC_PATTERN_ID
            | crate::iterator_ops::ITER_ID | crate::iterator_ops::STEP_ID)
            && matches!(arguments.as_slice(), [element] if stored(element)))
}

/// Source selection for the additive prelude contract. A nested vector value
/// comes from a parameter or from an operation that spells its row type.
pub(crate) fn source_uses(program: &dyn crate::ast::program_source::ProgramSource) -> bool {
    use crate::ast::{Function, TypeDeclarationKind};
    let uses = |function: &Function| {
        ast_carrier(&function.return_type)
            || function.params.iter().any(|param| ast_carrier(&param.ty))
            || function
                .requires
                .iter()
                .chain(std::iter::once(&function.body))
                .chain(&function.ensures)
                .any(|root| {
                    let mut found = false;
                    root.visit_call_instances(&mut |name, arguments, _| {
                        found |= (super::by_name(name).is_some()
                            || crate::iterator_ops::by_name(name).is_some())
                            && matches!(arguments, [element] if super::ast_copy_vec(element));
                    });
                    found
                })
    };
    program.functions().profile_iter().any(uses)
        || program.types().iter().any(|ty| match &ty.kind {
            TypeDeclarationKind::Record { fields } => {
                fields.iter().any(|field| ast_carrier(&field.ty))
            }
            TypeDeclarationKind::Class { methods, .. } => methods.iter().any(uses),
            _ => false,
        })
}

pub(crate) fn resolved_uses(program: &crate::hir::ResolvedProgram) -> bool {
    resolved_uses_element(program, &super::resolved_copy_vec)
}

/// Whether `program` stores records that own a vector in a vector. They need
/// the row storage of the engines, but neither read of this contract.
pub(crate) fn resolved_uses_fields(program: &crate::hir::ResolvedProgram) -> bool {
    resolved_uses_element(program, &|element| {
        crate::hir::owned_leaf_collection::layout(&program.declarations, element)
            .is_some_and(|layout| layout.holds_rows())
    })
}

/// Whether one of these vectors owns texts (`owned_leaf_collection::owner_rows`).
pub(crate) fn resolved_uses_owners(program: &crate::hir::ResolvedProgram) -> bool {
    use crate::hir::owned_leaf_collection::{layout, owner_rows};
    let index = &program.declarations;
    resolved_uses_element(program, &|element| {
        layout(index, element)
            .and_then(|layout| layout.fields)
            .is_some_and(|fields| {
                fields
                    .iter()
                    .any(|field| owner_rows(index, &field.ty).is_some())
            })
    })
}

fn resolved_uses_element(
    program: &crate::hir::ResolvedProgram,
    stored: &dyn Fn(&ResolvedType) -> bool,
) -> bool {
    program
        .functions
        .iter()
        .chain(
            program
                .function_instances
                .iter()
                .map(|instance| &instance.function),
        )
        .any(|function| {
            resolved_carrier(&function.return_type, stored)
                || function
                    .params
                    .iter()
                    .any(|param| resolved_carrier(&param.ty, stored))
                || function
                    .requires
                    .iter()
                    .chain(std::iter::once(&function.body))
                    .chain(&function.ensures)
                    .any(|root| {
                        let mut found = false;
                        crate::hir::visit_resolved_calls(root, &mut |callee, _, arguments| {
                            found |= (super::by_id(callee.as_str()).is_some()
                                || crate::iterator_ops::by_id(callee.as_str()).is_some())
                                && matches!(arguments, [element]
                                    if stored(element));
                        });
                        found
                    })
        })
        || program.types.iter().any(|ty| {
            matches!(&ty.kind, crate::hir::ResolvedTypeDeclarationKind::Record { fields }
                if fields.iter().any(|field| resolved_carrier(&field.ty, stored)))
        })
}
