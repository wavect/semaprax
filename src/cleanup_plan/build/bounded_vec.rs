//! Cleanup-plan synthetic-call handling for compiler-owned bounded Vec.

use crate::diagnostic::Diagnostic;
use crate::hir::{DeclarationId, ExpressionId, ResolvedParam, ResolvedType};
#[cfg(test)]
use crate::hir::{ResolvedExpr, ResolvedExprKind};

use super::{plan_error, PlanBuilder, StorageId};

impl PlanBuilder<'_> {
    /// The compiler-owned parameter list one already-resolved bounded `Vec`
    /// call must have, re-derived from the plan builder's own program facts.
    pub(super) fn bounded_vec_params(
        &self,
        op: crate::vec_ops::VecOp,
        callee: &DeclarationId,
        has_instance: bool,
        argument_count: usize,
        type_arguments: &[ResolvedType],
        expression: &ExpressionId,
    ) -> Result<Vec<ResolvedParam>, Diagnostic> {
        if op == crate::vec_ops::VecOp::UpdateField {
            let [element] = type_arguments else {
                return Err(plan_error("scalar update missing element"));
            };
            if has_instance || argument_count != 3 {
                return Err(plan_error("scalar update invalid call shape"));
            }
            return crate::vec_ops::field_update::params(
                &self.program.declarations,
                element,
                callee.as_str(),
            )
            .ok_or_else(|| plan_error("scalar update forged descriptor"));
        }
        resolved_params(
            &self.program.declarations,
            op,
            has_instance,
            argument_count,
            type_arguments,
            expression,
        )
    }
}

fn resolved_params(
    declarations: &crate::hir::DeclarationIndex,
    op: crate::vec_ops::VecOp,
    has_instance: bool,
    argument_count: usize,
    type_arguments: &[ResolvedType],
    expression: &ExpressionId,
) -> Result<Vec<ResolvedParam>, Diagnostic> {
    if has_instance
        || argument_count != op.arity()
        || type_arguments.len() != 1
        || !crate::hir::owned_leaf_collection::vec_operation_admitted(
            declarations,
            op,
            &type_arguments[0],
        )
    {
        return Err(plan_error(format!(
            "cleanup bounded Vec call `{expression}` has inconsistent shape"
        )));
    }
    Ok(crate::vec_ops::resolved_params_in(
        declarations,
        op,
        &type_arguments[0],
    ))
}

#[cfg(test)]
pub(super) fn type_arguments(expression: &ResolvedExpr) -> Result<&[ResolvedType], Diagnostic> {
    match &expression.kind {
        ResolvedExprKind::Invoke { .. }
        | ResolvedExprKind::Closure { .. }
        | ResolvedExprKind::NativeRustImportCall(_)
        | ResolvedExprKind::HostCommandCall(_) => Ok(&[]),
        ResolvedExprKind::LiteralFormat { .. } | ResolvedExprKind::VecFieldRead { .. } => Ok(&[]),
        ResolvedExprKind::Call { type_arguments, .. } => Ok(type_arguments),
        _ => Err(plan_error("cleanup call expression has inconsistent shape")),
    }
}

/// Whether some cleanup region already owns `storage`.
///
/// A storage belongs to the region that first introduced it. The loop-carried
/// profile assigns an enclosing scope's binding from inside a bounded `while`
/// body — `values = vec_push<T>(values, value)` — and the body is its own
/// cleanup region. Re-homing the binding slot into that inner region would
/// make the body's scope exit finalize a vector the enclosing scope still
/// owns: the next iteration would read destroyed storage, and the plan would
/// instead fail closed because one linearized body pass no longer preserves
/// owned liveness.
pub(super) fn storage_is_placed(
    regions: &[crate::cleanup_plan::CleanupRegion],
    storage: &StorageId,
) -> bool {
    regions.iter().any(|region| region.slots.contains(storage))
}
