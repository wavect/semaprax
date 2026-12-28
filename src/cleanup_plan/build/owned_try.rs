//! Exact owned `Result<Bytes, E>` postfix-`?` cleanup construction.

use super::*;

impl PlanBuilder<'_> {
    pub(super) fn finish_try_normal_path(
        &mut self,
        current: BlockId,
        state: &mut FlowState,
        residuals: &[PendingTryResidual],
        owned_result: bool,
        root: CleanupRegionId,
    ) -> Result<BlockId, Diagnostic> {
        if owned_result {
            self.merge_owned_try_residual_states(state, residuals)?;
        } else {
            self.check_copy_try_exits(residuals)?;
            if !state.live_order.is_empty() || !state.conditional_variants.is_empty() {
                return Err(plan_error(
                    "postfix `?` reached the function result with live owners",
                ));
            }
            self.push_transition(
                current,
                CleanupTransition::StageCopyResult {
                    source: StagedCopyResultSource::Body {
                        expression: self.function.body.id.clone(),
                        instance: self.function.return_type.clone(),
                    },
                },
            );
        }
        let epilogue = self.new_block(root)?;
        let normal_edge = self.new_edge(current, epilogue, EdgeCondition::Always)?;
        self.terminate(current, CleanupTerminator::Goto(normal_edge))?;
        Ok(epilogue)
    }

    /// The early exits of a Copy `?` and the normal end share one epilogue.
    /// Owned locals live on the normal path only, so they settle there, as those
    /// of any inner block do. `ensures` cannot name a local, and the result is a
    /// copy, so nothing later reads them.
    pub(super) fn settles_before_ensures(&self) -> Result<bool, Diagnostic> {
        if self.function.cleanup.slots.is_empty() || self.result_needs_drop()? {
            return Ok(false);
        }
        let mut pending = vec![&self.function.body];
        while let Some(expression) = pending.pop() {
            if matches!(
                expression.kind,
                ResolvedExprKind::Try { .. } | ResolvedExprKind::TryOption { .. }
            ) {
                return Ok(true);
            }
            crate::hir::push_resolved_expression_children_in_authored_order(
                expression,
                &mut pending,
            );
        }
        Ok(false)
    }

    /// A Copy residual leaves without finalizers, so nothing may be live where
    /// it starts. Values that begin to live after it are not its concern: their
    /// slots exist, and are dead on this path. The native cleanup of declared
    /// resources has no early exit of this kind.
    fn check_copy_try_exits(&self, residuals: &[PendingTryResidual]) -> Result<(), Diagnostic> {
        let mut resource = false;
        for slot in &self.slots {
            let facts = self.program.declarations.type_facts(&slot.ty);
            resource |= facts.is_none_or(|facts| facts.contains_resource);
        }
        for residual in residuals {
            let state = &residual.state;
            let message = if !state.live_order.is_empty()
                || !state.conditional_variants.is_empty()
                || !state.renewals.is_empty()
            {
                "`?` with a live owned value is not supported yet"
            } else if resource {
                "`?` in a function that holds a resource is not supported yet"
            } else {
                continue;
            };
            let source = self
                .blocks
                .get(residual.block.0 as usize)
                .and_then(|block| block.transitions.last());
            let Some(CleanupTransition::StageCopyResult {
                source:
                    StagedCopyResultSource::TryResidual { expression, .. }
                    | StagedCopyResultSource::TryOptionNone { expression, .. },
            }) = source
            else {
                return Err(plan_error("Copy postfix `?` residual lacks its stage"));
            };
            let mut pending = vec![&self.function.body];
            while let Some(candidate) = pending.pop() {
                if candidate.id == *expression {
                    let help = "bind the `?` result before the owned value is created";
                    return Err(
                        Diagnostic::error("SPX-T218", message, candidate.span).with_help(help)
                    );
                }
                crate::hir::push_resolved_expression_children_in_authored_order(
                    candidate,
                    &mut pending,
                );
            }
            return Err(plan_error("Copy postfix `?` residual names no expression"));
        }
        Ok(())
    }

    pub(super) fn merge_owned_try_residual_states(
        &self,
        state: &mut FlowState,
        residuals: &[PendingTryResidual],
    ) -> Result<(), Diagnostic> {
        if state.conditional_variants.len() != 1
            || state.conditional_variants[0].root
                != CleanupPlace::whole(StorageId::ProvisionalResult)
        {
            return Err(plan_error(
                "owned postfix `?` normal path lacks the exact provisional result",
            ));
        }
        for residual in residuals {
            if !residual.state.live_order.is_empty()
                || residual.state.conditional_variants.len() != 1
                || residual.state.conditional_variants[0].root
                    != CleanupPlace::whole(StorageId::ProvisionalResult)
            {
                return Err(plan_error(
                    "owned postfix `?` residual retains unrelated live owners",
                ));
            }
            *state = self.merge_states(state, &residual.state)?;
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn finish_owned_try(
        &mut self,
        expression: &ResolvedExpr,
        operand: &ResolvedExpr,
        result: &DeclarationId,
        ok_case: &DeclarationId,
        ok_field: &DeclarationId,
        err_case: &DeclarationId,
        err_field: &DeclarationId,
        residual_type: &ResolvedType,
        evaluated: EvalResult,
        region: CleanupRegionId,
    ) -> Result<EvalResult, Diagnostic> {
        schema::promote_v6(&mut self.schema);
        let source = evaluated.owned_source.ok_or_else(|| {
            plan_error("owned postfix `?` operand has no conditional cleanup source")
        })?;
        let success = self.new_block(region)?;
        let residual = self.new_block(region)?;
        let success_edge = self.new_edge(
            evaluated.block,
            success,
            EdgeCondition::VariantCase {
                scrutinee: operand.id.clone(),
                case: ok_case.clone(),
                matches: true,
            },
        )?;
        let residual_edge = self.new_edge(
            evaluated.block,
            residual,
            EdgeCondition::VariantCase {
                scrutinee: operand.id.clone(),
                case: ok_case.clone(),
                matches: false,
            },
        )?;
        self.terminate(
            evaluated.block,
            CleanupTerminator::Branch(vec![success_edge, residual_edge]),
        )?;

        let mut success_state = evaluated.state.clone();
        self.authenticate_variant_case(
            success,
            expression.id.clone(),
            &source,
            result,
            ok_case,
            &mut success_state,
        )?;
        let success_destination = if self.needs_drop(&expression.ty)? {
            let destination = self
                .expression_slot(expression, region)?
                .ok_or_else(|| plan_error("owned postfix `?` has no success cleanup slot"))?;
            self.transfer(
                success,
                expression.id.clone(),
                source
                    .projected(ok_case.clone())
                    .projected(ok_field.clone()),
                destination.clone(),
                &mut success_state,
                false,
            )?;
            Some(destination)
        } else {
            None
        };

        let mut residual_state = evaluated.state;
        let provisional = CleanupPlace::whole(StorageId::ProvisionalResult);
        if operand.ty == *residual_type {
            self.transfer(
                residual,
                expression.id.clone(),
                source,
                provisional,
                &mut residual_state,
                true,
            )?;
        } else {
            self.authenticate_variant_case(
                residual,
                expression.id.clone(),
                &source,
                result,
                err_case,
                &mut residual_state,
            )?;
            self.transfer(
                residual,
                expression.id.clone(),
                source
                    .projected(err_case.clone())
                    .projected(err_field.clone()),
                provisional
                    .projected(err_case.clone())
                    .projected(err_field.clone()),
                &mut residual_state,
                false,
            )?;
            self.seal_constructed_variant(&provisional, result, err_case, &mut residual_state)?;
        }
        self.pending_try_residuals.push(PendingTryResidual {
            block: residual,
            state: residual_state,
            region,
        });
        Ok(EvalResult {
            block: success,
            state: success_state,
            owned_source: success_destination,
        })
    }
}

impl PlanBuilder<'_> {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn check_try_metadata(
        &self,
        expression: &ResolvedExpr,
        operand: &ResolvedExpr,
        result: &DeclarationId,
        ok_case: &DeclarationId,
        ok_field: &DeclarationId,
        err_case: &DeclarationId,
        err_field: &DeclarationId,
        residual_type: &ResolvedType,
    ) -> Result<(), Diagnostic> {
        if result.as_str() != prelude::RESULT_ID
            || ok_case.as_str() != prelude::RESULT_OK_ID
            || ok_field.as_str() != prelude::RESULT_OK_VALUE_ID
            || err_case.as_str() != prelude::RESULT_ERR_ID
            || err_field.as_str() != prelude::RESULT_ERR_ERROR_ID
        {
            return Err(plan_error(
                "postfix `?` does not authenticate the ordinary Result prelude",
            ));
        }
        for id in [result, ok_case, ok_field, err_case, err_field] {
            let declaration = self
                .program
                .declarations
                .declaration(id)
                .ok_or_else(|| plan_error(format!("postfix `?` references unknown `{id}`")))?;
            if declaration.identity_origin != IdentityOrigin::CompilerOwned {
                return Err(plan_error(format!(
                    "postfix `?` reference `{id}` is not compiler-owned"
                )));
            }
        }
        let source_arguments = result_arguments(&operand.ty, result)?;
        let target_arguments = result_arguments(residual_type, result)?;
        let exact_owned =
            crate::hir::admitted_owned_byte_prelude_instance(result, source_arguments)
                && crate::hir::admitted_owned_byte_prelude_instance(result, target_arguments)
                && source_arguments.get(1) == target_arguments.get(1)
                && (source_arguments == target_arguments
                    || matches!(
                        source_arguments.get(1),
                        Some(ResolvedType::Bytes | ResolvedType::String)
                    ));
        if source_arguments.len() != 2
            || target_arguments.len() != 2
            || (!exact_owned
                && source_arguments
                    .iter()
                    .chain(target_arguments.iter())
                    .any(|argument| !crate::hir::is_scalar_resolved_type(argument)))
            || expression.ty != source_arguments[0]
            || source_arguments[1] != target_arguments[1]
            || residual_type != &self.function.return_type
        {
            return Err(plan_error(
                "postfix `?` has inconsistent source, value, residual, or function types",
            )
            .with_help(super::TRY_SHAPE_HELP));
        }
        for ty in [&operand.ty, residual_type] {
            let facts = self
                .program
                .declarations
                .type_facts(ty)
                .ok_or_else(|| plan_error("postfix `?` Result instance has no type facts"))?;
            let valid = if exact_owned {
                !facts.copy && facts.sized && !facts.contains_resource && facts.needs_drop
            } else {
                facts.copy && facts.sized && !facts.contains_resource && !facts.needs_drop
            };
            if !valid {
                return Err(plan_error(
                    "postfix `?` reached cleanup planning outside its exact Result slice",
                ));
            }
        }
        Ok(())
    }
}

