//! A loop iteration must leave every owner exactly as usable as it found it.
use super::*;

/// Whether `after` admits the same uses as the loop entry. Joining branches
/// also records the prefixes of a moved place as partial, which adds no fact.
pub(super) fn preserved(entry: &dyn ScopeRead, after: &dyn ScopeRead) -> bool {
    entry.len() == after.len()
        && entry.iter().all(|(id, before)| {
            after.get(id).is_some_and(|now| {
                before == now
                    || before.contract_local == now.contract_local
                        && before.mutable == now.mutable
                        && before.ty == now.ty
                        && before.ownership == now.ownership
                        && before.availability == now.availability
                        && before.moved_places == now.moved_places
                        && before.active_loans == now.active_loans
                        && implied(before, now)
                        && implied(now, before)
            })
        })
}

pub(super) fn implied(from: &ValidationBinding, by: &ValidationBinding) -> bool {
    from.definitely_partial.iter().all(|path| {
        by.definitely_partial
            .iter()
            .any(|partial| partial.starts_with(path))
            || by.moved_places.iter().any(|(moved, state)| {
                *state == Availability::Moved
                    && (moved.starts_with(path) || path.starts_with(moved))
            })
    })
}
