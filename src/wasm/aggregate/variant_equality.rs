//! Equality and case-tag tests over planned Copy aggregates. The `i32` case
//! tag of a variant sits at offset zero: payload-free variant equality compares
//! two tags, structural equality also compares the fields of the active case,
//! and an or-pattern arm over payload-free cases tests one tag against each
//! alternative.

use super::*;

/// The value of a field `offset` bytes behind `pointer`.
fn field_at(
    program: &ResolvedProgram,
    pointer: Pointer,
    offset: u32,
    ty: &ResolvedType,
) -> Result<Value, Diagnostic> {
    let offset = pointer
        .offset
        .checked_add(offset)
        .ok_or_else(|| error("equality field pointer overflows u32"))?;
    let local = pointer.local;
    value_at(Pointer { local, offset }, ty.clone(), program)
}

impl Emitter<'_> {
    /// Both operands are complete in planned slots of their own.
    pub(super) fn emit_structural_equality(
        &mut self,
        op: BinaryOp,
        left: &Value,
        right: &Value,
        destination: u32,
    ) -> Result<(), Diagnostic> {
        require_type(
            value_type(left),
            value_type(right),
            "aggregate equality operands",
        )?;
        if !self.program.is_structural_copy(value_type(left)) {
            return Err(error(
                "aggregate equality is outside structural Copy equality v1",
            ));
        }
        self.push_structural_test(left, right)?;
        if op == BinaryOp::Ne {
            self.output.push(0x45);
        }
        self.output.push(0x21);
        write_u32(self.output, destination);
        Ok(())
    }

    /// Leaves one `i32` truth value on the stack. `is_structural_copy` bounds
    /// the recursion and the code size. No branch leaves the blocks it opens.
    fn push_structural_test(&mut self, left: &Value, right: &Value) -> Result<(), Diagnostic> {
        let (Value::Aggregate { pointer: a, ty }, Value::Aggregate { pointer: b, .. }) =
            (left, right)
        else {
            self.get_scalar(left);
            self.get_scalar(right);
            self.output.push(match value_type(left) {
                ResolvedType::I64 | ResolvedType::Usize => 0x51,
                ResolvedType::F32 => 0x5b,
                ResolvedType::F64 => 0x61,
                _ => 0x46,
            });
            return Ok(());
        };
        let (a, b) = (*a, *b);
        if is_record(self.program, ty)? {
            self.output.extend([0x41, 0x01]);
            for field in &layout(self.program, ty)?.fields {
                if field.size != 0 {
                    let left = field_at(self.program, a, field.offset, &field.ty)?;
                    let right = field_at(self.program, b, field.offset, &field.ty)?;
                    self.push_structural_test(&left, &right)?;
                    self.output.push(0x71); // i32.and
                }
            }
            return Ok(());
        }
        for pointer in [a, b] {
            self.emit_pointer(pointer);
            self.output.extend([0x28, 0x02, 0x00]);
        }
        self.output.push(0x46);
        if self.program.is_payload_free_variant(ty) {
            return Ok(());
        }
        // if (result i32): equal tags, so one case selects both payloads.
        let variant = variant_layout(self.variant_layouts, ty)?;
        self.output.extend([0x04, 0x7f, 0x41, 0x01]);
        for case in &variant.cases {
            if case.fields.iter().all(|field| field.size == 0) {
                continue;
            }
            self.emit_pointer(a);
            self.output.extend([0x28, 0x02, 0x00, 0x41]);
            write_i64(self.output, i64::from(case.tag));
            self.output.extend([0x46, 0x04, 0x7f, 0x41, 0x01]);
            for field in case.fields.iter().filter(|field| field.size != 0) {
                let offset = variant
                    .payload_offset
                    .checked_add(field.offset)
                    .ok_or_else(|| error("equality payload offset overflows u32"))?;
                let left = field_at(self.program, a, offset, &field.ty)?;
                let right = field_at(self.program, b, offset, &field.ty)?;
                self.push_structural_test(&left, &right)?;
                self.output.push(0x71);
            }
            // An inactive case cannot differ.
            self.output.extend([0x05, 0x41, 0x01, 0x0b, 0x71]);
        }
        self.output.extend([0x05, 0x41, 0x00, 0x0b]);
        Ok(())
    }

    pub(super) fn emit_case_equality(
        &mut self,
        op: BinaryOp,
        left: &Value,
        right: &Value,
        destination: u32,
    ) -> Result<(), Diagnostic> {
        require_type(
            value_type(left),
            value_type(right),
            "variant equality operands",
        )?;
        for operand in [left, right] {
            let Value::Aggregate { pointer, .. } = operand else {
                return Err(error("variant equality operand is not a planned aggregate"));
            };
            self.emit_pointer(*pointer);
            self.output.extend([0x28, 0x02, 0x00]);
        }
        // i32.eq / i32.ne, then local.set the bool destination.
        self.output
            .push(if op == BinaryOp::Eq { 0x46 } else { 0x47 });
        self.output.push(0x21);
        write_u32(self.output, destination);
        Ok(())
    }

    /// Emits one or-pattern arm of a plain value variant match: the disjunction
    /// of its case tests guards the arm value, and the remaining arms follow
    /// in the `else` branch exactly as after a single-case arm.
    pub(super) fn emit_case_or_arm(
        &mut self,
        emission: &VariantMatchEmission<'_>,
        index: usize,
        alternatives: &[crate::hir::ResolvedMatchPattern],
    ) -> Result<(), Diagnostic> {
        if emission.mode != crate::hir::ResolvedMatchMode::Value {
            return Err(error("or-pattern arm requires a plain value variant match"));
        }
        for (position, alternative) in alternatives.iter().enumerate() {
            let crate::hir::ResolvedMatchPattern::Variant {
                variant,
                case,
                fields,
            } = alternative
            else {
                return Err(error("or-pattern alternative is not a case pattern"));
            };
            let case_layout = emission
                .layout
                .case(case)
                .filter(|_| *variant == emission.layout.variant && fields.is_empty())
                .ok_or_else(|| error(format!("or-pattern references foreign case `{case}`")))?;
            let tag = i64::from(case_layout.tag);
            self.emit_pointer(emission.scrutinee);
            // i32.load the tag, i32.const the case, i32.eq; i32.or folds the
            // alternatives after the first.
            self.output.extend([0x28, 0x02, 0x00, 0x41]);
            write_i64(self.output, tag);
            self.output.push(0x46);
            if position != 0 {
                self.output.push(0x72);
            }
        }
        self.output.extend([0x04, 0x40]);
        self.control_depth += 1;
        let saved = self.bindings.clone();
        let value = self.emit_expr(&emission.arms[index].value)?;
        self.copy_value(emission.destination, &value, "or-pattern match arm result")?;
        self.bindings = saved;
        self.output.push(0x05);
        self.emit_match_arms(emission, index + 1)?;
        self.control_depth -= 1;
        self.output.push(0x0b);
        Ok(())
    }
}
