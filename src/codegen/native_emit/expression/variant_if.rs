use super::super::{is_native_owned_vec_type, map_collections};
use super::*;

impl<'a, O: COutput> CEmitter<'a, O> {
    pub(super) fn emit_if_expr(&mut self, expr: &ResolvedExpr) -> Result<CValue, Diagnostic> {
        struct Continuation<'a> {
            expr: &'a ResolvedExpr,
            then_branch: &'a ResolvedExpr,
            else_branch: &'a ResolvedExpr,
            temporary: String,
        }

        let mut continuations = Vec::new();
        let mut current = expr;
        let mut value = loop {
            let ResolvedExprKind::If {
                condition,
                then_branch,
                else_branch,
            } = &current.kind
            else {
                unreachable!("non-If expression reached emit_if_expr")
            };
            let map_place = map_collections::same_i64_lookup(condition, then_branch)
                .then_some(self.next_local);
            let condition = self.emit_with_map_place(condition, map_place)?;
            self.require_type(&condition.ty, &ResolvedType::Bool, "if condition")?;
            let temporary = if current.ty == ResolvedType::Never {
                String::new()
            } else if self.selects_borrowed_owner(current) {
                self.borrowed_owner_temporary(&current.ty)?
            } else if self.plan_owned_leaf_result(&current.ty) {
                self.bytes_plan
                    .ok_or_else(|| backend_error("owned Bytes if has no cleanup plan"))?
                    .value(&crate::cleanup_plan::StorageId::Temporary(
                        current.id.clone(),
                    ))?
                    .to_owned()
            } else {
                self.temporary(&current.ty)?
            };
            self.line(&format!("if ({}) {{", condition.code));
            self.indent += 1;
            continuations.push(Continuation {
                expr: current,
                then_branch,
                else_branch,
                temporary,
            });
            if matches!(then_branch.kind, ResolvedExprKind::If { .. }) {
                current = then_branch;
            } else {
                break self.emit_with_map_place(then_branch, map_place)?;
            }
        };

        while let Some(continuation) = continuations.pop() {
            self.require_flow_type(&value.ty, &continuation.expr.ty, "then branch")?;
            self.assign_branch_result(
                continuation.expr,
                continuation.then_branch,
                &continuation.temporary,
                &value,
            )?;
            self.indent -= 1;
            self.line("} else {");
            self.indent += 1;
            let else_value = self.emit_expr(continuation.else_branch)?;
            self.require_flow_type(&else_value.ty, &continuation.expr.ty, "else branch")?;
            self.assign_branch_result(
                continuation.expr,
                continuation.else_branch,
                &continuation.temporary,
                &else_value,
            )?;
            self.indent -= 1;
            self.line("}");
            if continuation.expr.ty != ResolvedType::Never {
                self.finish_variant_join(continuation.expr, &continuation.temporary)?;
            }
            value = CValue {
                code: continuation.temporary,
                ty: continuation.expr.ty.clone(),
            };
        }
        Ok(value)
    }

    /// Direct Vec, Map and Set carriers use the same canonical branch
    /// handoff as Bytes. A pointer assignment alone leaves the selected
    /// arm live and the join slot uninitialized.
    /// Owned strings use it whenever the function has a cleanup plan; the
    /// legacy standalone String runtime retains its existing fallback.
    fn plan_owned_leaf_result(&self, ty: &ResolvedType) -> bool {
        matches!(ty, ResolvedType::Bytes)
            || is_native_owned_vec_type(self.program, ty)
            || crate::map_ops::is_collection(ty)
            || crate::cleanup::is_owned_bounded_box_type(ty)
            || crate::iterator_ops::is_iter(ty)
            || (matches!(ty, ResolvedType::String) && self.bytes_plan.is_some())
    }

    /// `if first { a } else { b }` over borrowed vectors, maps, bytes or
    /// texts selects one of two owners that live elsewhere. The result names
    /// the selected carrier; it has no plan slot and nothing to settle.
    pub(super) fn selects_borrowed_owner(&self, expr: &ResolvedExpr) -> bool {
        expr.ownership == hir::OwnershipMode::Borrow && is_direct_plan_owned(self.program, &expr.ty)
    }

    fn borrowed_owner_temporary(&mut self, ty: &ResolvedType) -> Result<String, Diagnostic> {
        let name = format!("spx_internal_{}", self.next_local);
        self.next_local += 1;
        self.line(&format!(
            "{} {name} = {{0}};",
            c_value_type(self.program, self.resource_abi, ty)?,
        ));
        Ok(name)
    }

    fn assign_branch_result(
        &mut self,
        expr: &ResolvedExpr,
        branch: &ResolvedExpr,
        temporary: &str,
        value: &CValue,
    ) -> Result<(), Diagnostic> {
        if value.ty == ResolvedType::Never {
            return Ok(());
        }
        if self.selects_borrowed_owner(expr) {
            self.line(&format!("{temporary} = {};", value.code));
            return Ok(());
        }
        if self.plan_owned_leaf_result(&expr.ty) {
            let plan = self
                .bytes_plan
                .ok_or_else(|| backend_error("owned Bytes if has no cleanup plan"))?;
            let transitions = plan.transfer_branch_at(
                &expr.id,
                &value.code,
                &crate::cleanup_plan::CleanupPlace {
                    storage: crate::cleanup_plan::StorageId::Temporary(expr.id.clone()),
                    projections: Vec::new(),
                },
            )?;
            for line in transitions.lines() {
                self.line(line);
            }
        } else if variant_declaration_id(self.program, &expr.ty)?.is_some() {
            if expr.ownership == hir::OwnershipMode::Own {
                let plan = self
                    .bytes_plan
                    .ok_or_else(|| backend_error("owning variant If has no plan"))?;
                let layout = self.variant_layout(&expr.ty)?;
                let transitions =
                    plan.apply_variant_if_branch(&expr.id, branch, &value.code, &layout)?;
                for line in transitions.lines() {
                    self.line(line);
                }
            }
            if expr.ownership == hir::OwnershipMode::Own {
                self.copy_variant_join_carrier(temporary, &value.code, &expr.ty)?;
            } else {
                self.line(&format!("{temporary} = {};", value.code));
            }
        } else if self.record_contains_owned_bytes(&expr.ty)? {
            let transitions = self
                .bytes_plan
                .ok_or_else(|| backend_error("owned record If has no cleanup plan"))?
                .apply_record_if_branch(&expr.id, &branch.id)?;
            for line in transitions.lines() {
                self.line(line);
            }
            self.zero_owned_record_bytes(temporary, &expr.ty)?;
            self.move_owned_record_fields(temporary, &value.code, &expr.ty)?;
        } else if matches!(expr.ty, ResolvedType::String) && self.owned_strings.is_some() {
            self.string_move(temporary, &value.code);
        } else if !matches!(expr.ty, ResolvedType::ArrayU8(0)) {
            self.line(&format!("{temporary} = {};", value.code));
        }
        Ok(())
    }
}
