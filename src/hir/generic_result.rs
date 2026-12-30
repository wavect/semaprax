//! Independent HIR admission for owned Result relays and Copy Option factories.
use super::{DeclarationId, OwnershipMode, ResolvedFunctionTemplate, ResolvedType};

pub(crate) fn slot(ty: &ResolvedType, owner: &DeclarationId, count: usize) -> bool {
    count == 1
        && matches!(ty, ResolvedType::Nominal { declaration, arguments }
        if declaration.as_str() == crate::prelude::RESULT_ID
            && matches!(arguments.as_slice(), [ResolvedType::Bytes, ResolvedType::TypeParameter { owner: parameter_owner, index: 0 }] | [ResolvedType::TypeParameter { owner: parameter_owner, index: 0 }, ResolvedType::Bytes] if parameter_owner == owner))
}

pub(crate) fn profile(template: &ResolvedFunctionTemplate) -> bool {
    slot(
        &template.return_type,
        &template.id,
        template.type_parameters.len(),
    ) && template
        .params
        .iter()
        .filter(|p| p.ownership == OwnershipMode::Own)
        .count()
        == 1
        && template.params.iter().all(|p| {
            (p.ownership == OwnershipMode::Own && p.ty == template.return_type)
                || (p.ownership == OwnershipMode::Value
                    && matches!(p.ty, ResolvedType::I64 | ResolvedType::Bool))
        })
}

pub(crate) fn arguments(result: &ResolvedType, arguments: &[ResolvedType]) -> bool {
    if copy_success(result) && arguments == [ResolvedType::Bytes] {
        return false;
    }
    matches!(arguments, [ty] if *ty == ResolvedType::Bytes || super::type_reachability::nested_record_copy_scalar_is_admitted(ty))
}

pub(crate) fn copy_success(result: &ResolvedType) -> bool {
    matches!(result, ResolvedType::Nominal { arguments, .. } if arguments.first().is_some_and(|ty| *ty != ResolvedType::Bytes))
}

pub(crate) fn substitutions(result: &ResolvedType) -> Vec<Vec<ResolvedType>> {
    [
        ResolvedType::I64,
        ResolvedType::I32,
        ResolvedType::Char,
        ResolvedType::U8,
        ResolvedType::Usize,
        ResolvedType::F32,
        ResolvedType::F64,
        ResolvedType::Bool,
        ResolvedType::Bytes,
    ]
    .into_iter()
    .filter(|ty| !copy_success(result) || *ty != ResolvedType::Bytes)
    .map(|ty| vec![ty])
    .collect()
}

/// Private linked carriers; public export validators retain their scalar ABI.
pub(crate) fn concrete_signature(function: &super::ResolvedFunction) -> bool {
    let carrier = |ty: &ResolvedType| {
        matches!(ty,
        ResolvedType::Nominal { declaration, arguments }
        if declaration.as_str() == crate::prelude::RESULT_ID
            && matches!(arguments.as_slice(), [ResolvedType::Bytes, error] | [error, ResolvedType::Bytes]
                if *error == ResolvedType::Bytes || super::type_reachability::nested_record_copy_scalar_is_admitted(error)))
    };
    let contains_carrier = carrier(&function.return_type)
        || function
            .params
            .iter()
            .any(|parameter| carrier(&parameter.ty));
    contains_carrier
        && (super::type_reachability::nested_record_copy_scalar_is_admitted(&function.return_type)
            || carrier(&function.return_type))
        && function.params.iter().all(|parameter| {
            (parameter.ownership == OwnershipMode::Value
                && super::type_reachability::nested_record_copy_scalar_is_admitted(&parameter.ty))
                || (parameter.ownership == OwnershipMode::Own && carrier(&parameter.ty))
        })
}

/// Whether a variant may carry this direct Copy argument. A declared generic
/// variant takes `i64` and `bool`; `Option` and `Result` take each Copy scalar.
pub(crate) fn variant_argument(declaration: &DeclarationId, argument: &ResolvedType) -> bool {
    matches!(argument, ResolvedType::I64 | ResolvedType::Bool)
        || (matches!(
            declaration.as_str(),
            crate::prelude::OPTION_ID | crate::prelude::RESULT_ID
        ) && super::is_scalar_resolved_type(argument))
}

