//! An owning `Option` or `Result` in a record field.
//!
//! The record's frame memory holds the outcome with its tag and its payload, and
//! one liveness flag covers all of it. A seal clears the flags of the cases and
//! sets that flag, an open does the reverse from the tag. Both leave the bytes to
//! the ordinary move of the initializer or of the pattern binding.
use super::*;
use crate::cleanup_plan::{CleanupPlace, CleanupTransition, FinalizeAction, StorageId};

pub(super) fn is_sealed(ty: &ResolvedType) -> bool {
    crate::cleanup::sealed_outcome_lifecycle(ty).is_some()
}

impl Emitter<'_> {
    /// The type of a sealed field at `place`, which is a leaf of a record.
    fn sealed_type(&self, place: &CleanupPlace) -> Result<Option<ResolvedType>, Diagnostic> {
        if place.projections.is_empty() || !self.plan.cleanup_place_flags.contains_key(place) {
            return Ok(None);
        }
        let value = self.cleanup_value_at(place)?;
        Ok(is_sealed(value_type(&value)).then(|| value_type(&value).clone()))
    }

    /// Moves the authority of a transfer with a sealed end. False if it has none.
    pub(super) fn apply_sealed_transfer(
        &mut self,
        sources: &[CleanupPlace],
        destination: &CleanupPlace,
        variant: &DeclarationId,
        value: &Value,
    ) -> Result<bool, Diagnostic> {
        let sealed = self.sealed_type(destination)?;
        let opened = match sources {
            [source] => self.sealed_type(source)?,
            _ => None,
        };
        // The value of an open is the whole match, so its carrier is the binding.
        let (ty, conditional) = match (sealed, opened) {
            (None, None) => return Ok(false),
            (Some(_), Some(_)) => {
                return Err(error("sealed outcome transfer has two record fields"));
            }
            (Some(ty), None) => (ty, sources),
            (None, Some(ty)) => (ty, std::slice::from_ref(destination)),
        };
        if conditional.is_empty()
            || variant_layout(self.variant_layouts, &ty)?.variant != *variant
            || conditional.iter().any(|place| {
                !place.projections.is_empty()
                    || self.plan.cleanup_storage_types.get(&place.storage) != Some(&ty)
            })
        {
            return Err(error("sealed outcome transfer disagrees with storage"));
        }
        if std::ptr::eq(conditional, sources) {
            require_type(value_type(value), &ty, "sealed outcome")?;
            if let [source] = sources {
                self.assert_conditional_variant_liveness(source, value)?;
            } else {
                self.assert_merged_variant_liveness(sources, value)?;
            }
            self.assert_storage_flag_state(destination, false)?;
            for source in sources {
                self.set_storage_flag(source, false)?;
            }
            self.set_storage_flag(destination, true)?;
        } else {
            let carrier = self.cleanup_value_at(destination)?;
            self.assert_storage_flag_state(&sources[0], true)?;
            self.assert_variant_destination_dead(destination)?;
            self.set_storage_flag(&sources[0], false)?;
            if !self.set_variant_storage_flags_from_value(destination, &carrier)? {
                return Err(error("opened outcome has no conditional destination"));
            }
        }
        Ok(true)
    }

    /// Checks the opens of a record match before its fields are moved.
    pub(super) fn authenticate_opens(
        &mut self,
        expression: &ExpressionId,
        bindings: &BTreeSet<StorageId>,
    ) -> Result<(), Diagnostic> {
        let opens = self
            .cleanup_plan
            .blocks
            .iter()
            .filter(|block| {
                self.cleanup_plan
                    .lexical_block_in_context(self.lexical_resume, block.id)
            })
            .flat_map(|block| &block.transitions)
            .filter_map(|transition| match transition {
                CleanupTransition::TransferVariant {
                    at,
                    source,
                    destination,
                    ..
                } if at == expression && bindings.contains(&destination.storage) => {
                    Some((source.clone(), destination.clone()))
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        for (source, destination) in opens {
            if self.sealed_type(&source)?.is_none() {
                return Err(error("record match opens a field that is not an outcome"));
            }
            self.assert_storage_flag_state(&source, true)?;
            self.assert_variant_destination_dead(&destination)?;
        }
        Ok(())
    }

    /// Releases the payload of the case that the tag names, if it owns one.
    pub(super) fn emit_sealed_cleanup(
        &mut self,
        action: &FinalizeAction,
    ) -> Result<(), Diagnostic> {
        let Value::Aggregate { pointer, ty } = self.cleanup_value_at(&action.source)? else {
            return Err(error(
                "sealed outcome cleanup leaf is not aggregate storage",
            ));
        };
        if !is_sealed(&ty) {
            return Err(error(
                "sealed outcome finalizer type disagrees with lifecycle",
            ));
        }
        let layout = variant_layout(self.variant_layouts, &ty)?;
        let flag = *self
            .plan
            .cleanup_flags
            .get(&action.guard_flag)
            .ok_or_else(|| error("sealed outcome finalizer lacks its liveness flag"))?;
        self.output.push(0x20);
        write_u32(self.output, flag);
        self.output.extend([0x04, 0x40]);
        self.emit_pointer(pointer);
        self.output.extend([0x28, 0x02, 0x00, 0x41]);
        write_i64(
            self.output,
            i64::try_from(layout.cases.len())
                .map_err(|_| error("sealed outcome case count overflows i64"))?,
        );
        self.output.push(0x4f);
        self.trap_if();
        for case in &layout.cases {
            for field in &case.fields {
                if !matches!(field.ty, ResolvedType::Bytes | ResolvedType::String) {
                    continue;
                }
                let payload = value_at(
                    Pointer {
                        local: pointer.local,
                        offset: pointer
                            .offset
                            .checked_add(layout.payload_offset)
                            .and_then(|offset| offset.checked_add(field.offset))
                            .ok_or_else(|| error("sealed outcome payload pointer overflows"))?,
                    },
                    field.ty.clone(),
                    self.program,
                )?;
                self.emit_pointer(pointer);
                self.output.extend([0x28, 0x02, 0x00, 0x41]);
                write_i64(self.output, i64::from(case.tag));
                self.output.extend([0x46, 0x04, 0x40]);
                let drop = self.text_drop_function();
                self.get_scalar(&payload);
                if field.ty == ResolvedType::String {
                    let carrier = self
                        .plan
                        .string_cleanup_carrier
                        .ok_or_else(|| error("sealed text has no Wasm cleanup carrier"))?;
                    self.output.push(0x21);
                    write_u32(self.output, carrier);
                    owned_strings::emit_drop(self.output, drop, carrier);
                } else {
                    self.output.push(0x10);
                    write_u32(self.output, drop);
                }
                self.output.push(0x0b);
            }
        }
        self.fill(pointer, 0, layout.size);
        self.semantic_cleanup_event(action.guard_flag.0)?;
        self.output.extend([0x41, 0x00, 0x21]);
        write_u32(self.output, flag);
        self.output.push(0x0b);
        Ok(())
    }
}

#[cfg(test)]
mod tests;
