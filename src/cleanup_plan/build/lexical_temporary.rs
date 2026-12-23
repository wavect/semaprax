//! Completed temporaries may settle at a statement-shaped exit: String clones,
//! and results that an operation computed, such as a compared concatenation.
//! This never grants an exit across expression evaluation: independent source/HIR
//! contour validation must first reject initializer, argument and return-operand
//! crossings. The builder reaches this predicate only after ordinary evaluation.
use super::*;
impl PlanBuilder<'_> {
    pub(super) fn completed_lexical_storage(
        &self,
        storage: &StorageId,
    ) -> Result<bool, Diagnostic> {
        let StorageId::Temporary(expression) = storage else {
            return Ok(matches!(storage, StorageId::Value(_)));
        };
        let Some(slot) = self
            .storage_to_slot
            .get(storage)
            .and_then(|id| self.slots.get(id.0 as usize))
        else {
            return Ok(false);
        };
        if slot.storage != *storage {
            return Ok(false);
        }
        // Re-resolve the exact current body expression; inventory metadata or a
        // temporary-shaped ID alone cannot authorize a physical String drop.
        let expression = lexical_control::expression_at(&self.function.body, expression)?;
        if slot.ty != expression.ty {
            return Ok(false);
        }
        Ok(self.owns_string_clone(expression)
            || owns_result(expression) && !self.reads_view(expression))
    }
    pub(super) fn require_completed_lexical_finalizers(
        &self,
        actions: &[FinalizeAction],
    ) -> Result<(), Diagnostic> {
        for action in actions {
            if !self.completed_lexical_storage(&action.source.storage)? {
                return Err(plan_error("lexical success contour contains live unstaged temporary or call argument storage"));
            }
        }
        Ok(())
    }
}
/// An operation that produced a new owner in its own temporary, of any type. It
/// is live only after the whole operation completed, because the operands and
/// branches inside it have settled or transferred their own storage by then. A
/// place or a scalar literal never creates one, whatever its slot claims.
fn owns_result(expression: &ResolvedExpr) -> bool {
    expression.ownership == OwnershipMode::Own
        && matches!(
            expression.kind,
            ResolvedExprKind::Call { .. }
                | ResolvedExprKind::Invoke { .. }
                | ResolvedExprKind::LiteralFormat { .. }
                | ResolvedExprKind::HostCommandCall(_)
                | ResolvedExprKind::NativeRustImportCall(_)
                | ResolvedExprKind::String(_)
                | ResolvedExprKind::ConstructRecord { .. }
                | ResolvedExprKind::ConstructVariant { .. }
                | ResolvedExprKind::UpdateRecord { .. }
                | ResolvedExprKind::VecConstructor { .. }
                | ResolvedExprKind::Block { .. }
                | ResolvedExprKind::If { .. }
                | ResolvedExprKind::Match { .. }
                | ResolvedExprKind::Try { .. }
                | ResolvedExprKind::TryOption { .. }
        )
}
#[cfg(test)]
mod tests;
