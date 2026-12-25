//! Exact context-selected terminal cleanup before the common ABI publication.
//! Lexical control selects by context; an admitted nonlexical byte plan
//! selects by its authenticated status-source and root-success links.
use super::*;
use crate::cleanup_plan::{
    ExitContinuation, ExitTarget, RefusalOrders, StatusLane, StatusSourceId,
};
use std::rc::Rc;
impl<O: COutput> CEmitter<'_, O> {
    /// Every terminal route performs its exact vector before the epilogue.
    pub(super) fn exact_terminal_routes(&self) -> bool {
        self.function.cleanup_plan.lexical_control.is_some() || self.nonlexical_routes()
    }
    fn nonlexical_routes(&self) -> bool {
        self.function.cleanup_plan.lexical_control.is_none()
            && self
                .bytes_plan
                .is_some_and(|plan| plan.nonlexical_terminal_routes())
    }
}
impl<'a, O: COutput> CEmitter<'a, O> {
    fn canonical_terminal_code(&self, exit: &ExitTarget) -> Result<String, Diagnostic> {
        let mut cleanup = match self.bytes_plan {
            Some(plan) => plan.exit_finalizers(exit, true)?,
            None if exit.finalize_in_order.is_empty() => String::new(),
            None => {
                return Err(backend_error(
                    "native terminal route lacks physical cleanup slots",
                ))
            }
        };
        cleanup.push_str("spx_canonical_cleanup_done = true;\ngoto spx_epilogue;\n");
        Ok(cleanup)
    }
    fn emit_canonical_terminal(&mut self, exit: &ExitTarget) -> Result<(), Diagnostic> {
        for line in self.canonical_terminal_code(exit)?.lines() {
            self.line(line);
        }
        Ok(())
    }
    pub(super) fn emit_failure_at(
        &mut self,
        site: &ExpressionId,
        lane: StatusLane,
    ) -> Result<(), Diagnostic> {
        for line in self.failure_jump_at(site, lane)?.lines() {
            self.line(line);
        }
        Ok(())
    }
    pub(super) fn failure_jump_at(
        &self,
        site: &ExpressionId,
        lane: StatusLane,
    ) -> Result<String, Diagnostic> {
        if self.nonlexical_routes() {
            let source = StatusSourceId {
                expression: site.clone(),
                lane,
            };
            let exit = native_bytes::nonlexical_failure_exit(&self.function.cleanup_plan, &source)
                .map_err(|reason| {
                    backend_error(format!("native nonlexical failure route refuses: {reason}"))
                })?;
            return self.canonical_terminal_code(exit);
        }
        if self.function.cleanup_plan.lexical_control.is_none() {
            return Ok("goto spx_epilogue;".to_owned());
        }
        let function = self.function;
        let plan = &function.cleanup_plan;
        let source = StatusSourceId {
            expression: site.clone(),
            lane,
        };
        let mut matches = plan.exits.iter().filter(|exit| {
            matches!(&exit.continuation, ExitContinuation::ReturnFailure { source: selected } if selected == &source)
                && plan.lexical_block_in_context(self.cleanup_resume, exit.from)
        });
        let exit = matches
            .next()
            .ok_or_else(|| backend_error("native failure has no exact context-selected exit"))?;
        if matches.next().is_some() {
            return Err(backend_error(
                "native failure exit is ambiguous in selected context",
            ));
        }
        self.canonical_terminal_code(exit)
    }
    pub(super) fn emit_operation_failure_check(&mut self) -> Result<(), Diagnostic> {
        if !self.exact_terminal_routes() {
            self.line("if (spx_status != SPX_STATUS_SUCCESS) goto spx_epilogue;");
            return Ok(());
        }
        let site = self
            .active_expression
            .clone()
            .ok_or_else(|| backend_error("native operation failure lacks expression anchor"))?;
        self.emit_operation_failure_check_at(&site)
    }
    pub(super) fn emit_operation_failure_check_at(
        &mut self,
        site: &ExpressionId,
    ) -> Result<(), Diagnostic> {
        if !self.exact_terminal_routes() {
            self.line("if (spx_status != SPX_STATUS_SUCCESS) goto spx_epilogue;");
            return Ok(());
        }
        self.line("if (spx_status != SPX_STATUS_SUCCESS) {");
        self.indent += 1;
        self.emit_failure_at(site, StatusLane::OperationFailure)?;
        self.indent -= 1;
        self.line("}");
        Ok(())
    }
    /// Leave the function when the host or a budget refused the active
    /// operation. An operation that can fail in the language has its own exit
    /// in the plan, which is taken. For all others the plan holds none, and
    /// they share one.
    pub(super) fn emit_refusal_check(&mut self) -> Result<(), Diagnostic> {
        let plan = &self.function.cleanup_plan;
        let planned = (self.active_expression.as_ref())
            .and_then(|site| plan.operation_failure_exit(site, self.cleanup_resume));
        if planned.is_some() {
            return self.emit_operation_failure_check();
        }
        let leave = self.unplanned_leave("spx_unplanned_exit")?;
        let shared = self.refusal_orders()?.shared().is_some();
        self.unplanned_exit_used |= shared;
        self.line(&format!("if (spx_status != SPX_STATUS_SUCCESS) {leave}"));
        Ok(())
    }
    pub(super) fn refusal_orders(&mut self) -> Result<Rc<RefusalOrders>, Diagnostic> {
        if self.refusal_orders.is_none() {
            let orders = RefusalOrders::of(self.program, self.function)?;
            self.refusal_orders = Some(Rc::new(orders));
        }
        (self.refusal_orders.clone())
            .ok_or_else(|| backend_error("refused operation has no release order"))
    }
    /// The statement that leaves from the active operation, for which the plan
    /// has no exit: a jump to `label`, or the operation's own releases if its
    /// function has no common order.
    pub(super) fn unplanned_leave(&mut self, label: &str) -> Result<String, Diagnostic> {
        let function = self.function;
        let plan = &function.cleanup_plan;
        if self.exact_terminal_routes()
            && self.bytes_plan.is_none()
            && (plan.exits.iter()).any(|exit| !exit.finalize_in_order.is_empty())
        {
            return Err(backend_error(
                "native terminal route lacks physical cleanup slots",
            ));
        }
        let orders = self.refusal_orders()?;
        let site = self.active_expression.as_ref();
        if site.is_some_and(|site| orders.shares(site)) {
            return Ok(format!("goto {label};"));
        }
        let order = site
            .and_then(|site| orders.at(plan, site, self.cleanup_resume))
            .ok_or_else(|| backend_error("refused operation has no release order in the plan"))?;
        let release = self.unplanned_release(order)?.replace('\n', " ");
        Ok(format!("{{ {release} }}"))
    }
    /// Release in `order`, then go to the epilogue.
    fn unplanned_release(
        &self,
        order: Vec<crate::cleanup_plan::FinalizeAction>,
    ) -> Result<String, Diagnostic> {
        let exact = self.exact_terminal_routes();
        let mut release = match self.bytes_plan {
            Some(bytes) => bytes.unplanned_finalizers(order, !exact)?,
            None => String::new(),
        };
        if exact {
            release.push_str("spx_canonical_cleanup_done = true;\n");
        }
        release.push_str("goto spx_epilogue;");
        Ok(release)
    }
    /// Emit the exits that only a jump reaches, after the last statement.
    pub(super) fn emit_unplanned_exits(&mut self) -> Result<(), Diagnostic> {
        if !self.unplanned_exit_used && !self.text_memory_used {
            return Ok(());
        }
        let orders = self.refusal_orders()?;
        let order = (orders.shared())
            .ok_or_else(|| backend_error("shared exit has no release order in the plan"))?;
        let release = self.unplanned_release(order.to_vec())?;
        self.line("goto spx_epilogue;");
        self.emit_text_memory_status();
        if self.unplanned_exit_used {
            self.label("spx_unplanned_exit");
        }
        for line in release.lines() {
            self.line(line.trim_start());
        }
        Ok(())
    }
    pub(super) fn emit_success_terminal(&mut self) -> Result<(), Diagnostic> {
        let function = self.function;
        let plan = &function.cleanup_plan;
        if self.nonlexical_routes() {
            let exit = native_bytes::nonlexical_success_exit(plan).map_err(|reason| {
                backend_error(format!("native nonlexical success route refuses: {reason}"))
            })?;
            return self.emit_canonical_terminal(exit);
        }
        let Some(control) = plan.lexical_control.as_deref() else {
            self.line("goto spx_epilogue;");
            return Ok(());
        };
        let mut matches = control
            .function_success_exits
            .iter()
            .filter_map(|id| plan.exits.get(id.0 as usize).filter(|exit| exit.id == *id))
            .filter(|exit| plan.lexical_block_in_context(self.cleanup_resume, exit.from));
        let exit = matches
            .next()
            .ok_or_else(|| backend_error("native success has no exact root commit exit"))?;
        if matches.next().is_some()
            || !matches!(
                exit.continuation,
                ExitContinuation::CommitResult { .. } | ExitContinuation::ReturnUnit
            )
        {
            return Err(backend_error(
                "native root success exit is ambiguous or not a commit",
            ));
        }
        self.emit_canonical_terminal(exit)
    }
    pub(super) fn emit_postconditions(&mut self) -> Result<(), Diagnostic> {
        let function = self.function;
        let labels = self.contract_labels;
        for contract in &function.ensures {
            let condition = self.emit_expr(contract)?;
            self.require_type(&condition.ty, &ResolvedType::Bool, "postcondition")?;
            self.line(&format!("if (!({})) {{", condition.code));
            self.indent += 1;
            emit_contract_status(
                self,
                function,
                "SPX_STATUS_CONTRACT_ENSURES_FALSE",
                "ensures",
                contract_label(contract, labels),
            );
            self.emit_failure_at(&contract.id, StatusLane::ContractFalse)?;
            self.indent -= 1;
            self.line("}");
            self.emit_lexical_contract_success(contract)?;
        }
        self.emit_success_terminal()
    }
}

