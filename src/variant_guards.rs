//! Copy Variant Guards v1: structural admission, never an authority shortcut.
use crate::hir::{
    self, DeclarationIndex, OwnershipMode, ResolvedExpr, ResolvedExprKind, ResolvedMatchMode,
    ResolvedMatchPattern, ResolvedType,
};

pub(crate) fn copy_variant(declarations: &DeclarationIndex, ty: &ResolvedType) -> bool {
    matches!(ty, ResolvedType::Nominal { .. })
        && crate::loop_calls::resolved_match_scrutinee_admitted(declarations, ty)
}

/// A by-value variant or refutable-scalar selection can join a flat Copy
/// record in the same aggregate storage used by a Copy variant. Recheck both
/// shapes from resolved declarations before any backend uses that destination.
pub(crate) fn flat_record_result(
    declarations: &DeclarationIndex,
    scrutinee: &ResolvedType,
    result: &ResolvedType,
) -> bool {
    hir::copy_record_collection::admitted(declarations, result)
        && (hir::is_refutable_match_scalar(scrutinee) || copy_variant(declarations, scrutinee))
}

/// Operators and exact scalar place reads allocate and consume no owners.
/// The ordinary validator must still authenticate every expression and place.
pub(crate) fn scalar_guard_shape(guard: &ResolvedExpr) -> bool {
    let mut pending = vec![guard];
    while let Some(expression) = pending.pop() {
        if expression.ownership != OwnershipMode::Value
            || !hir::is_scalar_resolved_type(&expression.ty)
        {
            return false;
        }
        match &expression.kind {
            ResolvedExprKind::Int(_)
            | ResolvedExprKind::Uint32(_)
            | ResolvedExprKind::Int32(_)
            | ResolvedExprKind::Char(_)
            | ResolvedExprKind::Uint8(_)
            | ResolvedExprKind::Usize(_)
            | ResolvedExprKind::Float32(_)
            | ResolvedExprKind::Float64(_)
            | ResolvedExprKind::Bool(_) => {}
            ResolvedExprKind::Place(place) if place.projections.is_empty() => {}
            ResolvedExprKind::Unary { value, .. } => pending.push(value),
            ResolvedExprKind::Binary { left, right, .. } => {
                pending.push(right);
                pending.push(left);
            }
            _ => return false,
        }
    }
    true
}

/// General ordinary Boolean guards. Existing validators still authenticate the
/// complete tree, effects, places and ownership; guard scopes must restore the
/// surrounding ownership state before selection or fallthrough.
pub(crate) fn guard_shape(guard: &ResolvedExpr) -> bool {
    if guard.ty != ResolvedType::Bool || guard.ownership != OwnershipMode::Value {
        return false;
    }
    let mut pending = vec![guard];
    while let Some(expression) = pending.pop() {
        if matches!(
            expression.kind,
            ResolvedExprKind::LexicalExit { .. }
                | ResolvedExprKind::Closure { .. }
                | ResolvedExprKind::FunctionReference { .. }
                | ResolvedExprKind::Invoke { .. }
                | ResolvedExprKind::Yield { .. }
                | ResolvedExprKind::Try { .. }
                | ResolvedExprKind::TryOption { .. }
        ) {
            return false;
        }
        if matches!(&expression.kind, ResolvedExprKind::Block {statements,..} if statements.iter().any(|s|matches!(s, crate::hir::ResolvedStatement::Unsafe{..})))
        {
            return false;
        }
        crate::hir::push_resolved_expression_children_in_authored_order(expression, &mut pending);
    }
    true
}

pub(crate) fn admitted(
    declarations: &DeclarationIndex,
    ty: &ResolvedType,
    mode: ResolvedMatchMode,
    pattern: &ResolvedMatchPattern,
    guard: &ResolvedExpr,
) -> bool {
    mode == ResolvedMatchMode::Value
        && copy_variant(declarations, ty)
        && matches!(
            pattern,
            ResolvedMatchPattern::Variant { .. }
                | ResolvedMatchPattern::Wildcard
                | ResolvedMatchPattern::Or(_)
        )
        && guard_shape(guard)
}
