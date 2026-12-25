//! Flat Copy-record vectors over the existing authenticated scalar-word host.
//! Each semantic element is a fixed number of scalar words. Intermediate host
//! generations remain in the live call-argument epoch until the grouped commit.
use super::*;

impl Emitter<'_> {
    fn cr_get(&mut self, local: u32) {
        self.output.push(0x20);
        write_u32(self.output, local);
    }
    fn cr_set(&mut self, local: u32) {
        self.output.push(0x21);
        write_u32(self.output, local);
    }
    fn cr_const(&mut self, value: u64) {
        self.output.push(0x42);
        write_i64(self.output, value as i64);
    }
    fn cr_call(&mut self, index: u32) {
        self.output.push(0x10);
        write_u32(self.output, index);
    }
    fn cr_tag(&mut self) {
        self.output.extend([0x41, 0x01]);
    }
    fn cr_count(&mut self, owner: u32, capacity: bool) {
        self.cr_get(owner);
        self.cr_tag();
        let function = self.vec_function(if capacity {
            crate::vec_ops::VecOp::Capacity
        } else {
            crate::vec_ops::VecOp::Len
        });
        self.cr_call(function);
    }
    fn cr_index(&mut self, index: u32, width: usize, field: usize) {
        self.cr_get(index);
        self.cr_const(width as u64);
        self.output.push(0x7e);
        self.cr_const(field as u64);
        self.output.push(0x7c);
    }
    fn cr_word(&mut self, owner: u32, index: u32, width: usize, field: usize) {
        self.cr_get(owner);
        self.cr_tag();
        self.cr_index(index, width, field);
        self.cr_call(self.vec_function(crate::vec_ops::VecOp::Get));
    }
    /// The scalars in the storage of `row` that are the words of its row, in
    /// their order. A record has one for each field. A variant (#3055) has its
    /// tag and then every payload of every case: the payloads of the cases
    /// share storage, and all of them together are the bytes of the value,
    /// whichever case it is, so reading them and storing them back in this
    /// order moves the value. Here the first word is the tag of the case, not
    /// its number, and a word of another case holds what those bytes hold; no
    /// operation of a vector of a variant reads a word for itself.
    fn cr_slots(&self, row: &Value, element: &ResolvedType) -> Result<Vec<Value>, Diagnostic> {
        let declarations = &self.program.declarations;
        if let Some(fields) = crate::hir::copy_record_collection::fields(declarations, element) {
            return fields
                .iter()
                .map(|field| self.project_value(row, &field.id))
                .collect();
        }
        let cases = crate::hir::copy_record_collection::variant_cases(declarations, element)
            .ok_or_else(|| error("Copy record Vec element is not admitted"))?;
        let Value::Aggregate { pointer, ty } = row else {
            return Err(error("variant Vec element is not aggregate storage"));
        };
        let layout = variant_layout(self.variant_layouts, ty)?;
        if layout.tag_size != 4 {
            return Err(error("variant Vec element has no 32-bit tag"));
        }
        let mut slots = vec![Value::ScalarMemory {
            pointer: *pointer,
            ty: ResolvedType::I32,
        }];
        for case in cases.iter() {
            let case_layout = layout
                .case(&case.id)
                .ok_or_else(|| error("variant Vec element has no layout for a case"))?;
            for field in &case.fields {
                let found = case_layout
                    .field(&field.id)
                    .ok_or_else(|| error("variant Vec element has no layout for a payload"))?;
                let offset = pointer
                    .offset
                    .checked_add(layout.payload_offset)
                    .and_then(|offset| offset.checked_add(found.offset))
                    .ok_or_else(|| error("variant field pointer overflows u32"))?;
                let place = Pointer {
                    local: pointer.local,
                    offset,
                };
                // A node of the variant itself: its address, four bytes.
                if crate::hir::copy_record_collection::node_word(element, &field.ty) {
                    if found.size != 4 {
                        return Err(error("variant Vec element has no 32-bit node address"));
                    }
                    slots.push(Value::ScalarMemory {
                        pointer: place,
                        ty: ResolvedType::I32,
                    });
                    continue;
                }
                slots.push(super::function_value::value_at(
                    place,
                    field.ty.clone(),
                    self.program,
                )?);
            }
        }
        Ok(slots)
    }

    /// Stores the words of a row, which `word` puts on the stack, in `slots`.
    fn cr_row(
        &mut self,
        slots: &[Value],
        word: impl Fn(&mut Self, usize),
    ) -> Result<(), Diagnostic> {
        for (index, slot) in slots.iter().enumerate() {
            let Value::ScalarMemory { pointer, ty } = slot else {
                return Err(error("Copy record field is not scalar memory"));
            };
            self.emit_pointer(*pointer);
            word(self, index);
            match ty {
                ResolvedType::F64 => self.output.push(0xbf),
                ResolvedType::F32 => self.output.extend([0xa7, 0xbe]),
                ResolvedType::I64 | ResolvedType::Usize => {}
                _ => self.output.push(0xa7),
            }
            self.store_scalar(ty);
        }
        Ok(())
    }
    fn cr_host_result(
        &mut self,
        expr: &ResolvedExpr,
        owner: u32,
        temp: u32,
        status: Option<i32>,
    ) -> Result<(), Diagnostic> {
        self.cr_set(temp);
        self.cr_get(temp);
        self.output.push(0x50);
        if let Some(status) = status {
            self.emit_vec_failure_if(expr, status)?;
        } else {
            self.trap_if();
        }
        self.cr_get(temp);
        self.cr_set(owner);
        Ok(())
    }
    fn cr_order_key(&mut self, ty: &ResolvedType, scratch: u32) {
        match ty {
            ResolvedType::I64 => {
                self.cr_const(0x8000000000000000);
                self.output.push(0x85);
            }
            ResolvedType::I32 => {
                self.cr_const(0xffffffff);
                self.output.push(0x83);
                self.cr_const(0x80000000);
                self.output.push(0x85);
            }
            ResolvedType::F32 | ResolvedType::F64 => {
                let (mask, sign) = if *ty == ResolvedType::F32 {
                    (0xffffffff, 0x80000000)
                } else {
                    (u64::MAX, 0x8000000000000000)
                };
                self.cr_const(mask);
                self.output.push(0x83);
                self.cr_set(scratch);
                self.cr_get(scratch);
                self.cr_const(sign);
                self.output.push(0x83);
                self.output.push(0x50);
                self.output.extend([0x04, I64]);
                self.cr_get(scratch);
                self.cr_const(sign);
                self.output.push(0x85);
                self.output.push(0x05);
                self.cr_get(scratch);
                self.cr_const(mask);
                self.output.push(0x85);
                self.output.push(0x0b);
            }
            _ => {}
        }
    }

    pub(super) fn emit_copy_record_vec(
        &mut self,
        expr: &ResolvedExpr,
        op: crate::vec_ops::VecOp,
        element: &ResolvedType,
        args: &[ResolvedExpr],
    ) -> Result<Value, Diagnostic> {
        use crate::vec_ops::VecOp;
        // Sorting reads the fields of a record; a variant has a row and none.
        let fields =
            crate::hir::copy_record_collection::fields(&self.program.declarations, element)
                .map(<[_]>::to_vec)
                .unwrap_or_default();
        let width = crate::hir::copy_record_collection::width(&self.program.declarations, element)
            .ok_or_else(|| error("Copy record Vec element is not admitted"))?;
        if fields.is_empty() && !op.admits_variant_row() {
            return Err(error("a Vec of a variant has no such operation"));
        }
        let scratch = self
            .plan
            .copy_record_scratch
            .ok_or_else(|| error("Copy record Vec scratch is absent"))?;
        if args.len() != op.arity()
            || args
                .iter()
                .enumerate()
                .any(|(i, a)| !op.accepts_resolved(i, &a.ty, element))
        {
            return Err(error("Copy record Vec arguments are invalid"));
        }
        require_type(
            &expr.ty,
            &op.resolved_return_type(element),
            "Copy record Vec result",
        )?;
        let mut values = Vec::with_capacity(args.len());
        for (index, arg) in args.iter().enumerate() {
            values.push(
                if index == 0 && matches!(op, VecOp::Len | VecOp::Capacity | VecOp::Get) {
                    self.emit_vec_borrow_place(arg, element)?
                } else {
                    self.emit_expr(arg)?
                },
            );
        }
        if op == VecOp::WithCapacity {
            let result = Value::Scalar {
                local: self.plan.expr_scalar(expr)?,
                ty: expr.ty.clone(),
            };
            self.get_scalar(&values[0]);
            self.cr_const(crate::vec_ops::SCALAR_LIMIT / width as u64);
            self.output.push(0x56);
            self.emit_vec_failure_if(expr, STATUS_VEC_ALLOCATION_FAILURE)?;
            self.cr_tag();
            self.get_scalar(&values[0]);
            self.cr_const(width as u64);
            self.output.push(0x7e);
            self.cr_call(self.vec_function(op));
            self.cr_set(scalar_local(&result)?);
            self.get_scalar(&result);
            self.output.push(0x50);
            self.emit_vec_failure_if(expr, STATUS_VEC_ALLOCATION_FAILURE)?;
            // Keys are bound for a sort, and a variant is never sorted.
            if !fields.is_empty() && vec_owned_leaf::binds_record_keys(self.program) {
                self.explicit_sort(expr, element, &result, true)?;
                self.cr_set(scalar_local(&result)?);
                self.get_scalar(&result);
                self.output.push(0x50);
                self.trap_if();
            }
            return Ok(result);
        }
        if matches!(op, VecOp::Len | VecOp::Capacity | VecOp::Get) {
            // The vector in a field of a record is read from there.
            let owner = match &values[0] {
                Value::Scalar { local, .. } => *local,
                held => {
                    self.get_scalar(held);
                    self.cr_set(scratch[1]);
                    scratch[1]
                }
            };
            if op != VecOp::Get {
                self.cr_count(owner, op == VecOp::Capacity);
                self.cr_const(width as u64);
                self.output.push(0x80);
                let local = self.plan.expr_scalar(expr)?;
                self.cr_set(local);
                return Ok(Value::Scalar {
                    local,
                    ty: ResolvedType::Usize,
                });
            }
            self.get_scalar(&values[1]);
            self.cr_set(scratch[0]);
            let result = Value::Aggregate {
                pointer: self.plan.expr_pointer(expr)?,
                ty: element.clone(),
            };
            let slots = self.cr_slots(&result, element)?;
            if fields.is_empty() {
                // The bytes between the payloads are not part of a row.
                let size = variant_layout(self.variant_layouts, element)?.size;
                self.fill(self.plan.expr_pointer(expr)?, 0, size);
            }
            // One lookup finds a row that is in module memory. For every other the
            // operations for its words answer, and refuse a wrong index.
            let row = self.vec_row_function();
            if let Some(row) = row {
                self.cr_get(owner);
                self.cr_tag();
                self.cr_get(scratch[0]);
                self.cr_const(width as u64);
                self.cr_call(row);
                self.cr_set(scratch[5]);
                self.cr_get(scratch[5]);
                self.output.extend([0x50, 0x04, 0x40]);
                self.control_depth += 1;
            }
            self.cr_get(scratch[0]);
            self.cr_count(owner, false);
            self.cr_const(width as u64);
            self.output.push(0x80);
            self.output.push(0x5a);
            self.emit_vec_failure_if(expr, STATUS_VEC_GET_OUT_OF_BOUNDS)?;
            self.cr_row(&slots, |emitter, field| {
                emitter.cr_word(owner, scratch[0], width, field);
            })?;
            if row.is_some() {
                self.output.push(0x05);
                self.cr_row(&slots, |emitter, field| {
                    emitter.cr_get(scratch[5]);
                    // After the header of the block, a word for each field.
                    emitter.output.extend([0xa7, 0x29, 0x03]);
                    write_u32(emitter.output, 16 + 8 * field as u32);
                })?;
                self.control_depth -= 1;
                self.output.push(0x0b);
            }
            return Ok(result);
        }
        let epoch = crate::cleanup_plan::StorageId::CallArgument {
            call: expr.id.clone(),
            parameter_index: 0,
            value_expression: args[0].id.clone(),
        };
        let owner = *self
            .plan
            .cleanup_call_argument_carriers
            .get(&epoch)
            .ok_or_else(|| error("Copy record Vec owner epoch is absent"))?;
        let result_local = self.plan.expr_scalar(expr)?;
        match op {
            VecOp::Push | VecOp::Set => {
                if op == VecOp::Push {
                    self.cr_count(owner, false);
                    self.cr_count(owner, true);
                    self.output.push(0x51);
                    self.emit_vec_failure_if(expr, STATUS_VEC_PUSH_FULL)?;
                } else {
                    self.get_scalar(&values[1]);
                    self.cr_set(scratch[0]);
                    self.cr_get(scratch[0]);
                    self.cr_count(owner, false);
                    self.cr_const(width as u64);
                    self.output.push(0x80);
                    self.output.push(0x5a);
                    self.emit_vec_failure_if(expr, STATUS_VEC_GET_OUT_OF_BOUNDS)?;
                }
                let item = &values[if op == VecOp::Push { 1 } else { 2 }];
                let slots = self.cr_slots(item, element)?;
                for (index, slot) in slots.iter().enumerate() {
                    self.cr_get(owner);
                    self.cr_tag();
                    if op == VecOp::Set {
                        self.cr_index(scratch[0], width, index);
                    }
                    self.emit_vec_element_bits(slot, value_type(slot))?;
                    self.cr_call(self.vec_function(op));
                    self.cr_host_result(
                        expr,
                        owner,
                        scratch[5],
                        Some(if op == VecOp::Push {
                            STATUS_VEC_PUSH_FULL
                        } else {
                            STATUS_VEC_GET_OUT_OF_BOUNDS
                        }),
                    )?;
                }
            }
            VecOp::ReserveExact => {
                self.get_scalar(&values[1]);
                self.cr_const(crate::vec_ops::SCALAR_LIMIT / width as u64);
                self.output.push(0x56);
                self.emit_vec_failure_if(expr, STATUS_VEC_ALLOCATION_FAILURE)?;
                self.cr_get(owner);
                self.cr_tag();
                self.get_scalar(&values[1]);
                self.cr_const(width as u64);
                self.output.push(0x7e);
                self.cr_call(self.vec_function(op));
                self.cr_host_result(expr, owner, scratch[5], Some(STATUS_VEC_ALLOCATION_FAILURE))?;
            }
            VecOp::Pop => {
                self.cr_get(owner);
                self.cr_tag();
                self.cr_const(width as u64);
                self.cr_call(self.vec_function(op));
                self.cr_host_result(expr, owner, scratch[5], Some(STATUS_VEC_GET_OUT_OF_BOUNDS))?;
            }
            VecOp::Clear => {
                self.cr_get(owner);
                self.cr_tag();
                self.cr_call(self.vec_function(op));
                self.cr_host_result(expr, owner, scratch[5], None)?;
            }
            VecOp::Sort => self.emit_copy_record_sort(expr, owner, width, &fields, scratch)?,
            VecOp::SortBy => {
                let value = Value::Scalar {
                    local: owner,
                    ty: args[0].ty.clone(),
                };
                self.explicit_sort(expr, element, &value, false)?;
                self.cr_set(owner);
                self.cr_get(owner);
                self.output.push(0x50);
                self.trap_if();
            }
            _ => return Err(error("invalid Copy record Vec owner operation")),
        }
        self.cr_get(owner);
        self.cr_set(result_local);
        self.apply_call_commit(&expr.id)?;
        self.cr_const(0);
        self.cr_set(owner);
        Ok(Value::Scalar {
            local: result_local,
            ty: expr.ty.clone(),
        })
    }

    /// Rows in the order of all their fields, by insertion over falling gaps, so
    /// a long vector takes far fewer moves than one insertion sort. Rows that
    /// compare equal have equal words, so their order is no question. Of `s`,
    /// 0 is the row to place, 1 its place, 2 the rows, 3 to 5 temporaries, 6 to
    /// 13 its words and 14 the gap.
    fn emit_copy_record_sort(
        &mut self,
        expr: &ResolvedExpr,
        owner: u32,
        width: usize,
        fields: &[crate::hir::ResolvedFieldDeclaration],
        s: [u32; 15],
    ) -> Result<(), Diagnostic> {
        self.cr_count(owner, false);
        self.cr_const(width as u64);
        self.output.push(0x80);
        self.cr_set(s[2]);
        self.cr_get(s[2]);
        self.cr_set(s[14]);
        self.output.extend([0x02, 0x40, 0x03, 0x40]);
        self.control_depth += 2;
        // The next gap is (5 * gap + 1) / 11: 1 follows 2 and 3, and 0 ends.
        self.cr_get(s[14]);
        self.cr_const(5);
        self.output.push(0x7e);
        self.cr_const(1);
        self.output.push(0x7c);
        self.cr_const(11);
        self.output.push(0x80);
        self.cr_set(s[14]);
        self.cr_get(s[14]);
        self.output.push(0x50);
        self.output.extend([0x0d, 0x01]);
        self.cr_get(s[14]);
        self.cr_set(s[0]);
        self.output.extend([0x02, 0x40, 0x03, 0x40]);
        self.control_depth += 2;
        self.cr_get(s[0]);
        self.cr_get(s[2]);
        self.output.push(0x5a);
        self.output.extend([0x0d, 0x01]);
        for index in 0..width {
            self.cr_word(owner, s[0], width, index);
            self.cr_set(s[6 + index]);
        }
        self.cr_get(s[0]);
        self.cr_set(s[1]);
        self.output.extend([0x02, 0x40, 0x03, 0x40]);
        self.control_depth += 2;
        self.cr_get(s[1]);
        self.cr_get(s[14]);
        self.output.push(0x54);
        self.output.extend([0x0d, 0x01]);
        // Form one lexicographic greater-than value. Only the first unequal
        // key decides; floating keys use the scalar total-order bit transform.
        for (index, field) in fields.iter().enumerate() {
            self.cr_get(owner);
            self.cr_tag();
            self.cr_get(s[1]);
            self.cr_get(s[14]);
            self.output.push(0x7d);
            self.cr_const(width as u64);
            self.output.push(0x7e);
            self.cr_const(index as u64);
            self.output.push(0x7c);
            self.cr_call(self.vec_function(crate::vec_ops::VecOp::Get));
            self.cr_order_key(&field.ty, s[3]);
            self.cr_set(s[3]);
            self.cr_get(s[6 + index]);
            self.cr_order_key(&field.ty, s[4]);
            self.cr_set(s[4]);
            self.cr_get(s[3]);
            self.cr_get(s[4]);
            self.output.push(0x52);
            self.output.extend([0x04, I32]);
            self.cr_get(s[3]);
            self.cr_get(s[4]);
            self.output.push(0x56);
            self.output.push(0x05);
        }
        self.output.extend([0x41, 0x00]);
        for _ in fields {
            self.output.push(0x0b);
        }
        self.output.push(0x45);
        self.output.extend([0x0d, 0x01]);
        for index in 0..width {
            self.cr_get(owner);
            self.cr_tag();
            self.cr_index(s[1], width, index);
            self.cr_get(owner);
            self.cr_tag();
            self.cr_get(s[1]);
            self.cr_get(s[14]);
            self.output.push(0x7d);
            self.cr_const(width as u64);
            self.output.push(0x7e);
            self.cr_const(index as u64);
            self.output.push(0x7c);
            self.cr_call(self.vec_function(crate::vec_ops::VecOp::Get));
            self.cr_call(self.vec_function(crate::vec_ops::VecOp::Set));
            self.cr_host_result(expr, owner, s[5], None)?;
        }
        self.cr_get(s[1]);
        self.cr_get(s[14]);
        self.output.push(0x7d);
        self.cr_set(s[1]);
        self.output.extend([0x0c, 0x00, 0x0b, 0x0b]);
        self.control_depth -= 2;
        for index in 0..width {
            self.cr_get(owner);
            self.cr_tag();
            self.cr_index(s[1], width, index);
            self.cr_get(s[6 + index]);
            self.cr_call(self.vec_function(crate::vec_ops::VecOp::Set));
            self.cr_host_result(expr, owner, s[5], None)?;
        }
        self.cr_get(s[0]);
        self.cr_const(1);
        self.output.push(0x7c);
        self.cr_set(s[0]);
        self.output.extend([0x0c, 0x00, 0x0b, 0x0b]);
        self.control_depth -= 2;
        self.output.extend([0x0c, 0x00, 0x0b, 0x0b]);
        self.control_depth -= 2;
        // Renew even an empty/already ordered owner without changing payload.
        self.cr_get(owner);
        self.cr_tag();
        self.cr_const(0);
        self.cr_call(self.vec_function(crate::vec_ops::VecOp::ReserveExact));
        self.cr_host_result(expr, owner, s[5], None)
    }
}
