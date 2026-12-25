//! The live owners at each operation that a host or a budget can refuse.
//!
//! The plan names an exit only for a failure of the language. For all other
//! refusals the builder notes its own state, in the finalizer order of an exit
//! at that point. The notes are not part of the plan, so no schema has them.
use super::*;
use std::cell::RefCell;

/// The guard flags in release order, for each block in which a site is lowered.
type Notes = Vec<(BlockId, Vec<LivenessFlagId>)>;

#[derive(Debug, Default)]
pub(in crate::cleanup_plan) struct RefusalStates(RefCell<BTreeMap<ExpressionId, Notes>>);

impl RefusalStates {
    pub(in crate::cleanup_plan) fn into_notes(self) -> BTreeMap<ExpressionId, Notes> {
        self.0.into_inner()
    }
}

impl PlanBuilder<'_> {
    /// Before the operation at `site` consumes a staged argument.
    pub(super) fn note_refusal_state(
        &self,
        site: &ExpressionId,
        block: BlockId,
        state: &FlowState,
    ) {
        let Some(refusals) = self.refusals else {
            return;
        };
        let order = (self.finalizers_for(state, |_| true).iter())
            .map(|action| action.guard_flag)
            .collect();
        let mut notes = refusals.0.borrow_mut();
        notes.entry(site.clone()).or_default().push((block, order));
    }
}
