use super::*;

impl PlanBuilder<'_> {
    pub(super) fn finish_call(
        &mut self,
        expression: &ResolvedExpr,
        callee: &DeclarationId,
        flow: EvalResult,
        mut commits: Vec<CallArgumentTransfer>,
        active_region: CleanupRegionId,
    ) -> Result<EvalResult, Diagnostic> {
        self.note_refusal_state(&expression.id, flow.block, &flow.state);
        let (block, mut state) =
            self.admit_owners(expression, callee, flow.block, flow.state, active_region)?;
        let (vec_op, defer_commit) = super::super::deferred_commit::call_behavior(expression);
        let deferred = if defer_commit {
            Some(commits)
        } else {
            // Staging may reserve for parameters that never transfer an owner.
            // Keep the compact capacity previously supplied by cloning the vector.
            commits.shrink_to_fit();
            self.commit_arguments(expression, block, &mut state, commits)?;
            None
        };
        if super::super::deferred_commit::is_total_byte_operation(callee)
            || super::super::deferred_commit::is_total_str_len_bytes(callee)
            || crate::string_ops::take::operand(expression).is_some()
            || crate::host_io_ops::by_id(callee.as_str()).is_some()
            || super::super::deferred_commit::is_infallible_vec_operation(vec_op)
            || super::super::deferred_commit::is_infallible_box_operation(callee)
            || callee.as_str() == crate::stdin_stream_ops::EOF_ID
        {
            let (block, mut state) =
                self.split_allocation(expression, block, state, active_region)?;
            let destination = self.expression_slot(expression, active_region)?;
            if let Some(destination) = destination.clone() {
                self.initialize_owned_result(block, expression, destination, &mut state)?;
            }
            return Ok(EvalResult {
                block,
                state,
                owned_source: destination,
            });
        }
        let (success, success_state) = self.split_call_status(
            expression,
            callee.clone(),
            StatusLane::OperationFailure,
            block,
            state,
            active_region,
        )?;
        let (success, mut success_state) =
            self.split_allocation(expression, success, success_state, active_region)?;
        if let Some(commits) = deferred {
            self.commit_arguments(expression, success, &mut success_state, commits)?;
        }
        let destination = self.call_result_slot(expression, active_region)?;
        if let Some(destination) = destination.clone() {
            self.initialize_owned_result(success, expression, destination, &mut success_state)?;
        }
        Ok(EvalResult {
            block: success,
            state: success_state,
            owned_source: destination,
        })
    }

    /// Move the staged transfers into the plan at the caller's chosen commit boundary.
    fn commit_arguments(
        &mut self,
        expression: &ResolvedExpr,
        block: BlockId,
        state: &mut FlowState,
        arguments: Vec<CallArgumentTransfer>,
    ) -> Result<(), Diagnostic> {
        for argument in &arguments {
            self.consume_place(&argument.source, state, &expression.id)?;
        }
        self.push_transition(
            block,
            CleanupTransition::CallCommit {
                call: expression.id.clone(),
                arguments,
            },
        );
        Ok(())
    }

    pub(super) fn split_call_status(
        &mut self,
        expression: &ResolvedExpr,
        callee: DeclarationId,
        lane: StatusLane,
        block: BlockId,
        state: FlowState,
        region: CleanupRegionId,
    ) -> Result<(BlockId, FlowState), Diagnostic> {
        let source = StatusSourceId {
            expression: expression.id.clone(),
            lane,
        };
        self.add_status_source(source.clone(), StatusProducer::PropagatedCall { callee })?;
        self.split_status(block, state, region, source)
    }

    pub(super) fn admit_owners(
        &mut self,
        expression: &ResolvedExpr,
        callee: &DeclarationId,
        block: BlockId,
        state: FlowState,
        region: CleanupRegionId,
    ) -> Result<(BlockId, FlowState), Diagnostic> {
        if !super::super::owner_admission::required(self.program, expression) {
            return Ok((block, state));
        }
        self.split_call_status(
            expression,
            callee.clone(),
            StatusLane::OwnerAdmission,
            block,
            state,
            region,
        )
    }

    pub(super) fn finish_host_command(
        &mut self,
        expression: &ResolvedExpr,
        operation: crate::hir::ResolvedHostCommandOperation,
        flow: EvalResult,
        active_region: CleanupRegionId,
    ) -> Result<EvalResult, Diagnostic> {
        self.note_refusal_state(&expression.id, flow.block, &flow.state);
        self.push_transition(
            flow.block,
            CleanupTransition::CallCommit {
                call: expression.id.clone(),
                arguments: Vec::new(),
            },
        );
        let state = flow.state;
        let (block, mut state) = if crate::command_io_ops::failure(operation)
            == crate::command_io_ops::CommandIoFailure::Status
        {
            self.split_call_status(
                expression,
                DeclarationId::compiler(crate::hir::CompilerDeclaration::Command(operation)),
                StatusLane::OperationFailure,
                flow.block,
                state,
                active_region,
            )?
        } else {
            (flow.block, state)
        };
        let destination = self.expression_slot(expression, active_region)?;
        if let Some(destination) = destination.clone() {
            self.initialize(block, expression.id.clone(), destination, &mut state)?;
        }
        Ok(EvalResult {
            block,
            state,
            owned_source: destination,
        })
    }
}

/// Authenticate the sole owned host-call profile before ordinary call staging.
/// The availability/loan proof remains the independent HIR validator's job.
pub(super) fn stream_next_signature(
    expression: &ResolvedExpr,
) -> Result<(&'static DeclarationId, Vec<crate::hir::ResolvedParam>), Diagnostic> {
    let ResolvedExprKind::HostCommandCall(call) = &expression.kind else {
        return Err(plan_error("streaming advancement has no host-call shape"));
    };
    if call.operation != crate::hir::ResolvedHostCommandOperation::StdinStreamNext
        || call.expression != expression.id
        || expression.ownership != OwnershipMode::Own
        || !crate::stdin_stream_ops::is_reader(&expression.ty)
        || !matches!(call.args.as_slice(), [argument] if argument.ownership == OwnershipMode::Own
            && crate::stdin_stream_ops::is_reader(&argument.ty)
            && matches!(&argument.kind, ResolvedExprKind::Place(place) if place.projections.is_empty()))
    {
        return Err(plan_error(
            "streaming advancement requires one exact owned reader",
        ));
    }
    static NEXT: std::sync::LazyLock<DeclarationId> = std::sync::LazyLock::new(|| {
        DeclarationId::compiler(crate::hir::CompilerDeclaration::Command(
            crate::hir::ResolvedHostCommandOperation::StdinStreamNext,
        ))
    });
    Ok((
        &NEXT,
        crate::stdin_stream_ops::resolved_host_params(call.operation),
    ))
}
