//! Bounds on the owned values one program can hold at once.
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

/// Owners of one function, or live values of one program.
#[derive(Clone, Copy, Default)]
pub(in crate::wasm) struct LiveBounds {
    /// Every owned leaf but maps and sets. Each holds at most one `string` or
    /// `Bytes` entry of the host, except a `Vec`, whose loader is not derived.
    pub(in crate::wasm) values: u32,
    /// Leaves that own a `Map` or `Set`.
    pub(in crate::wasm) collections: u32,
    /// Leaves of `values` that own a `Vec`, also one inside an iterator.
    pub(in crate::wasm) vectors: u32,
}

pub(in crate::wasm) fn live_entry_bounds(program: &ResolvedProgram, ceiling: u32) -> LiveBounds {
    let Ok(inventory) = CallInventory::new(program) else {
        return unavailable(program, ceiling);
    };
    let functions = inventory.executions().collect::<BTreeMap<_, _>>();
    let owners = functions
        .iter()
        .map(|(id, function)| (id.clone(), owners(function)))
        .collect::<BTreeMap<_, _>>();
    if owners
        .values()
        .all(|owners| owners.values == 0 && owners.collections == 0)
    {
        return LiveBounds::default();
    }
    let calls = functions
        .iter()
        .map(|(id, function)| {
            let targets = inventory.dependencies(function, |target| functions.contains_key(target));
            (id.clone(), targets)
        })
        .collect::<BTreeMap<_, _>>();
    let bound = |select: fn(&LiveBounds) -> u32| {
        let frames = owners
            .iter()
            .map(|(id, owners)| (id.clone(), select(owners)))
            .collect::<BTreeMap<_, _>>();
        let widest = frames.values().copied().max().unwrap_or(0);
        if widest == 0 {
            return 0;
        }
        let depth = super::super::call_admission::MAX_CALL_DEPTH as u32;
        let recursive = widest.saturating_mul(depth);
        let extent = longest_paths(&frames, &calls)
            .ok()
            .and_then(|extents| extents.into_values().max())
            .map_or(recursive, |path| path.min(recursive));
        // One more for a value made before its owner is initialized.
        extent.saturating_add(1).min(ceiling)
    };
    LiveBounds {
        values: bound(|owners| owners.values),
        collections: bound(|owners| owners.collections),
        vectors: bound(|owners| owners.vectors),
    }
}

/// Too many function values and closures for exact call edges. A closure body
/// has no plan here, so any closure counts as an owner of both kinds.
fn unavailable(program: &ResolvedProgram, ceiling: u32) -> LiveBounds {
    let mut total = LiveBounds::default();
    for function in program
        .functions
        .iter()
        .chain(program.function_instances.iter().map(|item| &item.function))
    {
        let own = owners(function);
        let mut closures = 0;
        function_value::walk(function, |expression| {
            closures |= u32::from(matches!(expression.kind, ResolvedExprKind::Closure { .. }));
        });
        total.values |= own.values | closures;
        total.collections |= own.collections | closures;
        total.vectors |= own.vectors | closures;
    }
    let bound = |found: u32| if found == 0 { 0 } else { ceiling };
    LiveBounds {
        values: bound(total.values),
        collections: bound(total.collections),
        vectors: bound(total.vectors),
    }
}

fn owners(function: &ResolvedFunction) -> LiveBounds {
    let mut total = LiveBounds::default();
    function_value::walk(function, |expression| {
        if matches!(expression.kind, ResolvedExprKind::LiteralFormat { .. }) {
            total.values = FORMAT_SCRATCH;
        }
    });
    for slot in &function.cleanup_plan.slots {
        count(&slot.field_liveness_shape, &mut total);
    }
    total
}

fn count(shape: &FieldLivenessShape, total: &mut LiveBounds) {
    match shape {
        FieldLivenessShape::NoDrop => {}
        FieldLivenessShape::Leaf { lifecycle, .. } => {
            if matches!(
                lifecycle.as_str(),
                crate::cleanup::VEC_DROP_LIFECYCLE_ID | crate::cleanup::ITER_DROP_LIFECYCLE_ID
            ) {
                total.vectors = total.vectors.saturating_add(1);
            }
            let kind = match lifecycle.as_str() {
                crate::map_ops::DROP_ID | crate::string_ops::MAP_DROP_LIFECYCLE_ID => {
                    &mut total.collections
                }
                _ => &mut total.values,
            };
            *kind = kind.saturating_add(1);
        }
        FieldLivenessShape::Record { fields, .. } => {
            for field in fields {
                count(&field.shape, total);
            }
        }
        FieldLivenessShape::Variant { cases, .. } => {
            for field in cases.iter().flat_map(|case| &case.fields) {
                count(&field.shape, total);
            }
        }
    }
}