impl<O: COutput> CEmitter<'_, O> {
    pub(super) fn operation_failure_jump(&self) -> Result<String, Diagnostic> {
        if !self.exact_terminal_routes() {
            return Ok("goto spx_epilogue;".to_owned());
        }
        let site = self
            .active_expression
            .as_ref()
            .ok_or_else(|| backend_error("native operation failure lacks expression anchor"))?;
        self.failure_jump_at(site, StatusLane::OperationFailure)
    }
}

impl<O: COutput> CEmitter<'_, O> {
    pub(super) fn emit_execution_boundary_failure(
        &mut self,
        kind: crate::cleanup_plan::ExecutionBoundaryKind,
        site: &ExpressionId,
    ) -> Result<(), Diagnostic> {
        if self.nonlexical_routes() {
            // No boundary certificate exists without lexical control. Entry
            // refusal is admitted only without entry owners, so the guarded
            // common epilogue performs nothing and traps on any live slot.
            if kind != crate::cleanup_plan::ExecutionBoundaryKind::FunctionEntry {
                return Err(Diagnostic::io(
                    "SPX-B104",
                    "native nonlexical terminal routing refuses a metered loop iteration without an iteration certificate",
                ));
            }
            self.line("goto spx_epilogue;");
            return Ok(());
        }
        if self.function.cleanup_plan.lexical_control.is_none() {
            self.line("goto spx_epilogue;");
            return Ok(());
        }
        let boundary = self
            .function
            .cleanup_plan
            .execution_boundary(kind, site, self.cleanup_resume)
            .ok_or_else(|| backend_error("native execution guard has no exact cleanup boundary"))?;
        let cleanup = match self.bytes_plan {
            Some(plan) => plan.finalizers_in_order(&boundary.finalize_in_order, true)?,
            None if boundary.finalize_in_order.is_empty() => String::new(),
            None => {
                return Err(backend_error(
                    "native execution guard lacks physical cleanup slots",
                ))
            }
        };
        for line in cleanup.lines() {
            self.line(line);
        }
        self.line("spx_canonical_cleanup_done = true;");
        self.line("goto spx_epilogue;");
        Ok(())
    }
}
