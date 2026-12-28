//! Authored variant signature and expression profile.
use super::*;

pub(in crate::source_verify) fn slot(
    function: &Function,
    ty: &Type,
    types: &TypeTable<'_>,
) -> bool {
    if generic_collection::slot(function, ty)
        && matches!(ty, Type::Named { name, .. } if name == "IterStep")
    {
        return true;
    }
    let [parameter] = function.type_parameters.as_slice() else {
        return false;
    };
    let Type::Named { name, arguments } = ty else {
        return false;
    };
    if matches!(name.as_str(), "Option" | "Result")
        || !matches!(arguments.as_slice(), [Type::Bytes, Type::Named { name, arguments }] if name == &parameter.name && arguments.is_empty())
    {
        return false;
    }
    owned_record_function_substitutions(1)
        .iter()
        .all(|replacement| {
            types.is_flat_owned_byte_variant(&Type::Named {
                name: name.clone(),
                arguments: vec![Type::Bytes, replacement[0].clone()],
            })
        })
}
pub(in crate::source_verify) fn profile(function: &Function, types: &TypeTable<'_>) -> bool {
    if generic_collection::profile(function)
        && std::iter::once(&function.return_type)
            .chain(function.params.iter().map(|p| &p.ty))
            .any(|ty| matches!(ty, Type::Named { name, .. } if name == "IterStep"))
    {
        return true;
    }
    let [parameter] = function.type_parameters.as_slice() else {
        return false;
    };
    let scalar = |ty: &Type| {
        crate::vec_ops::ast_element_is_admitted(ty)
            || matches!(ty, Type::Named { name, arguments } if name == &parameter.name && arguments.is_empty())
    };
    let owned = function
        .params
        .iter()
        .filter(|p| p.mode == ParamMode::Own)
        .collect::<Vec<_>>();
    function.effects.is_empty()
        && owned.len() == 1
        && slot(function, &owned[0].ty, types)
        && (slot(function, &function.return_type, types) || scalar(&function.return_type))
        && function.params.iter().all(|p| {
            (p.mode == ParamMode::Own && slot(function, &p.ty, types))
                || (p.mode == ParamMode::Value && scalar(&p.ty))
        })
}
pub(in crate::source_verify) fn body(
    function: &Function,
    types: &TypeTable<'_>,
    expression: &Expr,
) -> bool {
    if !profile(function, types) {
        return false;
    }
    let mut pending = vec![expression];
    while let Some(expression) = pending.pop() {
        if generic_function_expression_is_direct_scalar(expression) {
            continue;
        }
        match &expression.kind {
            ExprKind::ConstructVariant {
                type_name,
                type_arguments,
                fields,
                ..
            } => {
                if !slot(
                    function,
                    &Type::Named {
                        name: type_name.clone(),
                        arguments: type_arguments.clone(),
                    },
                    types,
                ) {
                    return false;
                }
                pending.extend(fields.iter().map(|field| &field.value));
            }
            ExprKind::Match {
                scrutinee, arms, ..
            } => {
                pending.push(scrutinee);
                for arm in arms {
                    if arm.guard.is_some()
                        || !matches!(arm.pattern, crate::ast::MatchPattern::Variant { .. })
                    {
                        return false;
                    }
                    pending.push(&arm.value);
                }
            }
            ExprKind::Call { args, .. } => pending.extend(args),
            ExprKind::If {
                condition,
                then_branch,
                else_branch,
            } => pending.extend([
                condition.as_ref(),
                then_branch.as_ref(),
                else_branch.as_ref(),
            ]),
            ExprKind::Block { statements, tail } => {
                pending.push(tail);
                for statement in statements {
                    pending
                        .extend((0..statement.child_count()).filter_map(|at| statement.child(at)));
                }
            }
            _ => return false,
        }
    }
    true
}

