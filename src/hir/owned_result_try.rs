//! Resolution helpers for compiler-owned Result `?`.

use super::{DeclarationId, OwnershipMode, ResolvedExpr, ResolvedExprKind, ResolvedType};

pub(super) fn is_exact_owned_instance(operand: &ResolvedType, residual: &ResolvedType) -> bool {
    let ResolvedType::Nominal {
        declaration,
        arguments,
    } = operand
    else {
        return false;
    };
    let owned = |ty: &ResolvedType| matches!(ty, ResolvedType::Bytes | ResolvedType::String);
    let payload = |ty: &ResolvedType| {
        owned(ty)
            || crate::hir::is_scalar_resolved_type(ty)
            || matches!(ty, ResolvedType::TypeParameter { .. })
    };
    let ResolvedType::Nominal {
        declaration: residual_declaration,
        arguments: residual_arguments,
    } = residual
    else {
        return false;
    };
    declaration.as_str() == crate::prelude::RESULT_ID
        && residual_declaration == declaration
        && matches!((arguments.as_slice(), residual_arguments.as_slice()),
            ([ok, error], [residual_ok, residual_error])
                if error == residual_error
                    && (owned(ok) || owned(error))
                    && (owned(residual_ok) || owned(residual_error))
                    && payload(ok) && payload(error) && payload(residual_ok))
}

pub(super) fn ownership_for(operand: &ResolvedType, residual: &ResolvedType) -> OwnershipMode {
    if is_exact_owned_instance(operand, residual)
        && matches!(operand, ResolvedType::Nominal { arguments, .. } if matches!(arguments[0], ResolvedType::Bytes | ResolvedType::String))
    {
        OwnershipMode::Own
    } else {
        OwnershipMode::Value
    }
}

pub(super) fn resolve_result(
    operand: ResolvedExpr,
    residual_type: super::ResolvedResidualType,
    ok_type: &ResolvedType,
) -> (ResolvedExprKind, ResolvedType, OwnershipMode) {
    let ownership = ownership_for(&operand.ty, &residual_type);
    (
        ResolvedExprKind::Try {
            operand: Box::new(operand),
            result: DeclarationId::compiler(super::CompilerDeclaration::Result),
            ok_case: DeclarationId::compiler(super::CompilerDeclaration::ResultOk),
            ok_field: DeclarationId::compiler(super::CompilerDeclaration::ResultOkValue),
            err_case: DeclarationId::compiler(super::CompilerDeclaration::ResultErr),
            err_field: DeclarationId::compiler(super::CompilerDeclaration::ResultErrError),
            residual_type,
        },
        ok_type.clone(),
        ownership,
    )
}
