//! An owned format parameter has one unprojected String slot. Both maps
//! derive their order from (call, ordinal, value expression, projections).
//! All keys with the same first two coordinates are therefore consecutive.
use super::*;
use crate::hir::{OwnershipMode, ResolvedExpr, ResolvedType};

fn unique<'a, K: Ord, V>(
    map: &'a BTreeMap<K, V>,
    key: &K,
    same_parameter: impl Fn(&K) -> bool,
) -> Option<&'a V> {
    let mut suffix = map.range::<K, _>(key..);
    let (found, value) = suffix.next()?;
    if found != key
        || suffix.next().is_some_and(|(next, _)| same_parameter(next))
        || map
            .range::<K, _>(..key)
            .next_back()
            .is_some_and(|(prev, _)| same_parameter(prev))
    {
        return None;
    }
    Some(value)
}

impl<'a> NativeBytesView<'a> {
    pub(in crate::codegen) fn format_epoch(
        &self,
        call: &ExpressionId,
        index: usize,
        argument: &ResolvedExpr,
    ) -> Result<(&'a CleanupPlace, &'a str, &'a str), Diagnostic> {
        if argument.ty != ResolvedType::String
            || argument.ownership != OwnershipMode::Own
            || index >= crate::literal_format::MAX_FIELDS
        {
            return Err(error("literal format requires an owned String argument"));
        }
        let parameter_index = index as u32;
        let storage = StorageId::CallArgument {
            call: call.clone(),
            parameter_index,
            value_expression: argument.id.clone(),
        };
        let same = |other: &StorageId| {
            matches!(other,
            StorageId::CallArgument { call: owner, parameter_index: ordinal, .. }
            if owner == call && *ordinal == parameter_index)
        };
        let invalid = || error("literal format requires one exact String epoch");
        let leaves = unique(&self.plan.storage_leaves, &storage, same).ok_or_else(invalid)?;
        let [place] = leaves.as_slice() else {
            return Err(invalid());
        };
        if place.storage != storage || !place.projections.is_empty() {
            return Err(invalid());
        }
        let slot =
            unique(&self.plan.slots, place, |other| same(&other.storage)).ok_or_else(invalid)?;
        if slot.kind != OwnedLeafKind::String || slot.place != *place {
            return Err(invalid());
        }
        Ok((place, &slot.value, &slot.flag))
    }
}

#[cfg(test)]
mod tests;
