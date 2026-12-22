//! Source classifier, independent of HIR nominal admission.
use super::*;
use crate::ast::program_source::ProgramSource;

pub(in crate::source_verify) fn admitted(types: &TypeTable<'_>, ty: &Type) -> bool {
    let Type::Named { name, arguments } = ty else {
        return false;
    };
    arguments.is_empty() && types.declaration(name).is_some_and(declaration_admitted)
}

/// The source twin of `hir::copy_record_collection::reassignable`.
pub(in crate::source_verify) fn reassignable(types: &TypeTable<'_>, ty: &Type) -> bool {
    let Type::Named { name, arguments } = ty else {
        return false;
    };
    let Some(declaration) = types.declaration(name) else {
        return false;
    };
    let scalar = |field: &crate::ast::FieldDeclaration| {
        TypeTable::substitute_variant_type(declaration, arguments, &field.ty)
            .is_some_and(|ty| crate::source_verify::is_scalar_source_type(&ty))
    };
    match &declaration.kind {
        TypeDeclarationKind::Record { fields } => !fields.is_empty() && fields.iter().all(scalar),
        TypeDeclarationKind::Variant { cases } => {
            cases.iter().all(|case| case.fields.iter().all(scalar))
        }
        TypeDeclarationKind::Resource { .. } | TypeDeclarationKind::Class { .. } => false,
    }
}

/// Records a loop body may build or replace: owned-leaf and explicit Copy
/// records as before, plus every flat Copy record.
pub(in crate::source_verify) fn loop_record_admitted(types: &TypeTable<'_>, ty: &Type) -> bool {
    super::owned_leaf_collection::copy_or_leaf_admitted(types, ty) || reassignable(types, ty)
}

/// Records whose fields a loop body may read.
pub(in crate::source_verify) fn loop_projection_admitted(types: &TypeTable<'_>, ty: &Type) -> bool {
    loop_record_admitted(types, ty) || super::collection_record::admitted(ty, types)
}

pub(crate) fn declaration_admitted(declaration: &crate::ast::TypeDeclaration) -> bool {
    declaration.explicit_id
        && declaration.type_parameters.is_empty()
        && matches!(&declaration.kind, TypeDeclarationKind::Record { fields }
            if (1..=crate::hir::copy_record_collection::MAX_FIELDS).contains(&fields.len())
            && fields.iter().all(|field| crate::vec_ops::ast_element_is_admitted(&field.ty)))
}

pub(crate) fn source_admitted(program: &dyn ProgramSource, ty: &Type) -> bool {
    matches!(ty, Type::Named { name, arguments } if arguments.is_empty()
        && program.types().iter().any(|declaration| declaration.name == *name && declaration_admitted(declaration)))
}

pub(crate) fn resolved_source_admitted(
    program: &dyn ProgramSource,
    ty: &crate::hir::ResolvedType,
) -> bool {
    matches!(ty, crate::hir::ResolvedType::Nominal { declaration, arguments } if arguments.is_empty()
        && program.types().iter().any(|item| item.stable_id == declaration.as_str() && declaration_admitted(item)))
}
