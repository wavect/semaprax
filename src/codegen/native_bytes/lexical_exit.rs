//! Exact per-site lexical finalizers; never fold these into terminal ordering.
use super::*;
impl NativeBytesPlan {
    pub(in crate::codegen) fn lexical_finalizers(
        &self,
        plan: &crate::cleanup_plan::CleanupPlan,
        site: &ExpressionId,
    ) -> Result<String, Diagnostic> {
        let (_, exit) = plan
            .lexical_exit(site)
            .ok_or_else(|| error("native lexical exit is not authenticated"))?;
        self.exit_finalizers(exit, false)
    }

    pub(in crate::codegen) fn exit_finalizers(
        &self,
        exit: &crate::cleanup_plan::ExitTarget,
        terminal: bool,
    ) -> Result<String, Diagnostic> {
        self.finalizers_in_order(&exit.finalize_in_order, terminal)
    }
    /// Release every live owner, for the one exit that all points without a
    /// planned exit share. The order is the plan's, see
    /// `CleanupPlan::unplanned_release_order`. With `epilogue`, the shared
    /// epilogue follows; it performs the end that both orders have in common.
    pub(in crate::codegen) fn unplanned_finalizers(
        &self,
        plan: &crate::cleanup_plan::CleanupPlan,
        epilogue: bool,
    ) -> Result<String, Diagnostic> {
        let mut actions = plan.unplanned_release_order();
        // Resources of the user stay under native resource cleanup.
        actions.retain(|action| self.slots.contains_key(&action.source));
        if epilogue {
            let common = (actions.iter().rev())
                .zip(self.finalizers.iter().rev())
                .take_while(|(action, slot)| action.source == slot.place)
                .count();
            actions.truncate(actions.len() - common);
        }
        self.finalizers_in_order(&actions, true)
    }
    pub(in crate::codegen) fn finalizers_in_order(
        &self,
        actions: &[crate::cleanup_plan::FinalizeAction],
        terminal: bool,
    ) -> Result<String, Diagnostic> {
        let mut output = String::new();
        for action in actions {
            let slot = self
                .slots
                .get(&action.source)
                .ok_or_else(|| error("native lexical finalizer has no physical slot"))?;
            if slot.flag != format!("spx_bytes_live_{}", action.guard_flag.0) {
                return Err(error("native lexical finalizer flag differs"));
            }
            output.push_str(&self.emit_finalizers(std::slice::from_ref(slot), terminal));
        }
        Ok(output)
    }
}
