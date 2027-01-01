//! Bounded generic Result ownership, independently checked before HIR.
use super::*;
use crate::ast::Statement;

/// A pure, exact Copy Option factory with no computation in its body.
pub(in crate::source_verify) fn option_factory(function: &Function) -> bool {
    let [parameter] = function.type_parameters.as_slice() else {
        return false;
    };
    let Type::Named { name, arguments } = &function.return_type else {
        return false;
    };
    if name != "Option"
        || !matches!(arguments.as_slice(), [Type::Named { name, arguments }] if name == &parameter.name && arguments.is_empty())
        || !function.effects.is_empty()
        || function.yields.is_some()
    {
        return false;
    }
    let ExprKind::Block { statements, tail } = &function.body.kind else {
        return false;
    };
    if !statements.is_empty() {
        return false;
    }
    let ExprKind::ConstructVariant {
        type_name,
        type_arguments,
        case_name,
        fields,
        ..
    } = &tail.kind
    else {
        return false;
    };
    if type_name != "Option" || type_arguments != arguments {
        return false;
    }
    match (
        case_name.as_str(),
        function.params.as_slice(),
        fields.as_slice(),
    ) {
        ("None", [], []) => true,
        ("Some", [param], [field]) => {
            param.mode == ParamMode::Value
                && matches!(&param.ty, Type::Named { name, arguments } if name == &parameter.name && arguments.is_empty())
                && field.name == "value"
                && matches!(&field.value.kind, ExprKind::Var(name) if name == &param.name)
        }
        _ => false,
    }
}

pub(in crate::source_verify) fn slot(function: &Function, ty: &Type) -> bool {
    let [parameter] = function.type_parameters.as_slice() else {
        return false;
    };
    matches!(ty, Type::Named { name, arguments }
        if name == "Result" && matches!(arguments.as_slice(), [Type::Bytes, Type::Named { name, arguments }] | [Type::Named { name, arguments }, Type::Bytes]
            if arguments.is_empty() && name == &parameter.name))
}

pub(in crate::source_verify) fn profile(function: &Function) -> bool {
    slot(function, &function.return_type)
        && function
            .params
            .iter()
            .filter(|p| p.mode == ParamMode::Own)
            .count()
            == 1
        && function.params.iter().all(|p| {
            (p.mode == ParamMode::Own && p.ty == function.return_type)
                || (p.mode == ParamMode::Value && matches!(p.ty, Type::I64 | Type::Bool))
        })
}

pub(in crate::source_verify) fn arguments(function: &Function, arguments: &[Type]) -> bool {
    if copy_success(function) && arguments == [Type::Bytes] {
        return false;
    }
    matches!(
        arguments,
        [Type::I64
            | Type::I32
            | Type::Char
            | Type::U8
            | Type::Usize
            | Type::F32
            | Type::F64
            | Type::Bool
            | Type::Bytes]
    )
}

pub(in crate::source_verify) fn body(function: &Function, expression: &Expr) -> bool {
    if !profile(function) {
        return false;
    }
    if generic_function_expression_is_direct_scalar(expression) {
        return true;
    }
    match &expression.kind {
        ExprKind::Block { statements, tail } => statements.iter().all(
            |statement| matches!(statement, Statement::Let { value, .. } if body(function, value)),
        ) && body(function, tail),
        ExprKind::Try { operand } => generic_function_expression_is_direct_scalar(operand),
        ExprKind::ConstructVariant {
            type_name,
            type_arguments,
            case_name,
            fields,
            ..
        } => {
            type_name == "Result"
                && case_name == "Ok"
                && fields.len() == 1
                && fields[0].name == "value"
                && matches!(&function.return_type, Type::Named { arguments, .. } if arguments == type_arguments)
                && (generic_function_expression_is_direct_scalar(&fields[0].value)
                    || matches!(&fields[0].value.kind, ExprKind::Try { operand } if generic_function_expression_is_direct_scalar(operand)))
        }
        _ => false,
    }
}

pub(in crate::source_verify) fn copy_success(function: &Function) -> bool {
    matches!(&function.return_type, Type::Named { arguments, .. } if arguments.first().is_some_and(|ty| *ty != Type::Bytes))
}

pub(in crate::source_verify) fn substitutions(function: &Function) -> Vec<Vec<Type>> {
    let mut substitutions = owned_record_function_substitutions(1);
    if !copy_success(function) {
        substitutions.push(vec![Type::Bytes]);
    }
    substitutions
}

pub(in crate::source_verify) fn concrete_try(operand: &Type, result: &Type) -> bool {
    matches!((ordinary_result_arguments(operand), ordinary_result_arguments(result)),
        (Some((ok, error)), Some((residual_ok, residual_error)))
        if error == residual_error
            && (ok == residual_ok || matches!(error, Type::Bytes | Type::String))
            && owned_byte_prelude_instance_is_admitted("Result", &[ok.clone(), error.clone()])
            && owned_byte_prelude_instance_is_admitted("Result", &[residual_ok.clone(), residual_error.clone()]))
}

/// Match a by-value Option argument and return a scalar. The ordinary match
/// verifier checks the complete arm inventory for every scalar substitution.
pub(in crate::source_verify) fn option_match(function: &Function) -> bool {
    let [parameter] = function.type_parameters.as_slice() else {
        return false;
    };
    let [input, rest @ ..] = function.params.as_slice() else {
        return false;
    };
    let direct = |ty: &Type| {
        matches!(ty, Type::Named { name, arguments }
        if name == &parameter.name && arguments.is_empty())
    };
    let scalar = |ty: &Type| direct(ty) || crate::vec_ops::ast_element_is_admitted(ty);
    if !matches!(&input.ty, Type::Named { name, arguments }
        if name == "Option" && matches!(arguments.as_slice(), [ty] if direct(ty)))
        || input.mode != ParamMode::Value
        || !function.effects.is_empty()
        || function.yields.is_some()
        || !scalar(&function.return_type)
        || !rest
            .iter()
            .all(|p| p.mode == ParamMode::Value && scalar(&p.ty))
    {
        return false;
    }
    let ExprKind::Block { statements, tail } = &function.body.kind else {
        return false;
    };
    let ExprKind::Match {
        mode: crate::ast::MatchMode::Value,
        scrutinee,
        arms,
    } = &tail.kind
    else {
        return false;
    };
    statements.is_empty()
        && matches!(&scrutinee.kind, ExprKind::Var(name) if name == &input.name)
        && arms.iter().all(|arm| arm.guard.is_none()
            && matches!(&arm.pattern, crate::ast::MatchPattern::Variant { type_name, .. } if type_name == "Option")
            && generic_function_expression_is_direct_scalar(&arm.value))
}
