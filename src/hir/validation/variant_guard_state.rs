//! False guards cannot consume an outer owner before the next arm is checked.
use super::*;
pub(super) fn unchanged(before: &dyn ScopeRead, after: &dyn ScopeRead) -> Result<(), Diagnostic> {
    if before.iter().all(|(id, old)| {
        after.get(id).is_some_and(|new| {
            old.availability == new.availability
                && old.moved_places == new.moved_places
                // `a && b` joins two paths, which may write the same places
                // otherwise, as the body of a loop does.
                && (old.definitely_partial == new.definitely_partial
                    || loop_state::implied(old, new) && loop_state::implied(new, old))
        })
    }) {
        Ok(())
    } else {
        Err(hir_error(
            "resolved Copy variant guard changes surrounding ownership",
        ))
    }
}
