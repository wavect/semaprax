//! Reuse a first-hit interval only within its owning loop invocation.
use super::{CEmitter, COutput, StringOp};
use crate::cleanup_plan::StorageId;
use crate::hir::{ExpressionId, ResolvedExpr, ResolvedExprKind, ResolvedStatement, ResolvedType};

impl<O: COutput> CEmitter<'_, O> {
    fn stable_string(&self, arg: &ResolvedExpr) -> bool {
        let ResolvedExprKind::Place(place) = &arg.kind else {
            return false;
        };
        let (Some(binding), Some(plan)) = (self.variables.get(&place.root), self.bytes_plan) else {
            return false;
        };
        // Require an in-scope, unprojected owner with its own plan storage.
        // Borrow aliases, views and iteration-local initializers do not qualify.
        place.projections.is_empty()
            && binding.ty == ResolvedType::String
            && !self.mutable_bindings.contains(&place.root)
            && plan
                .value(&StorageId::Value(place.root.clone()))
                .is_ok_and(|name| name == binding.name)
    }

    /// Bound scratch to two words per loop. Prefer the first eligible call
    /// in source order. A nested loop selects its own site and lifetime.
    pub(in crate::codegen::native_emit) fn begin_find_interval(
        &mut self,
        body: &ResolvedExpr,
    ) -> Option<(ExpressionId, String)> {
        self.bytes_plan?;
        let mut pending = vec![body];
        while let Some(expr) = pending.pop() {
            if let ResolvedExprKind::Call { callee, args, .. } = &expr.kind {
                if crate::string_ops::by_id(callee.as_str()) == Some(StringOp::Find)
                    && args.len() == 3
                    && self.stable_string(&args[0])
                    && self.stable_string(&args[1])
                {
                    let name = format!("spx_find_range_{}", self.next_local);
                    self.next_local += 1;
                    self.line(&format!(
                        "spx_find_interval_v1 __attribute__((unused)) {name} = {{0}};"
                    ));
                    return Some((expr.id.clone(), name));
                }
            }
            if let ResolvedExprKind::Block { statements, tail }
            | ResolvedExprKind::VecConstructor {
                statements, tail, ..
            } = &expr.kind
            {
                pending.push(tail);
                for statement in statements.iter().rev() {
                    if !matches!(
                        statement,
                        ResolvedStatement::While { .. } | ResolvedStatement::LexicalWhile { .. }
                    ) {
                        pending.extend(statement.child(0));
                    }
                }
            } else {
                let base = pending.len();
                pending.extend(super::super::function_value::resolved_expr_children(expr));
                pending[base..].reverse();
            }
        }
        None
    }
}
