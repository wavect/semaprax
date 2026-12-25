//! Exact continuation after an authored owning variant Match join.
use super::*;
impl Emitter<'_> {
    pub(super) fn apply_variant_match_continuation(
        &mut self,
        expression: &ResolvedExpr,
        value: &Value,
    ) -> Result<(), Diagnostic> {
        let mut source = crate::cleanup_plan::CleanupPlace {
            storage: crate::cleanup_plan::StorageId::Temporary(expression.id.clone()),
            projections: Vec::new(),
        };
        let transitions = self.function.cleanup_plan.blocks.iter().filter(|block| self.cleanup_plan.lexical_block_in_context(self.lexical_resume, block.id)).flat_map(|block| &block.transitions)
            .filter(|transition| matches!(transition, crate::cleanup_plan::CleanupTransition::TransferVariant { at, .. } if *at == expression.id)).cloned().collect::<Vec<_>>();
        for transition in transitions {
            if let crate::cleanup_plan::CleanupTransition::TransferVariant {
                source: candidate,
                destination,
                variant,
                ..
            } = transition
            {
                if candidate != source {
                    continue;
                }
                self.apply_variant_transfer_group(
                    std::slice::from_ref(&candidate),
                    &destination,
                    &variant,
                    value,
                )?;
                source = destination;
            }
        }
        Ok(())
    }
}

impl Emitter<'_> {
    /// Hand a directly owned match result to its consumer. Only the plan's
    /// transfers out of the result slot belong here, because the arms have
    /// already applied the ones into their bindings.
    pub(super) fn apply_owned_match_result_handoff(
        &mut self,
        expression: &ResolvedExpr,
        value: &Value,
    ) -> Result<(), Diagnostic> {
        self.apply_post_transitions_from(
            &expression.id,
            value,
            &crate::cleanup_plan::StorageId::Temporary(expression.id.clone()),
        )
    }

    /// Replay the scope exit of an `own` or `borrow` arm that binds no owner.
    /// The owned temporaries of its value identify the region.
    pub(super) fn emit_unbound_match_arm_cleanup(
        &mut self,
        value: &ResolvedExpr,
    ) -> Result<(), Diagnostic> {
        let anchors = self.region_temporaries(value);
        if anchors.is_empty() {
            return Ok(());
        }
        let mut regions = self
            .cleanup_plan
            .regions
            .iter()
            .filter(|region| self.lexical_region_in_context(region.id))
            .filter(|region| region.slots.iter().any(|slot| anchors.contains(slot)));
        let region = regions
            .next()
            .ok_or_else(|| error("match arm temporaries have no CleanupPlan region"))?;
        if regions.next().is_some() {
            return Err(error(
                "match arm temporaries map to ambiguous cleanup regions",
            ));
        }
        let exit = self
            .lexical_scope_end(region)
            .ok_or_else(|| error("match arm region has no normal exit"))?;
        if !matches!(
            exit.continuation,
            crate::cleanup_plan::ExitContinuation::Continue(_)
        ) || exit.leaves_regions.as_slice() != [region.id]
        {
            return Err(error("match arm cleanup exit is not canonical"));
        }
        self.emit_cleanup_actions(&exit.finalize_in_order)
    }

    pub(super) fn emit_owned_variant_match_cleanup(
        &mut self,
        fields: &[crate::hir::ResolvedMatchPatternField],
        value: &ResolvedExpr,
    ) -> Result<(), Diagnostic> {
        let storage = fields
            .iter()
            .filter(|field| {
                field.binding.ty == ResolvedType::Bytes
                    || field.binding.ty == ResolvedType::String
                    || crate::hir::collection_outcome::field_admitted(
                        &self.program.declarations,
                        &field.binding.ty,
                    )
                    || crate::hir::collection_outcome::nested::record_payload_admitted(
                        &self.program.declarations,
                        &field.binding.ty,
                    )
                    || crate::iterator_ops::is_iter(&field.binding.ty)
                    || crate::iterator_ops::is_step(&field.binding.ty)
            })
            .map(|field| crate::cleanup_plan::StorageId::Value(field.binding.id.clone()))
            .collect::<std::collections::BTreeSet<_>>();
        if storage.is_empty() {
            return self.emit_unbound_match_arm_cleanup(value);
        }
        let mut regions = self
            .cleanup_plan
            .regions
            .iter()
            .filter(|region| self.lexical_region_in_context(region.id))
            .filter(|region| {
                storage
                    .iter()
                    .all(|candidate| region.slots.contains(candidate))
            });
        let region = regions
            .next()
            .ok_or_else(|| error("owned variant bindings have no CleanupPlan region"))?;
        if regions.next().is_some() {
            return Err(error(
                "owned variant bindings map to ambiguous cleanup regions",
            ));
        }
        let exit = self
            .lexical_scope_end(region)
            .ok_or_else(|| error("owned variant match region has no normal exit"))?;
        if !matches!(
            exit.continuation,
            crate::cleanup_plan::ExitContinuation::Continue(_)
        ) || exit.leaves_regions.as_slice() != [region.id]
        {
            return Err(error("owned variant match cleanup exit is not canonical"));
        }
        self.emit_cleanup_actions(&exit.finalize_in_order)
    }
}

/// Keep old direct payload lowering byte-identical; proper record outcomes add
/// a recursive move while their case-qualified owner flags remain canonical.
pub(super) fn has_owned_payload(layout: &crate::variant_layout::VariantLayout) -> bool {
    layout
        .cases
        .iter()
        .flat_map(|case| &case.fields)
        .any(|field| {
            matches!(field.ty, ResolvedType::Bytes | ResolvedType::String)
                || field.value_kind == crate::variant_layout::VariantFieldValueKind::OwnedRecord
        })
}
