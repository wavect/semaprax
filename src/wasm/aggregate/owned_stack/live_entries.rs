//! Bound on owned `Bytes` and `string` values alive at once in one program.
//!
//! Each value the Web host stores has one owned leaf in the `CleanupPlan` of a
//! live activation, so counting leaves along a call path bounds the host table.
//! Unlike `arena_capacity` this never refuses a program: the call-depth ceiling
//! of every engine bounds recursion, and an unavailable call inventory yields
//! `ceiling`.

use super::*;
use crate::cleanup::FieldLivenessShape;
use crate::hir::function_value::{self, CallInventory};
use crate::hir::{ResolvedExprKind, ResolvedFunction};

/// Accumulator, current piece and joined text of one literal format worker.
const FORMAT_SCRATCH: u32 = 3;

pub(in crate::wasm) fn live_entry_bound(program: &ResolvedProgram, ceiling: u32) -> u32 {
    let Ok(inventory) = CallInventory::new(program) else {
        return ceiling;
    };
    let functions = inventory.executions().collect::<BTreeMap<_, _>>();
    let owners = functions
        .iter()
        .map(|(id, function)| (id.clone(), owners(function)))
        .collect::<BTreeMap<_, _>>();
    let widest = owners.values().copied().max().unwrap_or(0);
    if widest == 0 {
        return 0;
    }
    let calls = functions
        .iter()
        .map(|(id, function)| {
            let targets = inventory.dependencies(function, |target| functions.contains_key(target));
            (id.clone(), targets)
        })
        .collect();
    let recursive = widest.saturating_mul(super::super::call_admission::MAX_CALL_DEPTH as u32);
    let extent = longest_paths(&owners, &calls)
        .ok()
        .and_then(|extents| extents.into_values().max())
        .map_or(recursive, |path| path.min(recursive));
    // One more for a value made before its owner is initialized.
    extent.saturating_add(1).min(ceiling)
}

fn owners(function: &ResolvedFunction) -> u32 {
    let mut formats = false;
    function_value::walk(function, |expression| {
        formats |= matches!(expression.kind, ResolvedExprKind::LiteralFormat { .. });
    });
    function
        .cleanup_plan
        .slots
        .iter()
        .map(|slot| leaves(&slot.field_liveness_shape))
        .fold(
            if formats { FORMAT_SCRATCH } else { 0 },
            u32::saturating_add,
        )
}

fn leaves(shape: &FieldLivenessShape) -> u32 {
    let sum = |count: u32, shape: &FieldLivenessShape| count.saturating_add(leaves(shape));
    match shape {
        FieldLivenessShape::NoDrop => 0,
        FieldLivenessShape::Leaf { .. } => 1,
        FieldLivenessShape::Record { fields, .. } => fields
            .iter()
            .fold(0, |count, field| sum(count, &field.shape)),
        FieldLivenessShape::Variant { cases, .. } => cases
            .iter()
            .flat_map(|case| &case.fields)
            .fold(0, |count, field| sum(count, &field.shape)),
    }
}
