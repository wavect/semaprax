//! #3388. The live, uncached import constructor borrows the caller's
//! declarations. Never change the static full/retained costs or HIR bounds.
use super::{
    active_builder_limit, checked_usage, limit_error, AuthoredDeclaration, LayoutRegistry,
};
use crate::ast::{ModuleUseKind, Program};
use crate::bounded_output::reserve_active_required;
use crate::diagnostic::Diagnostic;
use crate::workspace_graph::{constructor_failure::typed, expected_projection as projection};
use std::collections::BTreeMap;
use std::mem::size_of;

type Refusal = Vec<Diagnostic>;

fn refused() -> Refusal {
    vec![limit_error("builder_bytes", active_builder_limit())]
}

fn pay(bytes: usize) -> Result<(), Refusal> {
    reserve_active_required(bytes)
        .then_some(())
        .ok_or_else(refused)
}

// Additional forwarding and result slots, the count, product, delta and
// their checked options, the proof's iterators and fixed comparison controls.
// Per-item work below is cumulative, including on misses and early exits.
const WORD: usize = size_of::<usize>();
const ENTRY: usize = 128 * WORD
    + 2 * size_of::<Result<projection::SyntheticBuilderCosts, Refusal>>()
    + 4 * size_of::<Result<(), Refusal>>();

// The ordinary validation already rejected ambiguous providers, non-explicit
// targets and conflicting names. The full census indexes the same immutable
// authored map for *every* non-protocol import before returning a cost. Thus
// a successful proof plus that census implies borrowed_imports::eligible,
// with no extra map lookup. Also exclude duplicate targets/names here and
// keep wide inventories on the complete prior route.
fn eligible(program: &Program, programs: &[Program]) -> Result<bool, Refusal> {
    let uses = &program.module_uses;
    if uses.is_empty() || uses.len() > 32 || programs.len() > 64 {
        return Ok(false);
    }
    // Per import: iterator slots, borrowed id/name pairs and both bounded
    // wrapper-prefix probes. Charge every earlier pair before comparing it.
    pay(uses.len() * (32 * WORD + 64))?;
    for (i, item) in uses.iter().enumerate() {
        if item.kind == ModuleUseKind::Protocol || typed::may_borrow_wrapper(&item.persistent_id) {
            return Ok(false);
        }
        let pair = (16 * WORD)
            .checked_add(item.persistent_id.len())
            .and_then(|n| n.checked_add(item.alias.len()))
            .and_then(|n| n.checked_mul(i))
            .ok_or_else(refused)?;
        pay(pair)?;
        for prior in &uses[..i] {
            if prior.persistent_id == item.persistent_id || prior.alias == item.alias {
                return Ok(false);
            }
        }
    }

    // Same whole-source exclusion as construct_transient_alias_core. Any
    // invariant (even in a private provider) could cause a writable clone.
    // Charge iterator/receiver pairs and the borrowed invariant slice.
    pay(programs.len() * 16 * WORD)?;
    let mut found = false;
    for candidate in programs {
        found |= std::ptr::eq(candidate, program);
        pay(candidate
            .types
            .len()
            .checked_mul(12 * WORD)
            .ok_or_else(refused)?)?;
        for ty in &candidate.types {
            if !ty.invariants().is_empty() {
                return Ok(false);
            }
        }
    }
    Ok(found)
}

pub(in crate::workspace_graph) fn charge<'a>(
    program: &Program,
    authored: &'a BTreeMap<&'a str, AuthoredDeclaration<'a>>,
    programs: &'a [Program],
    retained_peak: &mut usize,
    registry: &LayoutRegistry<'_>,
    uncached: bool,
    core: &mut projection::CoreProviderProofs<'a>,
) -> Result<(), Refusal> {
    pay(ENTRY)?;
    if !uncached || !eligible(program, programs)? {
        return super::charge_uncached_synthetic_ast_core(
            program,
            authored,
            programs,
            retained_peak,
            Some(registry),
            core,
        );
    }
    let costs = projection::held_projection::synthetic_builder_bytes_scoped_with_retention_with_registry_using::<true>(
        program, authored, programs, None, true,
        (4, projection::cached_exact::Retention::Parsed), (Some(registry), Some(core)),
    )?;
    let bytes = checked_usage(
        costs.synthetic_ast,
        projection::borrowed_leaf::input_carrier_delta()?,
        "builder_bytes",
        active_builder_limit(),
    )?;
    // Even a zero increment must observe an earlier sticky refusal. Never
    // return storage to the ledger or lower the previous module's watermark.
    pay(bytes.saturating_sub(*retained_peak))?;
    *retained_peak = (*retained_peak).max(bytes);
    Ok(())
}

#[cfg(test)]
#[path = "borrowed/tests.rs"]
mod tests;
