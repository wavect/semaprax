//! Source twin of the authenticated Copy Variant Guards v1 profile.
use super::{binding::Binding, diagnostics::is_scalar_source_type, type_table::TypeTable};
use crate::ast::{Expr, ExprKind, MatchMode, MatchPattern, ParamMode, Type};
use std::collections::HashMap;

pub(super) fn copy_variant(types: &TypeTable<'_>, ty: &Type) -> bool {
    let (Type::Named { name, arguments }, Some(cases)) = (ty, types.variant_cases(ty)) else {
        return false;
    };
    let Some(declaration) = types.declaration(name) else {
        return false;
    };
    cases.iter().all(|case| {
        case.fields.iter().all(|field| {
            TypeTable::substitute_variant_type(declaration, arguments, &field.ty)
                .is_some_and(|ty| is_scalar_source_type(&ty) || types.is_recursive_variant(&ty))
        })
    })
}

/// Source twin of `hir::generic_result::copy_field`: an `Option` or `Result` of
/// Copy scalars, or a declared variant without type parameters whose payloads
/// are Copy scalars.
pub(super) fn copy_field(types: &TypeTable<'_>, ty: &Type) -> bool {
    crate::prelude::ast_copy_outcome(ty)
        || (matches!(ty, Type::Named { name, arguments }
            if arguments.is_empty()
                && !crate::prelude::is_reserved_type_name(name)
                && types
                    .declaration(name)
                    .is_some_and(|declaration| declaration.type_parameters.is_empty()))
            && types
                .variant_cases(ty)
                .is_some_and(|cases| !cases.is_empty())
            && copy_variant(types, ty))
}

pub(super) fn scalar_guard_shape(guard: &Expr, bindings: &HashMap<String, Binding>) -> bool {
    let mut pending = vec![guard];
    while let Some(expression) = pending.pop() {
        match &expression.kind {
            ExprKind::Int(_)
            | ExprKind::Int32(_)
            | ExprKind::Char(_)
            | ExprKind::Uint8(_)
            | ExprKind::Usize(_)
            | ExprKind::Float32(_)
            | ExprKind::Float64(_)
            | ExprKind::Bool(_) => {}
            ExprKind::Var(name)
                if bindings.get(name).is_some_and(|binding| {
                    binding.mode == ParamMode::Value && is_scalar_source_type(&binding.ty)
                }) => {}
            ExprKind::VecConstructor { value, .. } | ExprKind::Unary { value, .. } => {
                pending.push(value)
            }
            ExprKind::Binary { left, right, .. } => {
                pending.push(right);
                pending.push(left);
            }
            _ => return false,
        }
    }
    true
}

pub(super) fn guard_shape(guard: &Expr, bindings: &HashMap<String, Binding>) -> bool {
    if scalar_guard_shape(guard, bindings) {
        return true;
    }
    let mut pending = vec![guard];
    while let Some(expression) = pending.pop() {
        if matches!(
            expression.kind,
            ExprKind::LexicalExit { .. }
                | ExprKind::Closure { .. }
                | ExprKind::Yield { .. }
                | ExprKind::Try { .. }
        ) {
            return false;
        }
        if matches!(&expression.kind, ExprKind::Call {name,..} if bindings.get(name).is_some_and(|binding| matches!(binding.ty,Type::Function {..} | Type::OnceFunction | Type::OnceFunctionI64 | Type::OnceFunctionI64Pair | Type::MutFunctionI64)))
        {
            return false;
        }
        if matches!(&expression.kind,ExprKind::Block{statements,..} if statements.iter().any(|s| matches!(s,crate::ast::Statement::Unsafe{..})))
        {
            return false;
        }
        expression.for_each_child(|child| pending.push(child));
    }
    true
}
/// Help of a scalar `match` guard that gives a binding away.
pub(super) const GUARD_HELP: &str = "a guard that fails is followed by the next arm, which would use the binding again: bind the result before the `match`, as in `let found = f(text);`, and test `found` in the guard";

pub(super) fn ownership_unchanged(
    before: &HashMap<String, Binding>,
    after: &HashMap<String, Binding>,
) -> bool {
    before.iter().all(|(name, binding)| {
        after.get(name).is_some_and(|other| {
            binding.availability == other.availability
                && binding.moved_places == other.moved_places
                && binding.definitely_partial == other.definitely_partial
        })
    })
}

pub(super) fn admission(
    types: &TypeTable<'_>,
    ty: &Type,
    mode: MatchMode,
    pattern: &MatchPattern,
) -> bool {
    mode == MatchMode::Value
        && copy_variant(types, ty)
        && matches!(
            pattern,
            MatchPattern::Variant { .. } | MatchPattern::Wildcard { .. } | MatchPattern::Or { .. }
        )
}
