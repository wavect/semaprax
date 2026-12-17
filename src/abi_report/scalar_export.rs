//! AST admission for the scalar export producers.

use crate::ast::{Function, ParamMode, Type};

/// Return the first exclusion reason for an already selected function.
pub(crate) fn admission(function: &Function) -> Option<&'static str> {
    if !function.explicit_id {
        return Some("automatic_identity");
    }
    if !function.type_parameters.is_empty() {
        return Some("generic_function");
    }
    if !function.effects.is_empty() {
        return Some("declared_effects");
    }
    for param in &function.params {
        if param.mode != ParamMode::Value {
            return Some("unsupported_parameter_mode");
        }
        if scalar_type_name(&param.ty).is_none() {
            return Some("unsupported_parameter_type");
        }
    }
    if scalar_type_name(&function.return_type).is_none() {
        return Some("unsupported_result_type");
    }
    None
}

/// Return the first exclusion reason under the closed `i64`/`bool` profile.
pub(crate) fn i64_bool_admission(function: &Function) -> Option<&'static str> {
    if !function.explicit_id {
        return Some("automatic_identity");
    }
    if !function.type_parameters.is_empty() {
        return Some("generic_function");
    }
    if !function.effects.is_empty() {
        return Some("declared_effects");
    }
    for param in &function.params {
        if param.mode != ParamMode::Value {
            return Some("unsupported_parameter_mode");
        }
        if !matches!(param.ty, Type::I64 | Type::Bool) {
            return Some("unsupported_parameter_type");
        }
    }
    if !matches!(function.return_type, Type::I64 | Type::Bool) {
        return Some("unsupported_result_type");
    }
    None
}

/// Return the exact language spelling for each admitted direct Copy scalar.
pub(crate) fn scalar_type_name(ty: &Type) -> Option<&'static str> {
    match ty {
        Type::I64 => Some("i64"),
        Type::I32 => Some("i32"),
        Type::Char => Some("char"),
        Type::U8 => Some("u8"),
        Type::F32 => Some("f32"),
        Type::F64 => Some("f64"),
        Type::Bool => Some("bool"),
        _ => None,
    }
}
