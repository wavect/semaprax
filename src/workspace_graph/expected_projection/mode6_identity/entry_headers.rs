//! Each function owns one inline inventory and plan. Their entry states
//! are constructed at function entry (inventory_builder/typed and
//! cleanup_plan/build/helper_index) and moved into those two headers.
//! HIR_FUNCTION_FIXED_BUNDLE retains both, even after HEADER_SLACK.
//! No expression owns an additional entry state. Keep every vector element,
//! conditional case and owned place, all other expression footprints, and
//! all live construction and validation payments.
use super::super::StructuralCost;
use super::Scratch;
use crate::{cleanup, cleanup_plan};
use std::mem::size_of;

const HEADERS: usize =
    size_of::<cleanup::CleanupEntryState>() + size_of::<cleanup_plan::CleanupEntryState>();
// Stop for review if either header grows beyond its two inline vectors.
const _: () = assert!(HEADERS == 4 * size_of::<Vec<()>>());

// Per arm, including empty and rejected counts: two borrows, lengths,
// products, comparisons, checked arithmetic and payer/result receivers.
// No new visitor, allocation, or retained data.
const STEP: usize = size_of::<([usize; 16], [Option<usize>; 6], [bool; 8])>();

pub(super) fn account(scratch: &Scratch, raw: &mut StructuralCost) -> Option<()> {
    #[cfg(test)]
    if PRIOR.get()
        || super::parameter_reads::PRIOR.get()
        || super::header_tests::previous_selected()
        || !super::byte_reads::enabled()
    {
        return Some(());
    }

    scratch.reserve(STEP)?;
    // Only the two mode-six estimates supply this raw accumulator. Every
    // ast_expr_cost_at charges value(expression) before noting a bundle.
    // Runtime/default trees and generic instance expansions are separate.
    let count = raw.exact_expressions;
    let structure = raw.total.checked_sub(raw.string_bytes)?;
    if !raw.is_raw_fallback() || count.checked_mul(size_of::<crate::ast::Expr>())? > structure {
        return None;
    }
    raw.exact_fixed_discount = raw
        .exact_fixed_discount
        .checked_add(count.checked_mul(HEADERS)?)?;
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
