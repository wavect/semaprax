//! Closed interpreter lowering for Copy `Result`/`Option` postfix `?`.
//!
//! The verifier admits only direct Copy scalar payloads here, so neither the
//! carrier nor the residual owns a cleanup-plan leaf. The residual leaves
//! through the same `Flow::Residual` edge as owned `?`: `call_frame_inner`
//! stages it as the function result, then checks every `ensures` clause.

use super::*;
use crate::prelude::{
    OPTION_ID, OPTION_NONE_ID, OPTION_SOME_ID, OPTION_SOME_VALUE_ID, RESULT_ERR_ERROR_ID,
    RESULT_ERR_ID, RESULT_ID, RESULT_OK_ID, RESULT_OK_VALUE_ID,
};

/// Type arguments of one compiler-owned carrier whose payloads are all direct
/// Copy scalars.
fn copy_carrier<'a>(ty: &'a ResolvedType, id: &str) -> Option<&'a [ResolvedType]> {
    let ResolvedType::Nominal {
        declaration,
        arguments,
    } = ty
    else {
        return None;
    };
    (declaration.as_str() == id && arguments.iter().all(hir::is_scalar_resolved_type))
        .then_some(arguments)
}

/// Re-derive the verifier's Copy profile from the resolved node alone.
pub(super) fn is_admitted(expression: &ResolvedExpr) -> bool {
    let (operand, instances_match) = match &expression.kind {
        ResolvedExprKind::Try {
            operand,
            result,
            ok_case,
            ok_field,
            err_case,
            err_field,
            residual_type,
        } => (
            operand,
            result.as_str() == RESULT_ID
                && ok_case.as_str() == RESULT_OK_ID
                && ok_field.as_str() == RESULT_OK_VALUE_ID
                && err_case.as_str() == RESULT_ERR_ID
                && err_field.as_str() == RESULT_ERR_ERROR_ID
                && matches!(
                    (
                        copy_carrier(&operand.ty, RESULT_ID),
                        copy_carrier(residual_type, RESULT_ID),
                    ),
                    (Some([ok, error]), Some([_, residual_error]))
                        if *ok == expression.ty && error == residual_error
                ),
        ),
        ResolvedExprKind::TryOption {
            operand,
            option,
            some_case,
            some_field,
            none_case,
            residual_type,
        } => (
            operand,
            option.as_str() == OPTION_ID
                && some_case.as_str() == OPTION_SOME_ID
                && some_field.as_str() == OPTION_SOME_VALUE_ID
                && none_case.as_str() == OPTION_NONE_ID
                && matches!(
                    (
                        copy_carrier(&operand.ty, OPTION_ID),
                        copy_carrier(residual_type, OPTION_ID),
                    ),
                    (Some([some]), Some([_])) if *some == expression.ty
                ),
        ),
        _ => return false,
    };
    instances_match
        && operand.ownership == hir::OwnershipMode::Value
        && expression.ownership == hir::OwnershipMode::Value
}

/// One staged early return, retyped to the enclosing function's carrier.
fn copy_residual(ty: &ResolvedType, case: &hir::DeclarationId, fields: FieldMap) -> Flow {
    let ResolvedType::Nominal { declaration, .. } = ty else {
        return Flow::Guard("Copy postfix `?` residual is not nominal");
    };
    Flow::Residual(Value::Variant(Arc::new(OwnedVariantValue {
        ty: ty.clone(),
        variant: declaration.clone(),
        case: case.clone(),
        fields,
    })))
}

/// The ordinary carrier of a compact byte or integer read. Only a `match`
/// directly over such a call reads the compact form.
pub(super) fn named_carrier(ty: &ResolvedType, value: Value) -> Result<Value, Flow> {
    let payload = match value {
        Value::OptionU8(byte) => byte.map(Value::Uint8),
        Value::OptionI64(integer) => integer.map(Value::Int),
        other => return Ok(other),
    };
    if copy_carrier(ty, OPTION_ID).is_none() {
        return Err(Flow::Guard("compact Option result has another type"));
    }
    Ok(option(ty.clone(), payload))
}

