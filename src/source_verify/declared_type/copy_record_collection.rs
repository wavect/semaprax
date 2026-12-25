//! Source classifier, independent of HIR nominal admission.
use super::*;
use crate::ast::program_source::ProgramSource;

pub(in crate::source_verify) fn admitted(types: &TypeTable<'_>, ty: &Type) -> bool {
    let Type::Named { name, arguments } = ty else {
        return false;
    };
    arguments.is_empty() && types.declaration(name).is_some_and(declaration_admitted)
}

/// What a whole-value assignment may replace: [`reassignable`].
pub(in crate::source_verify) fn assignable(types: &TypeTable<'_>, ty: &Type) -> bool {
    reassignable(types, ty)
}

/// A class whose every field, inherited ones included, is a Copy scalar.
fn copy_class(types: &TypeTable<'_>, ty: &Type) -> bool {
    matches!(ty, Type::Named { arguments, .. } if arguments.is_empty())
        && crate::source_verify::type_table::effective_record_fields(types, ty).is_some_and(
            |fields| {
                !fields.is_empty()
                    && fields
                        .iter()
                        .all(|field| crate::source_verify::is_scalar_source_type(&field.ty))
            },
        )
}

/// The source twin of `hir::copy_record_collection::outcome_argument`: what
/// `prelude::ast_variant_argument` admits, or for `Option` and `Result` a
/// record without type arguments whose every field is a Copy scalar.
#[allow(dead_code)] // Issue #3018: the SPX-T223 check asks it once every later stage admits the type.
pub(in crate::source_verify) fn outcome_argument(
    types: &TypeTable<'_>,
    name: &str,
    argument: &Type,
) -> bool {
    crate::prelude::ast_variant_argument(name, argument)
        || (matches!(name, "Option" | "Result")
            && matches!(argument, Type::Named { name, arguments }
            if arguments.is_empty()
                && types.declaration(name).is_some_and(|declaration| {
                    matches!(&declaration.kind, TypeDeclarationKind::Record { fields }
                        if fields.iter().all(|field| {
                            crate::source_verify::is_scalar_source_type(&field.ty)
                        }))
                }))
            && reassignable(types, argument))
}

/// `Result<Point, i64>`: the declared variant that carries a record.
pub(in crate::source_verify) fn outcome_payload_help(
    types: &TypeTable<'_>,
    name: &str,
    arguments: &[Type],
) -> Option<String> {
    if !matches!(name, "Option" | "Result") {
        return None;
    }
    // A list is no record to put in a case of Copy scalars: the outcome that
    // holds one has an identity and is read with `match own`.
    if let Some(list) = arguments
        .iter()
        .find(|argument| matches!(argument, Type::Named { name, .. } if name == "Vec"))
    {
        return Some(format!(
            "`{name}` carries Copy scalars, not the list `{list}`; declare a variant with an identity and a case per outcome, `@id(\"app.made\") variant Made {{ Built {{ value: {list} }}, Refused {{ code: i64 }} }}`, return `Made::Built {{ value: … }}`, and read it with `match own made {{ Made::Built {{ value: list }} => …, Made::Refused {{ code: code }} => … }}`"
        ));
    }
    let payload = arguments.iter().find_map(|argument| match argument {
        Type::Named { name, .. } => match types.declaration(name)?.kind {
            TypeDeclarationKind::Record { .. } => Some((name, "record")),
            TypeDeclarationKind::Class { .. } => Some((name, "class")),
            _ => None,
        },
        _ => None,
    })?;
    if crate::source_verify::hints::recursive::record_spells_itself(types, payload.0) {
        return Some(crate::source_verify::hints::recursive::RECORD.to_owned());
    }
    if let Some(help) = arguments
        .iter()
        .find_map(|argument| super::sealed_outcome::payload_help(types, name, argument))
    {
        return Some(help);
    }
    Some(match payload {
        (payload, "record") => format!(
            "`{name}` carries Copy scalars, not the record `{payload}`; declare a variant with a case per outcome, `variant Made {{ Built {{ value: {payload} }}, Refused {{ code: i64 }} }}`, and return `Made::Built {{ value: … }}`"
        ),
        (payload, _) => format!(
            "`{name}` carries Copy scalars, not the class `{payload}`; return its scalar fields, or make `{payload}` a record and declare a variant with a case per outcome, `variant Made {{ Built {{ value: {payload} }}, Refused {{ code: i64 }} }}`"
        ),
    })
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
        TypeDeclarationKind::Record { fields } => {
            !fields.is_empty()
                && fields
                    .iter()
                    .all(|field| scalar(field) || scalar_variant(types, &field.ty))
        }
        TypeDeclarationKind::Variant { cases } => cases
            .iter()
            .flat_map(|case| &case.fields)
            .all(|field| scalar(field) || types.refers_to_node_store(&field.ty)),
        TypeDeclarationKind::Class { .. } => copy_class(types, ty),
        TypeDeclarationKind::Resource { .. } => false,
    }
}