pub(in crate::source_verify) fn parameter_slot(
    ty: &Type,
    parameters: &HashSet<&str>,
    types: &TypeTable<'_>,
) -> bool {
    let Type::Named { name, arguments } = ty else {
        return false;
    };
    parameters.len() == 1
        && !matches!(name.as_str(), "Option" | "Result")
        && matches!(arguments.as_slice(),[Type::Bytes,Type::Named{name,arguments}] if arguments.is_empty()&&parameters.contains(name.as_str()))
        && owned_record_function_substitutions(1).iter().all(|args| {
            types.is_flat_owned_byte_variant(&Type::Named {
                name: name.clone(),
                arguments: vec![Type::Bytes, args[0].clone()],
            })
        })
}
pub(in crate::source_verify) fn match_result(
    template: Option<&Function>,
    types: &TypeTable<'_>,
    mode: crate::ast::MatchMode,
    ty: &Type,
    ownership: ParamMode,
) -> bool {
    // The immutable LAW-08 carrier may return a List from a value-mode
    // ListStep match. Keep this monomorphic and effect-free; the source-bound
    // Lean exporter further authenticates the exact structural bodies. One
    // additional i64 value parameter supports insertion into the List; an
    // actual List input remains required, with at most two value parameters.
    if mode == crate::ast::MatchMode::Value
        && ownership == ParamMode::Value
        && matches!(ty, Type::Named { name, arguments }
            if name == "List" && arguments.as_slice() == [Type::I64])
        && template.is_some_and(|function| {
            function.type_parameters.is_empty()
                && function.effects.is_empty()
                && &function.return_type == ty
                && (1..=2).contains(&function.params.len())
                && function.params.iter().any(|parameter| &parameter.ty == ty)
                && function.params.iter().all(|parameter| {
                    parameter.mode == ParamMode::Value
                        && (&parameter.ty == ty || parameter.ty == Type::I64)
                })
        })
    {
        return true;
    }
    // LAW-08's monomorphic list carrier is the consuming Iter<i64> tail.
    // Restrict aggregate arm results to a pure function that owns that exact
    // carrier and returns its compiler-owned Vec<i64> sequence result.
    if mode == crate::ast::MatchMode::Own
        && ownership == ParamMode::Own
        && matches!(ty, Type::Named { name, arguments } if name == "Vec" && arguments.as_slice() == [Type::I64])
        && template.is_some_and(|function| {
            function.type_parameters.is_empty()
                && function.effects.is_empty()
                && &function.return_type == ty
                && function.params.len() <= 2
                && function.params.iter().any(|parameter| {
                    parameter.mode == ParamMode::Own
                        && matches!(&parameter.ty, Type::Named { name, arguments } if name == "Iter" && arguments.as_slice() == [Type::I64])
                })
                && function.params.iter().all(|parameter| {
                    parameter.mode == ParamMode::Own
                        && matches!(&parameter.ty, Type::Named { name, arguments } if matches!(name.as_str(), "Iter" | "Vec") && arguments.as_slice() == [Type::I64])
                })
        })
    {
        return true;
    }
    if mode == crate::ast::MatchMode::Own
        && ownership == ParamMode::Own
        && matches!(ty, Type::Named { name, .. } if name == "IterStep")
        && types.is_admitted_iterator(ty)
        && types.is_flat_owned_byte_variant(ty)
    {
        return true;
    }
    template.is_some_and(|function| profile(function, types))
        && ((ownership == ParamMode::Value && crate::vec_ops::ast_element_is_admitted(ty))
            || (mode == crate::ast::MatchMode::Own
                && ownership == ParamMode::Own
                && types.is_flat_owned_byte_variant(ty)
                && !matches!(ty,Type::Named{name,..} if matches!(name.as_str(),"Option"|"Result"))))
}

// Expression shapes that the body of a generic function may use.

/// Shapes that only some generic functions may use.
#[derive(Clone, Copy, Default)]
struct Admits {
    composition: bool,
    closures: bool,
    collection_loops: bool,
}

/// Contract clauses use this set.
pub(in crate::source_verify) fn generic_function_expression_is_direct_scalar(
    expression: &Expr,
) -> bool {
    refused(expression, Admits::default()).is_none()
}

#[cfg(test)]
pub(in crate::source_verify) fn generic_function_expression_is_owned_record_composition(
    function: &Function,
    types: &TypeTable<'_>,
    expression: &Expr,
) -> bool {
    super::generic_composition::is_admitted(function, types, expression)
}

#[cfg(test)]
pub(in crate::source_verify) fn generic_collection_expression_is_admitted(
    expression: &Expr,
) -> bool {
    generic_function_expression_is_admitted(expression, false, true)
}

#[cfg(test)]
pub(in crate::source_verify) fn generic_function_expression_is_admitted(
    expression: &Expr,
    composition: bool,
    closures: bool,
) -> bool {
    let admits = Admits {
        composition,
        closures,
        collection_loops: false,
    };
    refused(expression, admits).is_none()
}

