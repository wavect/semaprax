//! Owned Prelude Strings v1: what a match over one of its instances may yield.
use super::*;

/// `Option<string>`, or a `Result` whose arguments are `string` or one direct
/// Copy scalar with at least one `string`.
pub(crate) fn instance(declaration: &DeclarationId, arguments: &[ResolvedType]) -> bool {
    match arguments {
        [ResolvedType::String] => declaration.as_str() == crate::prelude::OPTION_ID,
        [ResolvedType::String, other] | [other, ResolvedType::String] => {
            declaration.as_str() == crate::prelude::RESULT_ID
                && (*other == ResolvedType::String || is_scalar_resolved_type(other))
        }
        _ => false,
    }
}

fn admitted(ty: &ResolvedType) -> bool {
    matches!(ty, ResolvedType::Nominal { declaration, arguments }
        if instance(declaration, arguments))
}

/// Every arm yields a Copy scalar, or in own mode the moved `string` or
/// another admitted instance. Borrowed arms never publish an owner.
pub(super) fn match_result(
    input: &ResolvedType,
    mode: ResolvedMatchMode,
    result: &ResolvedType,
    ownership: OwnershipMode,
) -> bool {
    mode != ResolvedMatchMode::Value
        && admitted(input)
        && ((ownership == OwnershipMode::Value && is_scalar_resolved_type(result))
            || (mode == ResolvedMatchMode::Own
                && ownership == OwnershipMode::Own
                && (*result == ResolvedType::String || admitted(result))))
}