/// The source twin of `hir::copy_record_collection::scalar_variant`.
fn scalar_variant(types: &TypeTable<'_>, ty: &Type) -> bool {
    matches!(ty, Type::Named { name, arguments } if arguments.is_empty()
        && types.declaration(name).is_some_and(|item| item.type_parameters.is_empty()
            && matches!(&item.kind, TypeDeclarationKind::Variant { cases }
                if cases.iter().flat_map(|case| &case.fields)
                    .all(|field| crate::source_verify::is_scalar_source_type(&field.ty)
                        || types.refers_to_node_store(&field.ty)))))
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

/// The source twin of `hir::copy_record_collection::variant_cases`: a variant
/// without type parameters whose every payload is a Copy scalar or a node of
/// the variant itself and whose row, the case and every payload, has at most
/// `MAX_FIELDS` words (#3055).
pub(crate) fn variant_declaration_admitted(declaration: &crate::ast::TypeDeclaration) -> bool {
    crate::hir::copy_record_collection::VARIANT_ROWS
        && declaration.type_parameters.is_empty()
        && matches!(&declaration.kind, TypeDeclarationKind::Variant { cases }
            if !cases.is_empty()
            && 1 + cases.iter().map(|case| case.fields.len()).sum::<usize>()
                <= crate::hir::copy_record_collection::MAX_FIELDS
            && cases.iter().flat_map(|case| &case.fields)
                .all(|field| crate::vec_ops::ast_element_is_admitted(&field.ty)
                    || matches!(&field.ty, Type::Named { name, arguments }
                        if arguments.is_empty() && *name == declaration.name)))
}

/// The source twin of `hir::copy_record_collection::element`: what a vector
/// of this profile stores, a flat Copy record or a variant of Copy scalars.
pub(in crate::source_verify) fn element(types: &TypeTable<'_>, ty: &Type) -> bool {
    admitted(types, ty) || variant_element(types, ty)
}

/// A variant that a vector stores.
pub(in crate::source_verify) fn variant_element(types: &TypeTable<'_>, ty: &Type) -> bool {
    option_element(ty)
        || matches!(ty, Type::Named { name, arguments } if arguments.is_empty()
        && types.declaration(name).is_some_and(variant_declaration_admitted))
}

/// `Option<S>` of a Copy scalar `S`, the source twin of the `Option` row of
/// `hir::copy_record_collection::variant_cases`.
pub(crate) fn option_element(ty: &Type) -> bool {
    crate::hir::copy_record_collection::VARIANT_ROWS
        && matches!(ty, Type::Named { name, arguments } if name == "Option"
            && matches!(arguments.as_slice(), [scalar] if crate::vec_ops::ast_element_is_admitted(scalar)))
}

/// [`option_element`] for a resolved type.
fn resolved_option_element(ty: &crate::hir::ResolvedType) -> bool {
    crate::hir::copy_record_collection::VARIANT_ROWS
        && matches!(ty, crate::hir::ResolvedType::Nominal { declaration, arguments }
            if declaration.as_str() == crate::prelude::OPTION_ID
            && matches!(arguments.as_slice(), [scalar] if crate::vec_ops::resolved_element_is_admitted(scalar)))
}

/// [`element`] for a pass that holds the program and no type table.
pub(crate) fn source_element(program: &dyn ProgramSource, ty: &Type) -> bool {
    option_element(ty)
        || matches!(ty, Type::Named { name, arguments } if arguments.is_empty()
        && program.types().iter().any(|declaration| declaration.name == *name
            && (declaration_admitted(declaration) || variant_declaration_admitted(declaration))))
}

/// [`source_element`] for a resolved type.
pub(crate) fn resolved_source_element(
    program: &dyn ProgramSource,
    ty: &crate::hir::ResolvedType,
) -> bool {
    resolved_option_element(ty)
        || matches!(ty, crate::hir::ResolvedType::Nominal { declaration, arguments } if arguments.is_empty()
        && program.types().iter().any(|item| item.stable_id == declaration.as_str()
            && (declaration_admitted(item) || variant_declaration_admitted(item))))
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
