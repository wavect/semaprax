//! Shared aggregate result lowering for total byte-slice and borrowed-str reads.
use super::*;

impl Emitter<'_> {
    pub(super) fn emit_indexed_byte_get(
        &mut self,
        expr: &ResolvedExpr,
        values: &[Value],
    ) -> Result<Value, Diagnostic> {
        let pointer = self.plan.expr_pointer(expr)?;
        let layout = variant_layout(self.variant_layouts, &expr.ty)?;
        let none = layout
            .case(&crate::hir::DeclarationId::compiler(
                crate::hir::CompilerDeclaration::OptionNone,
            ))
            .ok_or_else(|| error("Option<u8> layout has no None case"))?;
        let some_id =
            crate::hir::DeclarationId::compiler(crate::hir::CompilerDeclaration::OptionSome);
        let some = layout
            .case(&some_id)
            .ok_or_else(|| error("Option<u8> layout has no Some case"))?;
        let field = some
            .field(&crate::hir::DeclarationId::compiler(
                crate::hir::CompilerDeclaration::OptionSomeValue,
            ))
            .ok_or_else(|| error("Option<u8> layout has no Some payload"))?;
        self.emit_pointer(pointer);
        self.output.extend([0x41, 0x00, 0x41]);
        write_i64(self.output, i64::from(layout.size));
        self.output.extend([0xfc, 0x0b, 0x00]);
        self.get_scalar(&values[0]);
        self.get_scalar(&values[1]);
        self.output.push(0x10);
        let function = self.byte_get_function();
        write_u32(self.output, function);
        self.output.extend([0x22]);
        write_u32(self.output, self.plan.status);
        self.output.extend([0x41, 0x00, 0x4e, 0x04, 0x40]);
        self.emit_pointer(Pointer {
            local: pointer.local,
            offset: pointer.offset + layout.payload_offset + field.offset,
        });
        self.output.push(0x20);
        write_u32(self.output, self.plan.status);
        self.output.extend([0x3a, 0x00, 0x00]);
        self.emit_pointer(pointer);
        self.output.push(0x41);
        write_i64(self.output, i64::from(some.tag));
        self.output.extend([0x36, 0x02, 0x00, 0x05]);
        self.emit_pointer(pointer);
        self.output.push(0x41);
        write_i64(self.output, i64::from(none.tag));
        self.output.extend([0x36, 0x02, 0x00, 0x0b]);
        self.output.extend([0x41, 0x00, 0x21]);
        write_u32(self.output, self.plan.status);
        Ok(Value::Aggregate {
            pointer,
            ty: expr.ty.clone(),
        })
    }
    /// `str_char_at`: decode one scalar through at most four authenticated byte
    /// reads. The view is valid UTF-8, so only the first byte needs a check.
    pub(super) fn emit_str_char_at(
        &mut self,
        expr: &ResolvedExpr,
        values: &[Value],
    ) -> Result<Value, Diagnostic> {
        // A standalone String view is an arena token that its import checks.
        if !self.standalone_strings {
            self.validate_byte_slice(&values[0]);
        }
        let local = self.plan.expr_scalar(expr)?;
        let lead = self.plan.status;
        self.emit_view_byte(values, 0);
        self.output.push(0x22); // local.tee
        write_u32(self.output, lead);
        self.output.extend([0x41, 0x00, 0x48]); // past the end: i32.lt_s 0
        self.emit_lead_bits(lead, 0xc0);
        self.output.push(0x41);
        write_i64(self.output, 0x80);
        self.output.extend([0x46, 0x72]); // inside a scalar: i32.eq; i32.or
        let saved = self.failure_expression.replace(expr.id.clone());
        let result = self.fail_if(crate::wasm::numeric_conversions::OUT_OF_RANGE_STATUS);
        self.failure_expression = saved;
        result?;
        self.emit_lead_bits(lead, 0x7f);
        self.output.push(0x21);
        write_u32(self.output, local);
        for (offset, least) in [(1, 0xc0), (2, 0xe0), (3, 0xf0)] {
            self.output.push(0x20);
            write_u32(self.output, lead);
            self.output.push(0x41);
            write_i64(self.output, least);
            self.output.extend([0x4e, 0x04, 0x40]); // i32.ge_s; if
            if offset == 1 {
                self.emit_lead_bits(lead, 0x1f);
            } else {
                self.output.push(0x20);
                write_u32(self.output, local);
            }
            self.output.extend([0x41, 0x06, 0x74]); // i32.shl 6
            self.emit_view_byte(values, offset);
            self.output.extend([0x41, 0x3f, 0x71, 0x72, 0x21]); // i32.and 63; i32.or
            write_u32(self.output, local);
        }
        // Four-byte lead 0b11110xxx left its marker bit above the scalar.
        self.output.push(0x20);
        write_u32(self.output, local);
        self.output.push(0x41);
        write_i64(self.output, 0x1f_ffff);
        self.output.extend([0x71, 0x21]);
        write_u32(self.output, local);
        self.output.extend([0x0b, 0x0b, 0x0b, 0x41, 0x00, 0x21]);
        write_u32(self.output, lead);
        Ok(Value::Scalar {
            local,
            ty: expr.ty.clone(),
        })
    }

    fn emit_lead_bits(&mut self, lead: u32, mask: i64) {
        self.output.push(0x20);
        write_u32(self.output, lead);
        self.output.push(0x41);
        write_i64(self.output, mask);
        self.output.push(0x71);
    }

    /// The byte `offset` places after the index operand, or -1 past the end.
    fn emit_view_byte(&mut self, values: &[Value], offset: i64) {
        self.get_scalar(&values[0]);
        self.get_scalar(&values[1]);
        if offset > 0 {
            self.output.push(0x42);
            write_i64(self.output, offset);
            self.output.push(0x7c);
        }
        self.output.push(0x10);
        let function = self.byte_get_function();
        write_u32(self.output, function);
    }

    pub(super) fn emit_prefix_class(
        &mut self,
        expr: &ResolvedExpr,
        values: &[Value],
    ) -> Result<Value, Diagnostic> {
        self.get_scalar(&values[0]);
        self.output.push(0x10);
        let function = self.byte_view_function();
        write_u32(self.output, function);
        self.output.push(0x1a);
        let local = self.plan.expr_scalar(expr)?;
        self.output.extend([0x42, 0x00, 0x21]);
        write_u32(self.output, local);
        self.output.extend([0x02, 0x40, 0x03, 0x40, 0x20]);
        write_u32(self.output, local);
        self.get_scalar(&values[2]);
        self.output.extend([0x5a, 0x0d, 0x01]);
        self.get_scalar(&values[1]);
        self.output.push(0x20);
        write_u32(self.output, local);
        self.output.push(0x7c);
        self.get_scalar(&values[0]);
        self.output.push(0x10);
        let function = self.byte_view_function();
        write_u32(self.output, function);
        self.output.extend([0xa7, 0xad, 0x5a, 0x0d, 0x01]);
        self.get_scalar(&values[0]);
        self.get_scalar(&values[1]);
        self.output.push(0x20);
        write_u32(self.output, local);
        self.output.extend([0x7c, 0x10]);
        let function = self.byte_get_function();
        write_u32(self.output, function);
        self.output.push(0x21);
        write_u32(self.output, self.plan.status);
        for (argument, comparison) in [(3, 0x49), (4, 0x4b), (5, 0x46), (6, 0x46)] {
            self.output.push(0x20);
            write_u32(self.output, self.plan.status);
            self.get_scalar(&values[argument]);
            self.output.push(comparison);
            self.output.extend([0x0d, 0x01]);
        }
        self.output.push(0x20);
        write_u32(self.output, local);
        self.output.extend([0x42, 0x01, 0x7c, 0x21]);
        write_u32(self.output, local);
        self.output
            .extend([0x0c, 0x00, 0x0b, 0x0b, 0x41, 0x00, 0x21]);
        write_u32(self.output, self.plan.status);
        Ok(Value::Scalar {
            local,
            ty: ResolvedType::Usize,
        })
    }
    pub(super) fn emit_zero_prefix(
        &mut self,
        expr: &ResolvedExpr,
        values: &[Value],
    ) -> Result<Value, Diagnostic> {
        let local = self.plan.expr_scalar(expr)?;
        self.output.extend([0x42, 0x00, 0x21]);
        write_u32(self.output, local);
        self.output.extend([0x02, 0x40, 0x03, 0x40, 0x20]);
        write_u32(self.output, local);
        self.get_scalar(&values[0]);
        self.output.push(0x10);
        let function = self.byte_view_function();
        write_u32(self.output, function);
        self.output.extend([0xa7, 0xad, 0x5a, 0x0d, 0x01]);
        self.get_scalar(&values[0]);
        self.output.push(0x20);
        write_u32(self.output, local);
        self.output.push(0x10);
        let function = self.byte_get_function();
        write_u32(self.output, function);
        self.output.extend([0x41, 0x00, 0x47, 0x0d, 0x01, 0x20]);
        write_u32(self.output, local);
        self.output.extend([0x42, 0x01, 0x7c, 0x21]);
        write_u32(self.output, local);
        self.output.extend([0x0c, 0x00, 0x0b, 0x0b]);
        Ok(Value::Scalar {
            local,
            ty: ResolvedType::Usize,
        })
    }
    pub(super) fn emit_indexed_word_get(
        &mut self,
        expr: &ResolvedExpr,
        values: &[Value],
    ) -> Result<Value, Diagnostic> {
        let pointer = self.plan.expr_pointer(expr)?;
        let layout = variant_layout(self.variant_layouts, &expr.ty)?;
        let none = layout
            .case(&crate::hir::DeclarationId::compiler(
                crate::hir::CompilerDeclaration::OptionNone,
            ))
            .ok_or_else(|| error("byte_read_le Option has no None case"))?;
        let some = layout
            .case(&crate::hir::DeclarationId::compiler(
                crate::hir::CompilerDeclaration::OptionSome,
            ))
            .ok_or_else(|| error("byte_read_le Option has no Some case"))?;
        let field = some
            .field(&crate::hir::DeclarationId::compiler(
                crate::hir::CompilerDeclaration::OptionSomeValue,
            ))
            .ok_or_else(|| error("byte_read_le Option has no Some payload"))?;
        if field.ty != ResolvedType::Usize {
            return Err(error("byte_read_le Option payload is not usize"));
        }
        let payload = Pointer {
            local: pointer.local,
            offset: pointer.offset + layout.payload_offset + field.offset,
        };
        self.emit_pointer(pointer);
        self.output.extend([0x41, 0x00, 0x41]);
        write_i64(self.output, i64::from(layout.size));
        self.output.extend([0xfc, 0x0b, 0x00]);
        self.emit_pointer(pointer);
        self.output.push(0x41);
        write_i64(self.output, i64::from(none.tag));
        self.output.extend([0x36, 0x02, 0x00]);
        self.get_scalar(&values[0]);
        self.output.push(0x10);
        let function = self.byte_view_function();
        write_u32(self.output, function);
        self.output.extend([0xa7, 0x21]);
        write_u32(self.output, self.plan.status);
        self.get_scalar(&values[2]);
        self.output.push(0x42);
        write_i64(self.output, 1);
        self.output.push(0x5a);
        self.get_scalar(&values[2]);
        self.output.push(0x42);
        write_i64(self.output, 8);
        self.output.extend([0x58, 0x71]);
        self.get_scalar(&values[1]);
        self.output.push(0x20);
        write_u32(self.output, self.plan.status);
        self.output.extend([0xad, 0x58, 0x71, 0x04, 0x40]);
        self.get_scalar(&values[2]);
        self.output.push(0x20);
        write_u32(self.output, self.plan.status);
        self.output.push(0xad);
        self.get_scalar(&values[1]);
        self.output.extend([0x7d, 0x58, 0x04, 0x40]);
        self.emit_pointer(pointer);
        self.output.push(0x41);
        write_i64(self.output, i64::from(some.tag));
        self.output.extend([0x36, 0x02, 0x00]);
        for byte in 0..8 {
            self.get_scalar(&values[2]);
            self.output.push(0x42);
            write_i64(self.output, byte);
            self.output.push(0x56);
            self.emit_pointer(pointer);
            self.output.extend([0x28, 0x02, 0x00, 0x41]);
            write_i64(self.output, i64::from(some.tag));
            self.output.extend([0x46, 0x71, 0x04, 0x40]);
            self.get_scalar(&values[0]);
            self.get_scalar(&values[1]);
            self.output.push(0x42);
            write_i64(self.output, byte);
            self.output.extend([0x7c, 0x10]);
            let function = self.byte_get_function();
            write_u32(self.output, function);
            self.output.push(0x22);
            write_u32(self.output, self.plan.status);
            self.output.extend([0x41, 0x00, 0x4e, 0x04, 0x40]);
            self.emit_pointer(payload);
            self.emit_pointer(payload);
            self.output.extend([0x29, 0x00, 0x00, 0x20]);
            write_u32(self.output, self.plan.status);
            self.output.extend([0xad, 0x42]);
            write_i64(self.output, byte * 8);
            self.output.extend([0x86, 0x84, 0x37, 0x00, 0x00, 0x05]);
            self.emit_pointer(payload);
            self.output.push(0x42);
            write_i64(self.output, 0);
            self.output.extend([0x37, 0x00, 0x00]);
            self.emit_pointer(pointer);
            self.output.push(0x41);
            write_i64(self.output, i64::from(none.tag));
            self.output.extend([0x36, 0x02, 0x00, 0x0b, 0x0b]);
        }
        self.output.extend([0x0b, 0x0b, 0x41, 0x00, 0x21]);
        write_u32(self.output, self.plan.status);
        Ok(Value::Aggregate {
            pointer,
            ty: expr.ty.clone(),
        })
    }
}
