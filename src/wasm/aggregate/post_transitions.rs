//! Apply replay-authenticated non-variant cleanup transitions after a Wasm value.
use super::*;

impl Emitter<'_> {
    pub(super) fn apply_post_transitions(
        &mut self,
        expression: &ExpressionId,
        value: &Value,
    ) -> Result<(), Diagnostic> {
        self.apply_post_transitions_matching(expression, value, None)
    }

    pub(super) fn apply_post_transitions_matching(
        &mut self,
        expression: &ExpressionId,
        value: &Value,
        match_phase: Option<(&BTreeSet<crate::cleanup_plan::StorageId>, bool)>,
    ) -> Result<(), Diagnostic> {
        self.apply_post_transitions_filtered(expression, value, match_phase, None, None)
    }

    /// Apply only the transfers at `expression` that leave `source` whole.
    pub(super) fn apply_post_transitions_from(
        &mut self,
        expression: &ExpressionId,
        value: &Value,
        source: &crate::cleanup_plan::StorageId,
    ) -> Result<(), Diagnostic> {
        self.apply_post_transitions_filtered(expression, value, None, None, Some(source))
    }

    pub(super) fn apply_post_transitions_storage(
        &mut self,
        expression: &ExpressionId,
        value: &Value,
        storage: &crate::cleanup_plan::StorageId,
        include: bool,
    ) -> Result<(), Diagnostic> {
        self.apply_post_transitions_filtered(
            expression,
            value,
            None,
            Some((storage, include)),
            None,
        )
    }

    /// An owning `match` replays the transitions of its cases inside its arms,
    /// so the general replay at its own anchor is skipped. What remains at
    /// that anchor for a `string` result is the handoff of the result to its
    /// consumer: a binding, or the carrier of a call argument. Replay exactly
    /// the transitions into those destinations.
    pub(super) fn apply_owned_match_handoff(
        &mut self,
        expression: &ExpressionId,
        value: &Value,
    ) -> Result<(), Diagnostic> {
        let result = crate::cleanup_plan::CleanupPlace {
            storage: crate::cleanup_plan::StorageId::Temporary(expression.clone()),
            projections: Vec::new(),
        };
        let consumers = self
            .cleanup_plan
            .blocks
            .iter()
            .filter(|block| {
                self.cleanup_plan
                    .lexical_block_in_context(self.lexical_resume, block.id)
            })
            .flat_map(|block| &block.transitions)
            .filter_map(|transition| match transition {
                crate::cleanup_plan::CleanupTransition::Transfer {
                    at,
                    source,
                    destination,
                }
                | crate::cleanup_plan::CleanupTransition::Renew {
                    at,
                    source,
                    destination,
                } if at == expression && *source == result => Some(destination.storage.clone()),
                _ => None,
            })
            .collect::<BTreeSet<_>>();
        for consumer in &consumers {
            self.apply_post_transitions_storage(expression, value, consumer, true)?;
        }
        Ok(())
    }

    fn apply_post_transitions_filtered(
        &mut self,
        expression: &ExpressionId,
        value: &Value,
        match_phase: Option<(&BTreeSet<crate::cleanup_plan::StorageId>, bool)>,
        storage_phase: Option<(&crate::cleanup_plan::StorageId, bool)>,
        source_phase: Option<&crate::cleanup_plan::StorageId>,
    ) -> Result<(), Diagnostic> {
        let transitions = self
            .cleanup_plan
            .blocks
            .iter()
            .filter(|block| {
                self.cleanup_plan
                    .lexical_block_in_context(self.lexical_resume, block.id)
            })
            .flat_map(|block| &block.transitions)
            .filter(|transition| match transition {
                crate::cleanup_plan::CleanupTransition::Initialize { at, .. }
                | crate::cleanup_plan::CleanupTransition::InitializeVariant { at, .. }
                | crate::cleanup_plan::CleanupTransition::Transfer { at, .. }
                | crate::cleanup_plan::CleanupTransition::Renew { at, .. }
                | crate::cleanup_plan::CleanupTransition::TransferVariant { at, .. } => {
                    at == expression
                }
                _ => false,
            })
            .filter(|transition| {
                match_phase.is_none_or(|(bindings, entering)| {
                    let binding_transfer = match transition {
                        crate::cleanup_plan::CleanupTransition::Transfer {
                            destination, ..
                        }
                        | crate::cleanup_plan::CleanupTransition::Renew { destination, .. } => {
                            bindings.contains(&destination.storage)
                        }
                        _ => false,
                    };
                    binding_transfer == entering
                })
            })
            .filter(|transition| {
                source_phase.is_none_or(|storage| {
                    matches!(
                        transition,
                        crate::cleanup_plan::CleanupTransition::Transfer { source, .. }
                            | crate::cleanup_plan::CleanupTransition::Renew { source, .. }
                            if source.storage == *storage && source.projections.is_empty()
                    )
                })
            })
            .filter(|transition| {
                storage_phase.is_none_or(|(storage, include)| {
                    let destination = match transition {
                        crate::cleanup_plan::CleanupTransition::Initialize {
                            destination, ..
                        }
                        | crate::cleanup_plan::CleanupTransition::InitializeVariant {
                            destination,
                            ..
                        }
                        | crate::cleanup_plan::CleanupTransition::Transfer {
                            destination, ..
                        }
                        | crate::cleanup_plan::CleanupTransition::TransferVariant {
                            destination,
                            ..
                        }
                        | crate::cleanup_plan::CleanupTransition::Renew { destination, .. } => {
                            Some(&destination.storage)
                        }
                        _ => None,
                    };
                    (destination == Some(storage)) == include
                })
            })
            .cloned()
            .collect::<Vec<_>>();
        let mut completed_variant_destinations = std::collections::BTreeSet::new();
        for transition in &transitions {
            self.release_replaced_string(transition)?;
            match transition {
                crate::cleanup_plan::CleanupTransition::Initialize { destination, .. } => {
                    if !self.set_variant_storage_flags_from_value(destination, value)? {
                        self.set_storage_flag(destination, true)?;
                    }
                }
                crate::cleanup_plan::CleanupTransition::InitializeVariant {
                    destination,
                    variant,
                    ..
                } => {
                    let layout = variant_layout(self.variant_layouts, value_type(value))?;
                    if layout.variant != *variant
                        || !self.set_variant_storage_flags_from_value(destination, value)?
                    {
                        return Err(error(
                            "conditional variant initialization disagrees with carrier",
                        ));
                    }
                }
                crate::cleanup_plan::CleanupTransition::Transfer {
                    source,
                    destination,
                    ..
                }
                | crate::cleanup_plan::CleanupTransition::Renew {
                    source,
                    destination,
                    ..
                } => {
                    if let Some(local) = self
                        .plan
                        .cleanup_call_argument_carriers
                        .get(&destination.storage)
                        .copied()
                    {
                        if *value_type(value) != ResolvedType::Bytes
                            && *value_type(value) != ResolvedType::String
                            && !crate::map_ops::is_collection(value_type(value))
                            && !owned_vec(self.program, value_type(value))
                            && !crate::cleanup::is_owned_bounded_box_type(value_type(value))
                        {
                            return Err(error(
                                "owned call epoch requires an exact Bytes, String, or bounded Vec carrier",
                            ));
                        }
                        self.get_scalar(value);
                        self.output.push(0x21);
                        write_u32(self.output, local);
                        if *value_type(value) == ResolvedType::String {
                            self.clear_scalar(value)?;
                        }
                    }
                    self.set_storage_flag(source, false)?;
                    if !self.set_variant_storage_flags_from_value(destination, value)? {
                        self.set_storage_flag(destination, true)?;
                    }
                }
                crate::cleanup_plan::CleanupTransition::TransferVariant {
                    source: _,
                    destination,
                    variant,
                    ..
                } => {
                    let key = (destination.clone(), variant.clone());
                    if completed_variant_destinations.insert(key) {
                        let sources = transitions
                            .iter()
                            .filter_map(|candidate| match candidate {
                                crate::cleanup_plan::CleanupTransition::TransferVariant {
                                    source,
                                    destination: candidate_destination,
                                    variant: candidate_variant,
                                    ..
                                } if candidate_destination == destination
                                    && candidate_variant == variant =>
                                {
                                    Some(source.clone())
                                }
                                _ => None,
                            })
                            .collect::<Vec<_>>();
                        self.apply_variant_transfer_group(&sources, destination, variant, value)?;
                    }
                }
                crate::cleanup_plan::CleanupTransition::AuthenticateVariantCase { .. } => {}
                _ => unreachable!("filtered byte cleanup transition"),
            }
        }
        Ok(())
    }
}
