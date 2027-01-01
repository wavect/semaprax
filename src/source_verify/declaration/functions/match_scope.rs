//! Bounded lexical type facts for checked match patterns.
use super::*;
use crate::ast::{
    MatchMode, RecordMatchFieldPattern, RecordMatchPatternField, TypeDeclarationKind,
};

fn copy_fact(ty: &Type, current: &crate::ast::program_source::FunctionRef<'_>) -> bool {
    crate::source_verify::declared_type::function_value_scalar_type(ty)
        || matches!(ty, Type::Named { name, arguments } if arguments.is_empty()
            && current.payload().type_parameters.iter().any(|p| p.name == *name))
}

// Every nested field shares the arm's declaration, budget and name set.
// Publish none of the collected facts if a later field fails validation.
#[allow(clippy::too_many_arguments)]
fn record_facts(
    ty: &Type,
    name: &str,
    fields: &[RecordMatchPatternField],
    current: &crate::ast::program_source::FunctionRef<'_>,
    types: &TypeTable<'_>,
    depth: usize,
    remaining: &mut usize,
    names: &mut HashSet<String>,
    found: &mut Vec<(String, Type)>,
) -> Option<()> {
    if depth > 128 {
        return None;
    }
    let Type::Named { name: actual, .. } = ty else {
        return None;
    };
    if actual != name {
        return None;
    }
    let declaration = types.declaration(name)?;
    let TypeDeclarationKind::Record { fields: declared } = &declaration.kind else {
        return None;
    };
    if fields.len() != declared.len() {
        return None;
    }
    let mut seen = HashSet::new();
    for field in fields {
        *remaining = remaining.checked_sub(1)?;
        if !seen.insert(&field.name) {
            return None;
        }
        let mut matches = declared.iter().filter(|item| item.name == field.name);
        let item = matches.next()?;
        if matches.next().is_some() {
            return None;
        }
        let field_ty = types.record_field_type(ty, item)?;
        match &field.pattern {
            RecordMatchFieldPattern::Binding { name, .. } => {
                if !names.insert(name.clone()) {
                    return None;
                }
                if copy_fact(&field_ty, current) {
                    found.push((name.clone(), field_ty));
                }
            }
            RecordMatchFieldPattern::Wildcard { .. } => {}
            RecordMatchFieldPattern::Record {
                type_name, fields, ..
            } => {
                record_facts(
                    &field_ty,
                    type_name,
                    fields,
                    current,
                    types,
                    depth + 1,
                    remaining,
                    names,
                    found,
                )?;
            }
        }
    }
    Some(())
}

#[allow(clippy::too_many_arguments)]
pub(super) fn bind(
    program: &dyn ProgramSource,
    current: &crate::ast::program_source::FunctionRef<'_>,
    mode: MatchMode,
    scrutinee: &Expr,
    pattern: &MatchPattern,
    outer: &HashMap<String, Binding>,
    scope: &mut HashMap<String, Binding>,
    functions: &crate::source_verify::function_map::FunctionMap<'_>,
    types: &TypeTable<'_>,
) {
    let Some(ty) = crate::source_verify::generic_inference::expression_type_ref(
        program, current, scrutinee, outer, functions, types,
    ) else {
        return;
    };
    match (pattern, &ty) {
        (
            MatchPattern::Variant {
                type_name,
                case_name,
                fields,
                ..
            },
            Type::Named { name, arguments },
        ) if mode == MatchMode::Value
            && type_name == "Option"
            && name == "Option"
            && case_name == "Some"
            && arguments.len() == 1
            && fields.len() == 1
            && fields[0].name == "value" =>
        {
            scope.insert(
                fields[0].binding.clone(),
                static_binding(arguments[0].clone()),
            );
        }
        (
            MatchPattern::Record {
                type_name, fields, ..
            },
            _,
        ) => {
            let mut found = Vec::new();
            if record_facts(
                &ty,
                type_name,
                fields,
                current,
                types,
                1,
                &mut 4096,
                &mut HashSet::new(),
                &mut found,
            )
            .is_some()
            {
                for (name, ty) in found {
                    scope.insert(name, static_binding(ty));
                }
            }
        }
        _ => {}
    }
}

pub(super) fn clear_pattern_bindings(
    pattern: &MatchPattern,
    bindings: &mut HashMap<String, Binding>,
) {
    match pattern {
        MatchPattern::Variant { fields, .. } => {
            for field in fields {
                bindings.remove(&field.binding);
            }
        }
        MatchPattern::Record { fields, .. } => {
            for field in fields {
                clear_record_pattern_bindings(&field.pattern, bindings);
            }
        }
        MatchPattern::Binding { name, .. } => {
            bindings.remove(name);
        }
        MatchPattern::Wildcard { .. } | MatchPattern::Literal { .. } | MatchPattern::Or { .. } => {}
    }
}
fn clear_record_pattern_bindings(
    pattern: &RecordMatchFieldPattern,
    bindings: &mut HashMap<String, Binding>,
) {
    match pattern {
        RecordMatchFieldPattern::Binding { name, .. } => {
            bindings.remove(name);
        }
        RecordMatchFieldPattern::Record { fields, .. } => {
            for field in fields {
                clear_record_pattern_bindings(&field.pattern, bindings);
            }
        }
        RecordMatchFieldPattern::Wildcard { .. } => {}
    }
}
