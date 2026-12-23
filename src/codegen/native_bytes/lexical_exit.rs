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
    /// Release every live owner of the function, newest first, for the one exit
    /// that any point without a planned exit takes. The planned exits do not
    /// name every owner there: an operand that waits for a sibling that cannot
    /// fail is in none of them. With `epilogue`, the shared epilogue follows and
    /// releases its own slots.
    pub(in crate::codegen) fn every_owner(&self, epilogue: bool) -> String {
        let shared = (self.finalizers.iter())
            .filter(|_| epilogue)
            .map(|slot| slot.flag.as_str())
            .collect::<BTreeSet<_>>();
        let mut owners = (self.slots.values())
            .filter(|slot| !shared.contains(slot.flag.as_str()))
            .collect::<Vec<_>>();
        owners.sort_by(|a, b| (b.flag.len(), &b.flag).cmp(&(a.flag.len(), &a.flag)));
        (owners.into_iter())
            .map(|slot| self.emit_finalizers(std::slice::from_ref(slot), true))
            .collect()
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
