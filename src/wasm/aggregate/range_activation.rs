//! Byte-range descriptors, and their bindings in functions that can re-enter.
//!
//! Each `byte_range` site owns one private global tuple that authenticates its
//! descriptor on every access. An inner activation of the same function
//! overwrites that tuple while the outer activation, or the inner one through
//! a parameter, still holds the range. A function that can reach itself
//! therefore:
//!
//! 1. saves the tuples of its own sites on entry and restores them on exit;
//! 2. validates every range it received as a parameter against the caller's
//!    tuples, before writing any, and moves it to a site of its own frame.
//!
//! Functions that cannot re-enter are emitted unchanged.
use super::*;
use crate::wasm::{local_get, local_set};
use std::collections::HashSet;

/// Wasm parameter locals and the private sites that receive their ranges.
pub(super) type Parameters = Vec<(u32, ExpressionId)>;

impl FunctionPlan {
    pub(super) fn plan_range_reentry(
        &mut self,
        program: &ResolvedProgram,
        function: &ResolvedFunction,
        frame: &mut FrameAllocator,
    ) -> Result<(), Diagnostic> {
        if self.range_scratch.is_none() || self.range_descriptors.is_empty() {
            return Ok(());
        }
        // An indirect call hides its callee, so it counts as a possible return.
        if function_value::table_plan(program)?.targets.is_empty()
            && !reaches_itself(program, function)
        {
            return Ok(());
        }
        let mut parameters = Parameters::new();
        for (index, parameter) in function.params.iter().enumerate() {
            if parameter.ty != ResolvedType::SliceU8 {
                continue;
            }
            let index = u32::try_from(index).map_err(|_| error("parameter index overflows u32"))?;
            let site = ExpressionId::from_owned(format!("{}#range", parameter.id.as_str()));
            let offset = frame.allocate(RANGE_DESCRIPTOR_SIZE, 8)?;
            if self
                .range_descriptors
                .insert(site.clone(), offset)
                .is_some()
            {
                return Err(error("duplicate byte-range parameter identity"));
            }
            parameters.push((index, site));
        }
        self.range_reentry = Some(parameters);
        Ok(())
    }
}

fn reaches_itself(program: &ResolvedProgram, function: &ResolvedFunction) -> bool {
    // Every instance of a template shares its declaration identity.
    let mut functions = HashMap::<_, Vec<_>>::new();
    for (candidate, _) in executable_functions(program) {
        functions.entry(&candidate.id).or_default().push(candidate);
    }
    let mut seen = HashSet::new();
    let mut pending = vec![&function.id];
    while let Some(id) = pending.pop() {
        for caller in functions.get(id).into_iter().flatten() {
            for expression in caller
                .requires
                .iter()
                .chain(std::iter::once(&caller.body))
                .chain(&caller.ensures)
            {
                crate::hir::visit_resolved_calls(expression, &mut |callee, _, _| {
                    if seen.insert(callee) {
                        pending.push(callee);
                    }
                });
            }
        }
        if seen.contains(&function.id) {
            return true;
        }
    }
    false
}

pub(super) struct Saved(Vec<(u32, u32)>);

impl Saved {
    pub(super) fn plan(
        plan: &mut FunctionPlan,
        bindings: Option<&RangeBindings>,
    ) -> Result<Self, Diagnostic> {
        let mut saved = Vec::new();
        if plan.range_reentry.is_none() {
            return Ok(Self(saved));
        }
        for (site, binding) in bindings.into_iter().flatten() {
            if !plan.range_descriptors.contains_key(site) {
                continue;
            }
            for global in [
                binding.ultimate_global,
                binding.offset_global,
                binding.length_global,
            ] {
                saved.push((global, plan.add_local(plan.result_out, I64)?));
            }
        }
        Ok(Self(saved))
    }

    pub(super) fn enter(&self, out: &mut Vec<u8>) {
        for (global, local) in &self.0 {
            out.push(0x23);
            write_u32(out, *global);
            local_set(out, *local);
        }
    }

    /// Runs in the shared epilogue, so failure exits restore the tuples too.
    pub(super) fn restore(&self, out: &mut Vec<u8>) {
        for (global, local) in &self.0 {
            local_get(out, *local);
            out.push(0x24);
            write_u32(out, *global);
        }
    }
}

