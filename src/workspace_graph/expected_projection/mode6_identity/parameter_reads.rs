//! A scalar parameter read has neither a temporary nor a call-argument
//! owner. This is separate from the existing declaration identity credit.
use super::{ExprKind, Scratch};
use crate::ast::{Expr, Function};
use std::mem::size_of;

// Same four terms as the primitive-literal storage proof in cost.rs.
// That proof covers only literals, Unary and Binary, never Var.
const ABSENT: usize = size_of::<crate::cleanup::CleanupStorageSlot>()
    + size_of::<crate::cleanup::CleanupFlag>()
    + size_of::<crate::cleanup::CleanupPlace>()
    + size_of::<crate::cleanup_plan::CleanupSlot>();

// Prepay every incoming scalar hit, including span misses. Five
// references, one string view, seven span/length operands, checked addition
// and its receiving Option, comparisons and branch/return values. No new
// directory, allocation, traversal, or change to the lifetime of a name.
const STEP: usize = size_of::<([usize; 14], [Option<usize>; 2], [bool; 16])>();

/// The completed function-wide binding inventory excludes patterns, loops,
/// assignments and lexical binds. A non-view hit is therefore exactly one
/// primitive Value parameter. A parameter cannot have a traversal row and
/// bindings precede function references (hir/resolve_expr/variable.rs).
/// Both cleanup builders require Own + needs_drop to produce an owned source
/// from Place. Inventory requires the same before allocating a temporary.
/// The parent, its call epochs, reaching states and every loan remain paid.
pub(super) fn observe(
    scratch: &Scratch,
    cost: &mut super::super::StructuralCost,
    owner: &Function,
    root: &Expr,
    read: &Expr,
    name: &str,
) -> Option<()> {
    #[cfg(test)]
    if PRIOR.get() || super::header_tests::previous_selected() || !super::byte_reads::enabled() {
        return Some(());
    }
    scratch.reserve(STEP)?;
    if !name.is_empty()
        && name != "result"
        && name.len() <= 64
        && matches!(owner.body.kind, ExprKind::Block { .. })
        && owner.name_span.end < root.span.start
        && root.span.start <= read.span.start
        && read.span.start.checked_add(name.len()) == Some(read.span.end)
        && read.span.end <= root.span.end
        && root.span.end <= owner.span.end
    {
        cost.exact_fixed_discount = cost.exact_fixed_discount.checked_add(ABSENT)?;
    }
    Some(())
}

#[cfg(test)]
thread_local! {
    pub(super) static PRIOR: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
pub(super) fn previous() -> impl Drop {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            PRIOR.set(self.0);
        }
    }
    Restore(PRIOR.replace(true))
}

#[cfg(test)]
pub(super) mod tests;
