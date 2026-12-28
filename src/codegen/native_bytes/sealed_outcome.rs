//! An owning `Option` or `Result` as one owner in a record field.
//!
//! A variable tracks a leaf for each case. A field is one struct that is live
//! for every case, and its tag alone says what the struct owns.
use super::*;
use crate::hir::{DeclarationIndex, ResolvedType};
use crate::variant_layout::VariantLayoutCache;

/// The declarations and the layouts that name the type of a field.
pub(in crate::codegen) type OutcomeLayouts<'a> = (&'a DeclarationIndex, &'a VariantLayoutCache);

/// The layout of the outcome at `place`, a path of record fields from `root`.
pub(super) fn layout(
    layouts: Option<OutcomeLayouts<'_>>,
    root: &ResolvedType,
    place: &CleanupPlace,
) -> Result<VariantLayout, Diagnostic> {
    let (declarations, layouts) = layouts
        .ok_or_else(|| error("an owning outcome in a record field has no native cleanup"))?;
    let mut ty = root.clone();
    for id in &place.projections {
        let ResolvedType::Nominal {
            declaration,
            arguments,
        } = &ty
        else {
            return Err(error("an owning outcome is outside a record field"));
        };
        let field = declarations
            .record_fields(declaration)
            .and_then(|fields| fields.iter().find(|field| field.id == *id))
            .ok_or_else(|| error("an owning outcome is outside a record field"))?;
        ty = crate::hir::substitute_type(&field.ty, declaration, arguments)?;
    }
    if place.projections.is_empty() || crate::cleanup::sealed_outcome_lifecycle(&ty).is_none() {
        return Err(error("a sealed cleanup leaf is no owning outcome"));
    }
    layouts.layout(&ty).cloned()
}

impl NativeBytesPlan {
    /// The C of the move between a variable and a record field, or `None` when
    /// neither end is such a field.
    pub(super) fn sealed_transfer(
        &self,
        source: &CleanupPlace,
        destination: &CleanupPlace,
        carrier: &str,
        layout: &VariantLayout,
    ) -> Result<Option<String>, Diagnostic> {
        match (self.outcomes.get(source), self.outcomes.get(destination)) {
            (None, None) => Ok(None),
            (None, Some(field)) if field == layout => {
                self.seal(source, destination, carrier, layout).map(Some)
            }
            (Some(field), None) if field == layout => {
                self.open(source, destination, layout).map(Some)
            }
            _ => Err(error("a sealed outcome changes its type")),
        }
    }

    /// `carrier` holds the tag and the Copy payload, the plan slots the owners.
    fn seal(
        &self,
        source: &CleanupPlace,
        destination: &CleanupPlace,
        carrier: &str,
        layout: &VariantLayout,
    ) -> Result<String, Diagnostic> {
        if !source.projections.is_empty() {
            return Err(error("only a whole outcome moves into a record field"));
        }
        let field = &self.slots[destination];
        Ok(format!(
            "if ({flag}) spx_runtime_invariant_failure(\"sealed outcome field is already live\");\n{value} = {carrier};\n{owners}{flag} = true;\n",
            flag = field.flag,
            value = field.value,
            owners =
                self.materialize_variant_carrier(&source.storage, &field.value, carrier, layout)?,
        ))
    }

    fn open(
        &self,
        source: &CleanupPlace,
        destination: &CleanupPlace,
        layout: &VariantLayout,
    ) -> Result<String, Diagnostic> {
        if !destination.projections.is_empty() {
            return Err(error("a sealed outcome opens into a whole variable only"));
        }
        let field = &self.slots[source];
        Ok(format!(
            "if (!{flag}) spx_runtime_invariant_failure(\"opened outcome field is dead\");\n{owners}{flag} = false;\n",
            flag = field.flag,
            owners = self.initialize_variant_leaves(destination, &field.value, layout)?,
        ))
    }

    /// Moves the owners of the active case of `carrier` into the leaves of a
    /// whole variable.
    pub(super) fn initialize_variant_leaves(
        &self,
        destination: &CleanupPlace,
        carrier: &str,
        layout: &VariantLayout,
    ) -> Result<String, Diagnostic> {
        let mut output = format!(
            "if (({carrier}).spx_tag >= UINT32_C({})) spx_runtime_invariant_failure(\"invalid owned variant result tag\");\n",
            layout.cases.len()
        );
        for place in self.leaves_under(destination)? {
            let [case_id, field_id, ..] = place.projections.as_slice() else {
                return Err(error(
                    "owned variant result Bytes leaf is not case-qualified",
                ));
            };
            let case = layout
                .case(case_id)
                .ok_or_else(|| error("owned variant result case disagrees with layout"))?;
            if case.field(field_id).is_none() {
                return Err(error("owned variant result field disagrees with layout"));
            }
            let slot = &self.slots[place];
            output.push_str(&format!(
                "if (({carrier}).spx_tag == UINT32_C({})) {{\n    if ({}) spx_runtime_invariant_failure(\"owned variant result leaf already live\");\n    {} = {};\n    {} = true;\n}} else if ({}) spx_runtime_invariant_failure(\"inactive owned variant result leaf is live\");\n",
                case.tag,
                slot.flag,
                slot.value,
                slot.kind.move_call(&format!("(({carrier}).spx_payload.{}.{})",c_case_symbol(case_id),nested_owned::variant_field_path(case, &place.projections[1..])?)),
                slot.flag,
                slot.flag,
            ));
        }
        Ok(output)
    }

    /// The fields of `transitions` that open into the variables of a match.
    pub(super) fn open_all<'a>(
        &self,
        transitions: impl Iterator<Item = &'a CleanupTransition>,
    ) -> Result<String, Diagnostic> {
        let mut output = String::new();
        for transition in transitions {
            let CleanupTransition::TransferVariant {
                source,
                destination,
                variant,
                ..
            } = transition
            else {
                continue;
            };
            let layout = self
                .outcomes
                .get(source)
                .filter(|layout| layout.variant == *variant)
                .ok_or_else(|| error("a record match opens no sealed outcome"))?;
            output.push_str(&self.open(source, destination, layout)?);
        }
        Ok(output)
    }

    /// The field that a record match opened into `storage`. It is no owner any
    /// more and still holds the tag and the Copy payload.
    pub(in crate::codegen) fn opened_outcome(&self, storage: &StorageId) -> Option<&str> {
        self.transitions
            .all()
            .find_map(|transition| match transition {
                CleanupTransition::TransferVariant {
                    source,
                    destination,
                    ..
                } if destination.storage == *storage && self.outcomes.contains_key(source) => {
                    Some(self.slots[source].value.as_str())
                }
                _ => None,
            })
    }
}

#[cfg(test)]
mod tests;
