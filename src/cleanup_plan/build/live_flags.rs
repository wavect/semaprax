//! Liveness flags reached from the storages that own them.
//!
//! Every temporary of a function stays live until its scope ends, so a walk
//! over all leaves or a rebuild of the whole live history at each scope exit
//! makes a function with many comparisons quadratic. These helpers start from
//! the slots a step names. They never reorder the live history.
use super::*;

impl PlanBuilder<'_> {
    /// The leaves at or below `place`, in liveness-flag order.
    pub(super) fn flags_under(&self, place: &CleanupPlace) -> Vec<LivenessFlagId> {
        let Some(slot) = self
            .storage_to_slot
            .get(&place.storage)
            .and_then(|slot| self.slots.get(slot.0 as usize))
        else {
            return Vec::new();
        };
        let mut flags = Vec::new();
        let mut pending = vec![&slot.field_liveness_shape];
        while let Some(shape) = pending.pop() {
            match shape {
                FieldLivenessShape::NoDrop => {}
                FieldLivenessShape::Leaf { flag, .. } => {
                    if self.leaves[flag]
                        .place
                        .projections
                        .starts_with(&place.projections)
                    {
                        flags.push(*flag);
                    }
                }
                FieldLivenessShape::Record { fields, .. } => {
                    pending.extend(fields.iter().map(|field| &field.shape));
                }
                FieldLivenessShape::Variant { cases, .. } => pending.extend(
                    cases
                        .iter()
                        .flat_map(|case| case.fields.iter().map(|field| &field.shape)),
                ),
            }
        }
        flags.sort_unstable();
        flags
    }

    /// Dispose of exactly the live leaves of `storages`: their finalizers in
    /// reverse initialization order, then conditional variants in reverse
    /// append order. Every other flag keeps its position.
    pub(super) fn leave_storages(
        &self,
        state: &mut FlowState,
        storages: &BTreeSet<&StorageId>,
    ) -> Vec<FinalizeAction> {
        if storages.is_empty() {
            return Vec::new();
        }
        let flags = storages
            .iter()
            .flat_map(|storage| self.flags_under(&CleanupPlace::whole((*storage).clone())))
            .collect::<BTreeSet<_>>();
        let leaving = state
            .live_order
            .iter()
            .filter(|flag| flags.contains(flag))
            .copied()
            .collect::<Vec<_>>();
        let metadata = |flag| {
            let leaf = &self.leaves[&flag];
            (leaf.place.clone(), leaf.lifecycle.clone())
        };
        let mut actions = canonical_finalizers_for(&leaving, metadata, |_| true);
        for variant in state.conditional_variants.iter().rev() {
            if storages.contains(&variant.root.storage) {
                actions.extend(canonical_conditional_finalizers_for(
                    &variant.root,
                    &variant.variant,
                    &variant.cases,
                    metadata,
                    |_| true,
                ));
            }
        }
        if !leaving.is_empty() {
            state.live_order.retain(|flag| !flags.contains(flag));
        }
        state
            .conditional_variants
            .retain(|variant| !storages.contains(&variant.root.storage));
        actions
    }
}