/// `Option` or `Result` of Copy scalars. These instances are Copy, so they
/// cross private function boundaries by value; no public boundary admits them.
pub(crate) fn copy_outcome(ty: &ResolvedType) -> bool {
    matches!(ty, ResolvedType::Nominal { declaration, arguments }
        if matches!(
            (declaration.as_str(), arguments.len()),
            (crate::prelude::OPTION_ID, 1) | (crate::prelude::RESULT_ID, 2)
        ) && arguments
            .iter()
            .all(super::is_scalar_resolved_type))
}

/// `copy_outcome` inside the generic record `owner`, where an argument may also
/// be one of its `parameters` type parameters.
pub(crate) fn copy_outcome_template(
    owner: &DeclarationId,
    parameters: usize,
    ty: &ResolvedType,
) -> bool {
    matches!(ty, ResolvedType::Nominal { declaration, arguments }
    if matches!(
        (declaration.as_str(), arguments.len()),
        (crate::prelude::OPTION_ID, 1) | (crate::prelude::RESULT_ID, 2)
    ) && arguments.iter().all(|argument| {
        super::is_scalar_resolved_type(argument)
            || matches!(argument, ResolvedType::TypeParameter { owner: actual, index }
                if actual == owner
                    && usize::try_from(*index).is_ok_and(|index| index < parameters))
    }))
}

/// A Copy variant that a record holds beside a `string`, `Bytes` or vector: an
/// `Option` or `Result` of Copy scalars, or a declared variant without type
/// parameters whose payloads are Copy scalars. It reads declarations only, so
/// the walks that compute type facts may ask it.
pub(crate) fn copy_field(declarations: &super::DeclarationIndex, ty: &ResolvedType) -> bool {
    if copy_outcome(ty) {
        return true;
    }
    let ResolvedType::Nominal {
        declaration,
        arguments,
    } = ty
    else {
        return false;
    };
    arguments.is_empty()
        && declarations.declaration(declaration).is_some_and(|item| {
            item.kind == super::DeclarationKind::Variant
                && item.identity_origin != super::IdentityOrigin::CompilerOwned
        })
        && declarations
            .type_parameters(declaration)
            .is_some_and(|parameters| parameters.is_empty())
        && declarations
            .variant_cases(declaration)
            .is_some_and(|cases| {
                !cases.is_empty()
                    && cases.iter().flat_map(|case| &case.fields).all(|field| {
                        super::is_scalar_resolved_type(&field.ty)
                            || crate::recursive_variants::refers(declarations, &field.ty)
                    })
            })
}

/// A variant that is plain Copy data, so that a record holds it by value: such
/// an `Option` or `Result`, a declared generic variant of `i64` and `bool`, or
/// a variant whose payloads are Copy scalars and Copy records.
pub(crate) fn copy_carrier(declarations: &super::DeclarationIndex, ty: &ResolvedType) -> bool {
    if copy_outcome(ty) {
        return true;
    }
    let ResolvedType::Nominal {
        declaration,
        arguments,
    } = ty
    else {
        return false;
    };
    let plain = |field: &super::ResolvedFieldDeclaration| match &field.ty {
        ResolvedType::TypeParameter { owner, index } => {
            owner == declaration && arguments.get(*index as usize).is_some()
        }
        field if arguments.is_empty() => {
            super::is_admitted_copy_aggregate_variant_field(declarations, field)
        }
        field => super::is_scalar_resolved_type(field),
    };
    declarations.declaration(declaration).is_some_and(|item| {
        item.kind == super::DeclarationKind::Variant
            && item.identity_origin != super::IdentityOrigin::CompilerOwned
    }) && declarations
        .type_parameters(declaration)
        .is_some_and(|parameters| parameters.len() == arguments.len())
        && arguments
            .iter()
            .all(|argument| variant_argument(declaration, argument))
        && declarations
            .variant_cases(declaration)
            .is_some_and(|cases| {
                !cases.is_empty() && cases.iter().flat_map(|case| &case.fields).all(plain)
            })
}

