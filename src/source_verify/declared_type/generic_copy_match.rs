//! Exact value-mode generic Copy-record match profile.
use super::*;
use crate::ast::MatchPattern;

pub(in crate::source_verify) fn profile(function: &Function, types: &TypeTable<'_>) -> bool {
    let [slot] = function.type_parameters.as_slice() else {
        return false;
    };
    let [parameter] = function.params.as_slice() else {
        return false;
    };
    if !function.effects.is_empty()
        || function.yields.is_some()
        || parameter.mode != ParamMode::Value
    {
        return false;
    }
    let symbolic = |ty: &Type, name: &str| matches!(ty, Type::Named { name: found, arguments } if found == name && arguments.is_empty());
    if !symbolic(&function.return_type, &slot.name) {
        return false;
    }
    let Type::Named { name, arguments } = &parameter.ty else {
        return false;
    };
    if !matches!(arguments.as_slice(), [ty] if symbolic(ty, &slot.name)) {
        return false;
    }
    let Some(record) = types.declaration(name) else {
        return false;
    };
    let [record_slot] = record.type_parameters.as_slice() else {
        return false;
    };
    let TypeDeclarationKind::Record { fields } = &record.kind else {
        return false;
    };
    if !(1..=8).contains(&fields.len())
        || !record.invariants().is_empty()
        || !fields.iter().all(|field| {
            symbolic(&field.ty, &record_slot.name)
                || crate::vec_ops::ast_element_is_admitted(&field.ty)
        })
    {
        return false;
    }
    let ExprKind::Block { statements, tail } = &function.body.kind else {
        return false;
    };
    if !statements.is_empty() {
        return false;
    }
    let ExprKind::Match {
        mode: MatchMode::Value,
        scrutinee,
        arms,
    } = &tail.kind
    else {
        return false;
    };
    if !matches!(&scrutinee.kind, ExprKind::Var(value) if value == &parameter.name) {
        return false;
    }
    let [arm] = arms.as_slice() else { return false };
    if arm.guard.is_some() || !generic_function_expression_is_direct_scalar(&arm.value) {
        return false;
    }
    let MatchPattern::Record {
        type_name,
        fields: pattern,
        ..
    } = &arm.pattern
    else {
        return false;
    };
    if type_name != name || pattern.len() != fields.len() {
        return false;
    }
    let mut names = HashSet::new();
    pattern.iter().all(|item| {
        matches!(item.pattern, RecordMatchFieldPattern::Binding { .. })
            && names.insert(item.name.as_str())
            && fields.iter().any(|field| field.name == item.name)
    })
}

/// Consulted only for a previously classified Copy signature.
pub(in crate::source_verify) fn symbolic_input(
    declaration: &crate::ast::TypeDeclaration,
    arguments: &[Type],
    parameters: &HashSet<&str>,
) -> bool {
    ((declaration.name == "Option" && declaration.stable_id == crate::prelude::OPTION_ID)
        || matches!(declaration.kind, TypeDeclarationKind::Record { .. }))
        && parameters.len() == 1
        && matches!(arguments, [Type::Named { name, arguments }]
            if arguments.is_empty() && parameters.contains(name.as_str()))
}
