//! Exact provisional owner identity; HIR scope independently limits its uses.
use crate::hir::{ResolvedFunction, ResolvedType, ValueId};

/// `Bytes`, `string` and `Option<string>` results hold loans in `ensures`.
pub(super) fn root(function: &ResolvedFunction) -> Option<&ValueId> {
    let admitted = match &function.return_type {
        ResolvedType::Bytes | ResolvedType::String => true,
        ResolvedType::Nominal {
            declaration,
            arguments,
        } => {
            declaration.as_str() == crate::prelude::OPTION_ID
                && arguments.as_slice() == [ResolvedType::String]
        }
        _ => false,
    };
    admitted.then_some(&function.result_id)
}
