//! Moving an owning `Option` or `Result` into a record field and out of it.
//!
//! A variable tracks the leaves of each case. A record field is one sealed leaf
//! that is live for every case, a payload-free one included.
use super::*;

impl PlanBuilder<'_> {
    fn is_sealed_outcome(&self, place: &CleanupPlace, flags: &[LivenessFlagId]) -> bool {
        matches!(flags, [flag] if !place.projections.is_empty()
            && self.leaves[flag].place == *place
            && self.leaves[flag].lifecycle.as_str() == crate::cleanup::VARIANT_DROP_LIFECYCLE_ID)
    }

    /// Lowers the transfer when exactly one end is a sealed field.
    pub(super) fn transfer_sealed(
        &mut self,
        (block, at): (BlockId, &ExpressionId),
        (source, source_flags): (&CleanupPlace, &[LivenessFlagId]),
        (destination, destination_flags): (&CleanupPlace, &[LivenessFlagId]),
        state: &mut FlowState,
    ) -> Result<bool, Diagnostic> {
        let opens = self.is_sealed_outcome(source, source_flags);
        if opens == self.is_sealed_outcome(destination, destination_flags) {
            return Ok(false);
        }
        if destination_flags.iter().any(|flag| state.is_live(*flag))
            || state
                .conditional_variants
                .iter()
                .any(|variant| variant.root == *destination)
        {
            return Err(plan_error(format!(
                "outcome transfer at `{at}` initializes a live cleanup place"
            )));
        }
        let variant = if opens {
            if !state.live_order.contains(&source_flags[0]) {
                return Err(plan_error(format!(
                    "outcome transfer at `{at}` reads a non-live record field"
                )));
            }
            let variant = self.outcome_variable(destination)?;
            let cases = self
                .program
                .declarations
                .variant_cases(&variant)
                .ok_or_else(|| plan_error("an opened outcome has no case domain"))?
                .iter()
                .map(|case| {
                    let flags = self.flags_under(&destination.projected(case.id.clone()));
                    (case.id.clone(), flags)
                })
                .collect();
            state.remove(&source_flags.iter().copied().collect());
            state.conditional_variants.push(ConditionalFlowVariant {
                root: destination.clone(),
                variant: variant.clone(),
                cases,
            });
            variant
        } else {
            let index = state
                .conditional_variants
                .iter()
                .position(|variant| variant.root == *source)
                .ok_or_else(|| {
                    plan_error(format!(
                        "outcome transfer at `{at}` reads a non-live variable"
                    ))
                })?;
            let variant = state.conditional_variants.remove(index).variant;
            if variant != self.outcome_variable(source)? {
                return Err(plan_error("a sealed outcome changes its variant"));
            }
            state.append_distinct(destination_flags.iter().copied());
            variant
        };
        self.push_transition(
            block,
            CleanupTransition::TransferVariant {
                at: at.clone(),
                source: source.clone(),
                destination: destination.clone(),
                variant,
            },
        );
        Ok(true)
    }

    /// The variant whose cases a whole slot tracks.
    fn outcome_variable(&self, place: &CleanupPlace) -> Result<DeclarationId, Diagnostic> {
        let slot = self
            .storage_to_slot
            .get(&place.storage)
            .and_then(|slot| self.slots.get(slot.0 as usize));
        match slot.map(|slot| &slot.ty) {
            Some(ResolvedType::Nominal { declaration, .. }) if place.projections.is_empty() => {
                Ok(declaration.clone())
            }
            _ => Err(plan_error(
                "an outcome moves between a record field and a whole variable only",
            )),
        }
    }
}
