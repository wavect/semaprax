//! Owned Prelude Strings v1: what a match over one of its instances may yield.
use super::*;
use crate::source_verify::type_table::{
    owned_byte_record_copy_field_is_admitted, owned_string_prelude_instance_is_admitted,
};

fn admitted(ty: &Type) -> bool {
    matches!(ty, Type::Named { name, arguments }
        if owned_string_prelude_instance_is_admitted(name, arguments))
}

/// Every arm yields a Copy scalar, or in own mode the moved `string` or
/// another admitted instance. Borrowed arms never publish an owner.
pub(super) fn match_result(
    scrutinee: &Type,
    mode: MatchMode,
    result: &Type,
    ownership: ParamMode,
) -> bool {
    mode != MatchMode::Value
        && admitted(scrutinee)
        && ((ownership == ParamMode::Value && owned_byte_record_copy_field_is_admitted(result))
            || (mode == MatchMode::Own
                && ownership == ParamMode::Own
                && (*result == Type::String || admitted(result))))
}