/// A function that takes or returns such a value, and otherwise Copy scalars.
pub(crate) fn copy_signature(function: &super::ResolvedFunction) -> bool {
    let mut types = function
        .params
        .iter()
        .map(|parameter| &parameter.ty)
        .chain(std::iter::once(&function.return_type));
    types.clone().any(copy_outcome)
        && types.all(|ty| copy_outcome(ty) || super::copy_scalar_type(ty))
        && function
            .params
            .iter()
            .all(|parameter| parameter.ownership == OwnershipMode::Value)
}

/// Keep Copy options independent from the owned Result slot. In particular
/// this type must never select the owning expression or parameter mode.
pub(crate) fn option_slot(ty: &ResolvedType, owner: &DeclarationId, count: usize) -> bool {
    count == 1
        && matches!(ty, ResolvedType::Nominal { declaration, arguments }
        if declaration.as_str() == crate::prelude::OPTION_ID
            && matches!(arguments.as_slice(), [ResolvedType::TypeParameter {
                owner: parameter_owner, index: 0
            }] if parameter_owner == owner))
}

/// Authenticate the whole template, including the direct use of the sole
/// parameter. The expression validator separately checks paths and scope.
pub(crate) fn option_factory(template: &ResolvedFunctionTemplate) -> bool {
    use super::ResolvedExprKind;
    if !option_slot(
        &template.return_type,
        &template.id,
        template.type_parameters.len(),
    ) || !template.effects.is_empty()
        || template.body.ty != template.return_type
        || template.body.ownership != OwnershipMode::Value
    {
        return false;
    }
    let ResolvedExprKind::Block { statements, tail } = &template.body.kind else {
        return false;
    };
    let ResolvedExprKind::ConstructVariant {
        variant,
        case,
        fields,
    } = &tail.kind
    else {
        return false;
    };
    if !statements.is_empty()
        || variant.as_str() != crate::prelude::OPTION_ID
        || tail.ty != template.return_type
        || tail.ownership != OwnershipMode::Value
    {
        return false;
    }
    match (case.as_str(), template.params.as_slice(), fields.as_slice()) {
        (crate::prelude::OPTION_NONE_ID, [], []) => true,
        (crate::prelude::OPTION_SOME_ID, [parameter], [field]) => {
            parameter.ownership == OwnershipMode::Value
                && matches!(&parameter.ty, ResolvedType::TypeParameter { owner, index: 0 } if owner == &template.id)
                && field.field.as_str() == crate::prelude::OPTION_SOME_VALUE_ID
                && field.value.ty == parameter.ty
                && field.value.ownership == OwnershipMode::Value
                && matches!(&field.value.kind, ResolvedExprKind::Place(place)
                    if place.root == parameter.id && place.projections.is_empty())
        }
        _ => false,
    }
}

/// A single, direct value match. Case, field and arm identities are
/// authenticated by the template match validator in the caller's scope.
pub(crate) fn option_match(template: &ResolvedFunctionTemplate) -> bool {
    use super::{ResolvedExprKind, ResolvedMatchMode};
    let [input, rest @ ..] = template.params.as_slice() else {
        return false;
    };
    let scalar = |ty: &ResolvedType| {
        crate::vec_ops::resolved_element_is_admitted(ty)
            || matches!(ty, ResolvedType::TypeParameter { owner, index: 0 } if owner == &template.id)
    };
    if !option_slot(&input.ty, &template.id, template.type_parameters.len())
        || input.ownership != OwnershipMode::Value
        || !template.effects.is_empty()
        || !scalar(&template.return_type)
        || !rest
            .iter()
            .all(|p| p.ownership == OwnershipMode::Value && scalar(&p.ty))
    {
        return false;
    }
    let ResolvedExprKind::Block { statements, tail } = &template.body.kind else {
        return false;
    };
    let ResolvedExprKind::Match {
        mode: ResolvedMatchMode::Value,
        scrutinee,
        ..
    } = &tail.kind
    else {
        return false;
    };
    statements.is_empty()
        && scrutinee.ty == input.ty
        && scrutinee.ownership == OwnershipMode::Value
        && matches!(&scrutinee.kind, ResolvedExprKind::Place(place)
            if place.root == input.id && place.projections.is_empty())
}