/// The ordinary carrier of `payload`, whose type is the `Option` `ty`.
pub(super) fn option(ty: ResolvedType, payload: Option<Value>) -> Value {
    let case = if payload.is_some() {
        OPTION_SOME_ID
    } else {
        OPTION_NONE_ID
    };
    Value::Variant(Arc::new(OwnedVariantValue {
        ty,
        variant: hir::DeclarationId::new(OPTION_ID),
        case: hir::DeclarationId::new(case),
        fields: payload
            .map(|value| (hir::DeclarationId::new(OPTION_SOME_VALUE_ID), value))
            .into_iter()
            .collect(),
    }))
}

impl Evaluator<'_> {
    pub(super) fn evaluate_copy_try(
        &mut self,
        expression: &ResolvedExpr,
        environment: &mut Environment,
        depth: usize,
    ) -> Result<Value, Flow> {
        if !is_admitted(expression) {
            return Err(Flow::Guard(
                "postfix `?` metadata is outside its authenticated Copy profile",
            ));
        }
        let (operand, success, failure, residual_type) = match &expression.kind {
            ResolvedExprKind::Try {
                operand,
                ok_case,
                ok_field,
                err_case,
                err_field,
                residual_type,
                ..
            } => (
                operand,
                (ok_case, ok_field),
                (err_case, Some(err_field)),
                residual_type,
            ),
            ResolvedExprKind::TryOption {
                operand,
                some_case,
                some_field,
                none_case,
                residual_type,
                ..
            } => (
                operand,
                (some_case, some_field),
                (none_case, None),
                residual_type,
            ),
            _ => unreachable!("Copy `?` admission checked the expression kind"),
        };
        let carrier = match self.evaluate(operand, environment, depth)? {
            Value::Variant(carrier) if carrier.ty == operand.ty => carrier,
            _ => {
                return Err(Flow::Guard(
                    "Copy postfix `?` carrier disagrees with its operand",
                ))
            }
        };
        let selected = if carrier.case == *success.0 {
            Some(success.1)
        } else if carrier.case == *failure.0 {
            failure.1
        } else {
            return Err(Flow::Guard("Copy postfix `?` carrier has an invalid tag"));
        };
        if carrier.fields.len() != usize::from(selected.is_some()) {
            return Err(Flow::Guard(
                "Copy postfix `?` carrier payload inventory is inconsistent",
            ));
        }
        // The operand may be a named carrier that stays readable: copy out.
        let payload = match selected {
            Some(field) => Some((
                field.clone(),
                self.clone_value(carrier.fields.get(field).ok_or(Flow::Guard(
                    "Copy postfix `?` carrier omits its selected payload",
                ))?)?,
            )),
            None => None,
        };
        if carrier.case == *success.0 {
            return match (payload, &expression.ty) {
                (Some((_, value)), ty)
                    if hir::is_scalar_resolved_type(ty) && self.value_has_type(&value, ty) =>
                {
                    Ok(value)
                }
                _ => Err(Flow::Guard(
                    "Copy postfix `?` payload disagrees with its success type",
                )),
            };
        }
        Err(copy_residual(
            residual_type,
            failure.0,
            payload.into_iter().collect(),
        ))
    }

    /// The scrutinee of a `match`, where a compact read needs no carrier.
    pub(super) fn evaluate_scrutinee(
        &mut self,
        scrutinee: &ResolvedExpr,
        environment: &mut Environment,
        depth: usize,
    ) -> Result<Value, Flow> {
        if !matches!(scrutinee.kind, ResolvedExprKind::Call { .. }) {
            return self.evaluate(scrutinee, environment, depth);
        }
        self.begin_expression(scrutinee, depth)?;
        let outcome = self.evaluate_call_expression(scrutinee, environment, depth);
        if matches!(outcome, Err(Flow::Failure(_))) {
            self.site_failure(scrutinee);
        }
        outcome
    }
}