impl PlanBuilder<'_> {
    /// A postfix residual remains reachable even when the success arm ends in
    /// an explicit Return. Keep its existing ordinary epilogue; never discard
    /// it merely because the source body has no normal value tail.
    pub(super) fn finish_terminal_try_paths(&mut self) -> Result<(), Diagnostic> {
        if self.pending_try_residuals.is_empty() {
            return Ok(());
        }
        if self.lexical.is_none() {
            return Err(plan_error(
                "terminal postfix residual outside lexical profile",
            ));
        }
        let residuals = std::mem::take(&mut self.pending_try_residuals);
        let owned = self.result_needs_drop()?;
        let mut state = residuals[0].state.clone();
        if owned {
            self.merge_owned_try_residual_states(&mut state, &residuals[1..])?;
        } else {
            self.check_copy_try_exits(&residuals)?;
        }
        let root = CleanupRegionId(0);
        let epilogue = self.new_block(root)?;
        for residual in residuals {
            let edge = self.new_edge(residual.block, epilogue, EdgeCondition::Always)?;
            let leaves_regions: Vec<_> = self
                .region_chain(residual.region)
                .into_iter()
                .take_while(|region| *region != root)
                .collect();
            if leaves_regions.is_empty() {
                self.terminate(residual.block, CleanupTerminator::Goto(edge))?;
            } else {
                self.emit_exit(
                    residual.block,
                    leaves_regions,
                    Vec::new(),
                    ExitContinuation::Continue(edge),
                )?;
            }
        }
        let mut current = epilogue;
        for (ordinal, contract) in self.function.ensures.iter().enumerate() {
            (current, state) = self.lower_contract_expression(
                contract,
                current,
                state,
                root,
                ContractPhase::Ensures,
                ordinal,
            )?;
        }
        if !self.pending_try_residuals.is_empty() {
            return Err(plan_error("postfix `?` is invalid in a postcondition"));
        }
        let result = if owned {
            CleanupResultSource::Owned {
                storage: CleanupPlace::whole(StorageId::ProvisionalResult),
            }
        } else {
            CleanupResultSource::Scalar {
                expression: self.function.body.id.clone(),
            }
        };
        self.finish_success(current, state, root, result)
    }
}
