//! Source-owned shape proof, independent of the resolved descriptor.
use super::*;
use crate::ast::program_source::ProgramSource;

/// Whether `ty` is a vector. A record that a vector stores has no other vector
/// in a field than those of [`declaration_admitted`].
pub(crate) fn is_vector(ty: &Type) -> bool {
    matches!(ty, Type::Named { name, arguments } if name == "Vec" && arguments.len() == 1)
}

/// `record_rows` says whether a type is a flat Copy record, of which a field may
/// hold a vector (`hir::owned_leaf_collection::record_rows`).
pub(crate) fn declaration_admitted(
    declaration: &crate::ast::TypeDeclaration,
    record_rows: &dyn Fn(&Type) -> bool,
) -> bool {
    let TypeDeclarationKind::Record { fields } = &declaration.kind else {
        return false;
    };
    if !declaration.explicit_id
        || !declaration.type_parameters.is_empty()
        || !(1..=8).contains(&fields.len())
    {
        return false;
    }
    let mut owned = false;
    for field in fields {
        match field.ty {
            Type::String | Type::Bytes => owned = true,
            // A record that owns a vector names every field.
            _ if crate::vec_ops::ast_copy_vec(&field.ty)
                || rows_admitted(&field.ty, record_rows) =>
            {
                if fields.iter().any(|field| !field.explicit_id) {
                    return false;
                }
                owned = true;
            }
            _ if crate::vec_ops::ast_element_is_admitted(&field.ty) => {}
            _ => return false,
        }
    }
    owned
}

fn rows_admitted(ty: &Type, record_rows: &dyn Fn(&Type) -> bool) -> bool {
    crate::hir::owned_leaf_collection::RECORD_ROWS
        && matches!(ty, Type::Named { name, arguments } if name == "Vec"
            && matches!(arguments.as_slice(), [element] if record_rows(element)))
}

/// [`declaration_admitted`] where the records of a type table are known.
pub(in crate::source_verify) fn declared_admitted(
    types: &TypeTable<'_>,
    declaration: &crate::ast::TypeDeclaration,
) -> bool {
    declaration_admitted(declaration, &|element| {
        super::copy_record_collection::admitted(types, element)
    })
}

/// [`declaration_admitted`] where the records of a program are known.
pub(in crate::source_verify) fn program_admitted(
    program: &dyn ProgramSource,
    declaration: &crate::ast::TypeDeclaration,
) -> bool {
    declaration_admitted(declaration, &|element| {
        super::copy_record_collection::source_admitted(program, element)
    })
}

/// Whether a record element owns a vector in one of its fields.
fn holds_rows(declaration: &crate::ast::TypeDeclaration) -> bool {
    matches!(&declaration.kind, TypeDeclarationKind::Record { fields }
        if fields.iter().any(|field| is_vector(&field.ty)))
}

fn element_holds_rows(types: &TypeTable<'_>, element: &Type) -> bool {
    matches!(element, Type::Named { name, arguments }
        if arguments.is_empty() && types.declaration(name).is_some_and(holds_rows))
}

/// The source twin of `hir::owned_leaf_collection::iterator_element`.
pub(in crate::source_verify) fn iterator_element(types: &TypeTable<'_>, element: &Type) -> bool {
    runtime_element(types, element) && !element_holds_rows(types, element)
}

pub(in crate::source_verify) fn admitted(types: &TypeTable<'_>, element: &Type) -> bool {
    *element == Type::String
        || crate::vec_ops::ast_copy_vec(element)
        || matches!(element, Type::Named { name, arguments }
            if arguments.is_empty()
            && types.declaration(name).is_some_and(|item| declared_admitted(types, item)))
}

pub(in crate::source_verify) fn admits_operation(
    types: &TypeTable<'_>,
    op: crate::vec_ops::VecOp,
    element: &Type,
) -> bool {
    op.admits_owned_leaf()
        && op.admits_row(crate::vec_ops::ast_copy_vec(element))
        && op.admits_row_fields(element_holds_rows(types, element))
        && admitted(types, element)
}

pub(in crate::source_verify) fn copy_or_leaf_admitted(
    types: &TypeTable<'_>,
    element: &Type,
) -> bool {
    super::copy_record_collection::admitted(types, element) || admitted(types, element)
}

/// The source twin of `hir::owned_leaf_collection::vec_element_admitted`.
pub(in crate::source_verify) fn vec_element_admitted(
    types: &TypeTable<'_>,
    element: &Type,
) -> bool {
    copy_or_leaf_admitted(types, element)
        || super::copy_record_collection::variant_element(types, element)
}

pub(in crate::source_verify) fn vec_operation_admitted(
    types: &TypeTable<'_>,
    op: crate::vec_ops::VecOp,
    element: &Type,
) -> bool {
    if op == crate::vec_ops::VecOp::StrAt {
        return *element == Type::String;
    }
    crate::vec_ops::ast_operation_element_is_admitted(op, element)
        || (!op.owned_leaf_only() && super::copy_record_collection::admitted(types, element))
        || (op.admits_variant_row()
            && super::copy_record_collection::variant_element(types, element))
        || super::owned_record_collection::admits_vec_operation_element(types, op, element)
        || admits_operation(types, op, element)
}

pub(crate) fn source_admitted(program: &dyn ProgramSource, element: &Type) -> bool {
    *element == Type::String
        || crate::vec_ops::ast_copy_vec(element)
        || matches!(element, Type::Named { name, arguments }
            if arguments.is_empty()
            && program.types().iter().any(|item| item.name == *name && program_admitted(program, item)))
}

pub(crate) fn resolved_source_admitted(
    program: &dyn ProgramSource,
    element: &crate::hir::ResolvedType,
) -> bool {
    *element == crate::hir::ResolvedType::String
        || crate::vec_ops::resolved_copy_vec(element)
        || matches!(element, crate::hir::ResolvedType::Nominal { declaration, arguments }
            if arguments.is_empty()
            && program.types().iter().any(|item|
                item.stable_id == declaration.as_str() && program_admitted(program, item)))
}

pub(in crate::source_verify) fn runtime_element(types: &TypeTable<'_>, element: &Type) -> bool {
    admitted(types, element)
        || super::owned_record_collection::is_admitted_owned_record_collection_element(
            types, element,
        )
}

pub(in crate::source_verify) fn clone_capacity_flow(
    types: &TypeTable<'_>,
    expression: &Expr,
    path: &str,
) -> Option<crate::byte_data_capacity::CapacityFlow> {
    let ExprKind::Call {
        name,
        type_arguments,
        ..
    } = &expression.kind
    else {
        return None;
    };
    if name != crate::vec_ops::CLONE_AT_NAME {
        return None;
    }
    let [element] = type_arguments.as_slice() else {
        return None;
    };
    if !admitted(types, element) {
        return None;
    }
    let count = match element {
        Type::String => 0,
        _ if crate::vec_ops::ast_copy_vec(element) => 0,
        Type::Named { name, .. } => {
            let TypeDeclarationKind::Record { fields } = &types.declaration(name)?.kind else {
                return None;
            };
            fields
                .iter()
                .filter(|field| field.ty == Type::Bytes)
                .count()
        }
        _ => return None,
    };
    Some(crate::hir::owned_leaf_collection::clone_byte_flow(
        path, count,
    ))
}

pub(crate) fn legacy_source_element(program: &dyn ProgramSource, element: &Type) -> bool {
    super::owned_record_collection::is_admitted_authored_record_collection_element(program, element)
}
