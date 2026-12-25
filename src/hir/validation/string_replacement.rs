//! Whole String or Vec publication after a fully checked owning RHS.
use super::*;

/// A named view keeps its owner borrowed until its block ends, even after the
/// last read of that name.
pub(super) const VIEW_HELP: &str = "a view of this string is still in scope, so it cannot be replaced; read through the view in its own block first: `let size = { let view = string_as_str(text); str_len_bytes(view) };`";

pub(super) fn reopen(scope: &mut dyn ScopeWrite, id: &ValueId) -> Result<(), Diagnostic> {
    let target = scope
        .get_mut(id)?
        .ok_or_else(|| hir_error("String replacement target is absent"))?;
    if (target.ty != ResolvedType::String
        && !crate::string_ops::replacement::vectors::is_concrete(&target.ty))
        || target.ownership != OwnershipMode::Own
        || !target.active_loans.is_empty()
    {
        let refusal = hir_error("String replacement requires an unborrowed whole owner");
        return Err(if target.active_loans.is_empty() {
            refusal
        } else {
            refusal.with_help(VIEW_HELP)
        });
    }
    target.availability = Availability::Available;
    target.moved_places.clear();
    target.definitely_partial.clear();
    Ok(())
}
