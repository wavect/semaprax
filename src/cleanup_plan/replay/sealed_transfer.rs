//! Moving an owning `Option` or `Result` into a record field and out of it.
//!
//! A variable tracks the leaves of each case. A record field is one sealed leaf
//! that is live for every case, a payload-free one included. Such a transfer
//! therefore changes the number of leaves, which no other transfer may do.
use super::*;

enum Direction {
    Seal,
    Open,
}

fn is_sealed(place: &CleanupPlace, flags: &[LivenessFlagId], leaves: &Leaves) -> bool {
    matches!(flags, [flag] if !place.projections.is_empty()
        && leaves[flag].place == *place
        && leaves[flag].lifecycle.as_str() == crate::cleanup::VARIANT_DROP_LIFECYCLE_ID)
}

/// Exactly one end is a sealed field; two of them move like any other leaf.
fn direction(
    (source, source_flags): (&CleanupPlace, &[LivenessFlagId]),
    (destination, destination_flags): (&CleanupPlace, &[LivenessFlagId]),
    leaves: &Leaves,
) -> Option<Direction> {
    match (
        is_sealed(source, source_flags, leaves),
        is_sealed(destination, destination_flags, leaves),
    ) {
        (false, true) => Some(Direction::Seal),
        (true, false) => Some(Direction::Open),
        _ => None,
    }
}

/// Whether both ends of a variant transfer can hold the same value.
pub(super) fn ends_agree(
    program: &dyn crate::cleanup::ReplayContext,
    function: &ResolvedFunction,
    source: (&CleanupPlace, &[LivenessFlagId]),
    destination: (&CleanupPlace, &[LivenessFlagId]),
    variant: &DeclarationId,
    leaves: &Leaves,
    budget: &mut ReplayBudget,
) -> Result<bool, Diagnostic> {
    let slots = &function.cleanup_plan.slots;
    let (sealed, whole) = match direction(source, destination, leaves) {
        None => {
            return Ok(source.1.len() == destination.1.len()
                && slots
                    .iter()
                    .filter(|slot| {
                        slot.storage == source.0.storage || slot.storage == destination.0.storage
                    })
                    .all(|slot| {
                        matches!(&slot.ty, ResolvedType::Nominal { declaration, .. }
                            if declaration == variant)
                    }))
        }
        Some(Direction::Seal) => (destination.0, source.0),
        Some(Direction::Open) => (source.0, destination.0),
    };
    let slot_type = |place: &CleanupPlace| {
        slots
            .iter()
            .find(|slot| slot.storage == place.storage)
            .map(|slot| &slot.ty)
    };
    let (Some(outcome), Some(record)) = (slot_type(whole), slot_type(sealed)) else {
        return Ok(false);
    };
    if !whole.projections.is_empty()
        || !matches!(outcome, ResolvedType::Nominal { declaration, .. } if declaration == variant)
        || crate::cleanup::sealed_outcome_lifecycle(outcome).is_none()
    {
        return Ok(false);
    }
    budget.charge(function, sealed.projections.len(), "sealed outcome field")?;
    let mut held = std::borrow::Cow::Borrowed(record);
    for projection in &sealed.projections {
        let ResolvedType::Nominal {
            declaration,
            arguments,
        } = held.as_ref()
        else {
            return Ok(false);
        };
        let Some(field) = program
            .declarations()
            .record_fields(declaration)
            .and_then(|fields| fields.iter().find(|field| field.id == *projection))
        else {
            return Ok(false);
        };
        let ty = ordinary_inventory::substitute::substitute_type(
            &field.ty,
            declaration,
            arguments,
            function,
            budget,
        )?;
        held = std::borrow::Cow::Owned(ty);
    }
    Ok(held.as_ref() == outcome)
}

/// Replays the transfer when exactly one end is a sealed field.
pub(super) fn replay(
    program: &dyn crate::cleanup::ReplayContext,
    function: &ResolvedFunction,
    state: &mut PathState,
    (source, destination): (&CleanupPlace, &CleanupPlace),
    variant: &DeclarationId,
    storage: &BTreeSet<StorageId>,
    leaves: &Leaves,
) -> Result<bool, Diagnostic> {
    let source_flags = validate_place(function, source, storage, leaves)?;
    let destination_flags = validate_place(function, destination, storage, leaves)?;
    let Some(direction) = direction(
        (source, &source_flags),
        (destination, &destination_flags),
        leaves,
    ) else {
        return Ok(false);
    };
    if destination_flags.iter().any(|flag| {
        state.live_order.contains(flag)
            || state
                .conditional_variants
                .iter()
                .any(|entry| entry.cases.iter().any(|(_, flags)| flags.contains(flag)))
    }) || state
        .conditional_variants
        .iter()
        .any(|entry| entry.root == *destination)
    {
        return Err(replay_error(
            function,
            "outcome transfer initializes a live cleanup place",
        ));
    }
    match direction {
        Direction::Seal => {
            if !state
                .conditional_variants
                .iter()
                .any(|entry| entry.root == *source)
            {
                materialize_constructed_variant(
                    program, function, state, source, variant, storage, leaves,
                )?;
            }
            let index = state
                .conditional_variants
                .iter()
                .position(|entry| entry.root == *source && entry.variant == *variant)
                .ok_or_else(|| {
                    replay_error(
                        function,
                        "sealed outcome has another variant than its source",
                    )
                })?;
            state.conditional_variants.remove(index);
            state.live_order.extend(destination_flags);
        }
        Direction::Open => {
            if !state.live_order.contains(&source_flags[0]) {
                return Err(replay_error(
                    function,
                    "opened outcome reads a dead record field",
                ));
            }
            let slot = function
                .cleanup_plan
                .slots
                .iter()
                .find(|slot| slot.storage == destination.storage);
            let Some(FieldLivenessShape::Variant { cases, .. }) =
                slot.map(|slot| &slot.field_liveness_shape)
            else {
                return Err(replay_error(
                    function,
                    "opened outcome has no conditional destination",
                ));
            };
            let cases = cases
                .iter()
                .map(|case| {
                    let prefix = destination.projected(case.case.clone()).projections;
                    let flags = destination_flags
                        .iter()
                        .filter(|flag| leaves[flag].place.projections.starts_with(&prefix))
                        .copied()
                        .collect();
                    (case.case.clone(), flags)
                })
                .collect();
            state.live_order.retain(|flag| *flag != source_flags[0]);
            state.conditional_variants.push(ReplayConditionalVariant {
                root: destination.clone(),
                variant: variant.clone(),
                cases,
            });
        }
    }
    Ok(true)
}

#[cfg(test)]
mod tests;
