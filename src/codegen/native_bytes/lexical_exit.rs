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
    /// Release whatever is live at a point for which the plan names no exit,
    /// newest owner first. Each live owner selects the first of `exits` that
    /// releases it, and that vector runs verbatim under its live flags. With
    /// `epilogue`, the shared epilogue follows and releases its own slots; only
    /// the owners of inner scopes, which it does not know, are left to do.
    pub(in crate::codegen) fn unplanned_finalizers<'plan>(
        &self,
        exits: impl Iterator<Item = &'plan crate::cleanup_plan::ExitTarget>,
        epilogue: bool,
    ) -> Result<String, Diagnostic> {
        let shared = |flag: u32| {
            let flag = format!("spx_bytes_live_{flag}");
            epilogue && self.finalizers.iter().any(|slot| slot.flag == flag)
        };
        let mut selected = BTreeMap::new();
        for exit in exits {
            for action in &exit.finalize_in_order {
                if !shared(action.guard_flag.0) {
                    selected.entry(action.guard_flag.0).or_insert(exit);
                }
            }
        }
        let mut output = String::new();
        for (flag, exit) in selected.into_iter().rev() {
            output.push_str(&format!("if (spx_bytes_live_{flag}) {{\n"));
            output.push_str(&self.exit_finalizers(exit, true)?);
            output.push_str("}\n");
        }
        Ok(output)
    }
    /// Release every owner of the function that is live, for one exit that any
    /// point may take. The planned exits are not enough: none of them releases
    /// an operand that waits for the next one, if nothing between can fail.
    /// With `epilogue`, the shared epilogue follows and releases its own slots.
    pub(in crate::codegen) fn every_owner(&self, epilogue: bool) -> String {
        let shared = (self.finalizers.iter())
            .filter(|_| epilogue)
            .map(|slot| slot.flag.as_str())
            .collect::<BTreeSet<_>>();
        (self.slots.values())
            .filter(|slot| !shared.contains(slot.flag.as_str()))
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
