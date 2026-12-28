//! Independent admission for generic functions whose signature holds only
//! values of `T` and direct values.
use super::{
    DeclarationIndex, DeclarationKind, OwnershipMode, ResolvedFunctionTemplate, ResolvedType,
};

/// At eight slots the independent scalar checks need 57 proof bodies,
/// below the 64 bodies of the existing two-parameter Cartesian check.
pub(crate) const MAX_PARAMETERS: usize = 8;

/// Wider templates have direct value signatures. Require an actual argument
/// for every slot and authenticate its owner and index independently of source.
pub(super) fn admitted_arity(template: &ResolvedFunctionTemplate) -> bool {
    let count = template.type_parameters.len();
    (1..=2).contains(&count)
        || ((3..=MAX_PARAMETERS).contains(&count)
            && profile(template)
            && (0..count).all(|slot| {
                template.params.iter().any(|param| {
                    matches!(&param.ty, ResolvedType::TypeParameter { owner, index }
                        if owner == &template.id && usize::try_from(*index) == Ok(slot))
                })
            }))
}

/// Every parameter and the result is `T`, `i64`, `bool` or `string`.
pub(crate) fn profile(template: &ResolvedFunctionTemplate) -> bool {
    let slot = |ty: &ResolvedType| {
        matches!(
            ty,
            ResolvedType::I64 | ResolvedType::Bool | ResolvedType::String
        ) || matches!(ty, ResolvedType::TypeParameter { owner, index }
            if owner == &template.id && usize::try_from(*index)
                .is_ok_and(|slot| slot < template.type_parameters.len()))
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