/// The first expression of the body that no generic function of this kind may
/// use. Everything else is decided by checking each admitted type argument.
pub(in crate::source_verify) fn generic_function_refused_expression<'a>(
    function: &'a Function,
    types: &TypeTable<'_>,
) -> Option<&'a Expr> {
    let collection = super::generic_collection::profile(function);
    refused(
        &function.body,
        Admits {
            composition: super::generic_function_has_owned_record_composition(function, types),
            closures: collection,
            collection_loops: collection,
        },
    )
}

fn refused(expression: &Expr, admits: Admits) -> Option<&Expr> {
    // Source contour validation separately checks that the exit is a statement
    // tail and belongs to the nearest loop or this function. Do not extend
    // that permission to a closure, contract or operand of a return.
    #[derive(Clone, Copy)]
    enum Scope {
        Closed,
        Function,
        Loop,
    }
    let initial = if admits.collection_loops {
        Scope::Function
    } else {
        Scope::Closed
    };
    let mut pending = vec![(expression, initial)];
    while let Some((expression, scope)) = pending.pop() {
        match &expression.kind {
            ExprKind::LexicalExit { value, .. } if matches!(scope, Scope::Loop) => {
                if let Some(operand) = value {
                    pending.push((operand.as_ref(), Scope::Closed));
                }
            }
            ExprKind::LexicalExit { .. } => return Some(expression),
            ExprKind::Closure { body, .. } => {
                if !admits.closures {
                    return Some(expression);
                }
                pending.push((body.as_ref(), Scope::Closed));
            }
            ExprKind::Int(_)
            | ExprKind::Int32(_)
            | ExprKind::Char(_)
            | ExprKind::Uint8(_)
            | ExprKind::Usize(_)
            | ExprKind::Float32(_)
            | ExprKind::Float64(_)
            | ExprKind::Bool(_)
            | ExprKind::String(_)
            | ExprKind::BorrowedUtf8Literal(_)
            | ExprKind::Var(_) => {}
            ExprKind::Uint32(_) | ExprKind::ArrayU8(_) | ExprKind::RepeatArrayU8 { .. } => {
                return Some(expression)
            }
            ExprKind::Call { args, .. } => {
                pending.extend(args.iter().rev().map(|arg| (arg, scope)))
            }
            ExprKind::VecConstructor { value, .. } | ExprKind::Unary { value, .. } => {
                pending.push((value, scope))
            }
            ExprKind::Binary { left, right, .. } => {
                pending.push((right, scope));
                pending.push((left, scope));
            }
            ExprKind::Block { statements, tail } => {
                pending.push((tail, scope));
                for statement in statements.iter().rev() {
                    for index in (0..statement.child_count()).rev() {
                        if let Some(child) = statement.child(index) {
                            // Only loops have a second child, their body.
                            let next = match (scope, index) {
                                (Scope::Function, 1) => Scope::Loop,
                                _ => scope,
                            };
                            pending.push((child, next));
                        }
                    }
                }
            }
            ExprKind::If {
                condition,
                then_branch,
                else_branch,
            } => {
                pending.push((else_branch, scope));
                pending.push((then_branch, scope));
                pending.push((condition, scope));
            }
            ExprKind::ConstructRecord { fields, .. } => {
                if !admits.composition {
                    return Some(expression);
                }
                pending.extend(fields.iter().rev().map(|field| (&field.value, scope)));
            }
            ExprKind::UpdateRecord { base, fields } => {
                if !admits.composition {
                    return Some(expression);
                }
                pending.extend(fields.iter().rev().map(|field| (&field.value, scope)));
                pending.push((base, scope));
            }
            ExprKind::Project { base, .. } if admits.composition => pending.push((base, scope)),
            ExprKind::Match {
                scrutinee, arms, ..
            } => {
                if !admits.composition {
                    return Some(expression);
                }
                for arm in arms.iter().rev() {
                    pending.push((&arm.value, scope));
                    if let Some(guard) = &arm.guard {
                        pending.push((guard, scope));
                    }
                }
                pending.push((scrutinee, scope));
            }
            ExprKind::ConstructVariant { .. }
            | ExprKind::Project { .. }
            | ExprKind::Try { .. }
            | ExprKind::Yield { .. }
            | ExprKind::MethodCall { .. }
            | ExprKind::SuperMethod { .. } => return Some(expression),
        }
    }
    None
}