impl Emitter<'_> {
    pub(super) fn rehome_range_parameters(&mut self) -> Result<(), Diagnostic> {
        let plan = self.plan;
        let (Some(parameters), Some(scratch)) = (&plan.range_reentry, plan.range_scratch) else {
            return Ok(());
        };
        // Two parameters may name each other's previous site, so every range is
        // validated and copied to the frame before the first tuple changes.
        for (local, site) in parameters {
            self.if_range_carrier(*local, scratch);
            self.emit_decode_validated_range_descriptor(&Value::Scalar {
                local: *local,
                ty: ResolvedType::SliceU8,
            })?;
            self.write_range_descriptor(site)?;
            self.set_range_carrier(site, *local)?;
            self.output.push(0x0b);
        }
        for (local, site) in parameters {
            self.if_range_carrier(*local, scratch);
            let descriptor = self.range_slot(site)?;
            for (offset, target) in [
                (8, scratch.ultimate),
                (16, scratch.offset),
                (24, scratch.length),
            ] {
                self.emit_pointer(Pointer {
                    local: descriptor.local,
                    offset: descriptor.offset + offset,
                });
                self.output.extend([0x29, 0x03, 0x00]);
                local_set(self.output, target);
            }
            self.bind_range(site)?;
            self.output.push(0x0b);
        }
        Ok(())
    }

    fn if_range_carrier(&mut self, local: u32, scratch: RangeScratch) {
        local_get(self.output, local);
        self.output.extend([0x42, 0x20, 0x88, 0xa7, 0x22]);
        write_u32(self.output, scratch.high_word);
        self.output.push(0x41);
        write_i64(self.output, i64::from(RANGE_DESCRIPTOR_TAG_MASK as i32));
        self.output.extend([0x71, 0x41]);
        write_i64(self.output, i64::from(RANGE_DESCRIPTOR_TAG));
        self.output.extend([0x46, 0x04, 0x40]);
    }

    fn range_slot(&self, site: &ExpressionId) -> Result<Pointer, Diagnostic> {
        let offset = self
            .plan
            .range_descriptors
            .get(site)
            .copied()
            .ok_or_else(|| error("byte range has no invocation-local descriptor slot"))?;
        Ok(Pointer {
            local: self.plan.frame_base,
            offset,
        })
    }

    fn range_binding(
        &self,
        site: &ExpressionId,
    ) -> Result<(RangeScratch, RangeBinding), Diagnostic> {
        let scratch = self
            .plan
            .range_scratch
            .ok_or_else(|| error("byte range scratch locals are absent"))?;
        let binding = self
            .range_bindings
            .and_then(|bindings| bindings.iter().find(|(candidate, _)| candidate == site))
            .map(|(_, binding)| *binding)
            .ok_or_else(|| error("byte range has no private descriptor binding"))?;
        Ok((scratch, binding))
    }

    /// Writes the scratch tuple to the frame slot of `site` and leaves the
    /// slot address in the descriptor scratch.
    pub(super) fn write_range_descriptor(&mut self, site: &ExpressionId) -> Result<(), Diagnostic> {
        let descriptor = self.range_slot(site)?;
        let (scratch, binding) = self.range_binding(site)?;
        self.emit_pointer(descriptor);
        self.output.push(0x22);
        write_u32(self.output, scratch.descriptor);
        self.output.push(0x41);
        write_i64(self.output, i64::from(binding.identity));
        self.output.extend([0x36, 0x02, 0x00]);
        self.emit_pointer(Pointer {
            local: descriptor.local,
            offset: descriptor.offset + 4,
        });
        local_get(self.output, scratch.descriptor);
        self.output.extend([0x36, 0x02, 0x00]);
        for (offset, local) in [
            (8_u32, scratch.ultimate),
            (16_u32, scratch.offset),
            (24_u32, scratch.length),
        ] {
            self.emit_pointer(Pointer {
                local: descriptor.local,
                offset: descriptor.offset + offset,
            });
            local_get(self.output, local);
            self.output.extend([0x37, 0x03, 0x00]);
        }
        Ok(())
    }

    /// Publishes the scratch tuple as the authoritative one for `site`.
    pub(super) fn bind_range(&mut self, site: &ExpressionId) -> Result<(), Diagnostic> {
        let (scratch, binding) = self.range_binding(site)?;
        for (local, global) in [
            (scratch.ultimate, binding.ultimate_global),
            (scratch.offset, binding.offset_global),
            (scratch.length, binding.length_global),
        ] {
            local_get(self.output, local);
            self.output.push(0x24);
            write_u32(self.output, global);
        }
        Ok(())
    }

    pub(super) fn set_range_carrier(
        &mut self,
        site: &ExpressionId,
        target: u32,
    ) -> Result<(), Diagnostic> {
        let (scratch, binding) = self.range_binding(site)?;
        local_get(self.output, scratch.descriptor);
        if shadow_stack::floor() != 0 {
            self.output.push(0x41);
            write_i64(self.output, i64::from(shadow_stack::floor()));
            self.output.push(0x6b);
        }
        self.output.extend([0x41, 0x03, 0x76, 0x41]); // ptr / 8
        write_i64(self.output, i64::from(RANGE_DESCRIPTOR_POINTER_MASK));
        self.output.extend([0x71, 0x41]);
        write_i64(self.output, i64::from(binding.identity << 16));
        self.output.push(0x41);
        write_i64(self.output, i64::from(RANGE_DESCRIPTOR_TAG));
        self.output.extend([0x72, 0x72, 0xad, 0x42, 0x20, 0x86]);
        local_get(self.output, scratch.length);
        self.output.push(0x84);
        local_set(self.output, target);
        Ok(())
    }
}
