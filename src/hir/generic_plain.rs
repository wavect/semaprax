//! Independent admission for generic functions whose signature holds only
//! values of `T` and direct values.
use super::{
    DeclarationIndex, DeclarationKind, OwnershipMode, ResolvedFunctionTemplate, ResolvedType,
};

/// Every parameter and the result is `T`, `i64`, `bool` or `string`.
pub(crate) fn profile(template: &ResolvedFunctionTemplate) -> bool {
    let slot = |ty: &ResolvedType| {
        matches!(
            ty,
            ResolvedType::I64 | ResolvedType::Bool | ResolvedType::String
        ) || super::generic_collection::parameter(ty, &template.id, template.type_parameters.len())
    };
    template
        .params
        .iter()
        .map(|parameter| &parameter.ty)
        .chain(std::iter::once(&template.return_type))
        .all(slot)
}

/// A scalar, `string`, or a declared record or variant of plain data, which a
/// recursive variant is not.
pub(crate) fn argument(declarations: &DeclarationIndex, ty: &ResolvedType) -> bool {
    super::type_reachability::nested_record_copy_scalar_is_admitted(ty)
        || *ty == ResolvedType::String
        || matches!(ty, ResolvedType::Nominal { declaration, arguments }
            if arguments.is_empty()
                && declarations.declaration(declaration).is_some_and(|item| {
                    matches!(item.kind, DeclarationKind::Record | DeclarationKind::Variant)
                })
                && declarations.type_flags(ty).is_some_and(|flags| flags.copy)
                && !crate::recursive_variants::is_recursive(declarations, ty))
}

/// A value of `T` is copied in the template. In an instance for `string` it is
/// the one owner of its text, as in a function written for `string`.
pub(super) fn ownership(
    template: OwnershipMode,
    ty: &ResolvedType,
    arguments: &[ResolvedType],
) -> OwnershipMode {
    match ty {
        ResolvedType::TypeParameter { index, .. }
            if usize::try_from(*index)
                .ok()
                .and_then(|index| arguments.get(index))
                == Some(&ResolvedType::String) =>
        {
            OwnershipMode::Own
        }
        _ => template,
    }
}
