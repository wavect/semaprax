//! Selected checked text imports. Output is published only after status zero.
use super::*;
use crate::string_ops::StringOp;

const OPERATIONS: [StringOp; 8] = [
    StringOp::Slice,
    StringOp::Find,
    StringOp::ToI64,
    StringOp::Trim,
    StringOp::ByteAt,
    StringOp::FromStr,
    StringOp::FileReadText,
    StringOp::FromUtf8,
];

pub(super) fn admitted(operation: StringOp) -> bool {
    OPERATIONS.contains(&operation)
}

/// Inspect borrowed executable functions without copying their HIR or proofs.
/// The caller owns closure selection; operations retain the canonical table order.
pub(in crate::wasm) fn selected_functions<'a>(
    functions: impl IntoIterator<Item = &'a ResolvedFunction>,
) -> (Vec<StringOp>, bool) {
    let mut found = BTreeSet::new();
    let mut byte_get = false;
    let mut pending = Vec::new();
    for function in functions {
        pending.push(&function.body);
        pending.extend(function.requires.iter().chain(&function.ensures));
    }
    while let Some(expr) = pending.pop() {
        if let ResolvedExprKind::Call { callee, .. } = &expr.kind {
            if let Some(index) = OPERATIONS.iter().position(|op| op.id() == callee.as_str()) {
                found.insert(index);
            }
            byte_get |= callee.as_str() == crate::byte_ops::GET_ID
                || callee.as_str() == crate::str_ops::CHAR_AT_ID
                || callee.as_str() == StringOp::FileReadText.id();
        }
        crate::hir::push_resolved_expression_children_in_authored_order(expr, &mut pending);
    }
    (
        found.into_iter().map(|index| OPERATIONS[index]).collect(),
        byte_get,
    )
}

pub(in crate::wasm) fn selected(program: &ResolvedProgram) -> Vec<StringOp> {
    selected_functions(
        program.functions.iter().chain(
            program
                .function_instances
                .iter()
                .map(|instance| &instance.function),
        ),
    )
    .0
}

pub(in crate::wasm) fn program_uses_toolkit(program: &ResolvedProgram) -> bool {
    !selected(program).is_empty()
}

#[cfg(test)]
pub(in crate::wasm) fn uses_byte_get(program: &ResolvedProgram) -> bool {
    selected_functions(
        program.functions.iter().chain(
            program
                .function_instances
                .iter()
                .map(|instance| &instance.function),
        ),
    )
    .1
}

pub(super) fn import_types(
    program: &ResolvedProgram,
    types: &mut Vec<Signature>,
    indexes: &mut HashMap<Signature, u32>,
) -> Vec<(StringOp, u32)> {
    import_selected_types(selected(program), types, indexes)
}

pub(super) fn import_selected_types(
    operations: Vec<StringOp>,
    types: &mut Vec<Signature>,
    indexes: &mut HashMap<Signature, u32>,
) -> Vec<(StringOp, u32)> {
    operations
        .into_iter()
        .map(|op| {
            let mut params = vec![I64; op.arity()];
            params.push(I32);
            let ty = intern_type(
                Signature {
                    params,
                    results: vec![I32],
                },
                types,
                indexes,
            );
            (op, ty)
        })
        .collect()
}

pub(in crate::wasm) fn import_name(operation: StringOp) -> &'static str {
    match operation {
        StringOp::Slice => "spx_string_slice_v2",
        StringOp::Find => "spx_string_find_v2",
        StringOp::ToI64 => "spx_string_to_i64_v2",
        StringOp::Trim => "spx_string_trim_v2",
        StringOp::ByteAt => "spx_string_byte_at_v2",
        StringOp::FromStr => "spx_string_from_str_v2",
        StringOp::FromUtf8 => "spx_string_from_utf8_v1",
        StringOp::FileReadText => "spx_file_read_text_v2",
        _ => unreachable!("selected toolkit operation"),
    }
}

impl Emitter<'_> {
    /// The named `str` view behind an operand that is read in place. Its carrier
    /// addresses the same bytes, and every host text reader accepts any carrier.
    pub(super) fn emit_view_operand(
        &mut self,
        argument: &ResolvedExpr,
    ) -> Result<Option<Value>, Diagnostic> {
        if !self.string_condition_reads.contains(&argument.id) {
            return Ok(None);
        }
        let Some(view) = crate::string_ops::conditions::view_source(argument) else {
            return Ok(None);
        };
        let value = self.emit_expr(view)?;
        require_type(value_type(&value), &ResolvedType::Str, "text view operand")?;
        Ok(Some(value))
    }

    pub(super) fn emit_checked_text_operation(
        &mut self,
        expression: &ResolvedExpr,
        operation: StringOp,
        args: &[ResolvedExpr],
    ) -> Result<Value, Diagnostic> {
        if !admitted(operation) || args.len() != operation.arity() {
            return Err(error("checked text operation arity/profile mismatch"));
        }
        require_type(
            &expression.ty,
            &operation.return_type(),
            "checked text result",
        )?;
        let mut values = Vec::new();
        for (argument, ty) in args.iter().zip(operation.param_types()) {
            let value = match self.emit_view_operand(argument)? {
                Some(view) => view,
                None => {
                    let value = self.emit_expr(argument)?;
                    require_type(value_type(&value), ty, "checked text argument")?;
                    value
                }
            };
            if *ty == ResolvedType::SliceU8 {
                self.validate_byte_slice(&value);
            }
            values.push(value);
        }
        self.apply_call_commit(&expression.id)?;
        let pointer = if operation == StringOp::ToI64 {
            self.plan.expr_pointer(expression)?
        } else {
            Pointer {
                local: self.plan.frame_base,
                offset: *self
                    .plan
                    .call_out
                    .get(&expression.id)
                    .ok_or_else(|| error("checked text output slot missing"))?,
            }
        };
        let runtime = *self
            .function_indexes
            .get(&FunctionExecutionId::Monomorphic(operation.resolved_id()))
            .ok_or_else(|| error("checked text import missing"))?;
        for value in &values {
            self.get_scalar(value);
        }
        self.emit_pointer(pointer);
        self.output.push(0x10);
        write_u32(self.output, runtime);
        self.output.push(0x21);
        write_u32(self.output, self.plan.status);
        // Authenticate the host status before using it as proof-selected failure.
        let statuses: &[i32] = match operation {
            StringOp::Slice => &[0, 23, 24],
            StringOp::Find | StringOp::ByteAt => &[0, 23],
            StringOp::FromStr => &[0, 25],
            StringOp::FromUtf8 => &[0, 21],
            StringOp::FileReadText => &[0, 25, 65, 66, 67, 68, 69, 70, 71],
            _ => &[0],
        };
        for (index, status) in statuses.iter().enumerate() {
            self.output.push(0x20);
            write_u32(self.output, self.plan.status);
            self.output.push(0x41);
            write_i64(self.output, i64::from(*status));
            self.output.push(0x47); // i32.ne
            if index != 0 {
                self.output.push(0x71);
            }
        }
        let copies = self.checks_host_memory()
            && !matches!(
                operation,
                StringOp::Find | StringOp::ByteAt | StringOp::ToI64
            );
        if copies {
            self.output.push(0x20);
            write_u32(self.output, self.plan.status);
            self.output.push(0x41);
            write_i64(self.output, i64::from(host_memory::STATUS));
            self.output.extend([0x47, 0x71]); // i32.ne, i32.and
        }
        self.trap_if();
        if copies && statuses.len() == 1 {
            self.output.push(0x20);
            write_u32(self.output, self.plan.status);
            self.fail_without_memory_if(&expression.id)?;
        }
        if statuses.len() > 1 {
            self.output.push(0x20);
            write_u32(self.output, self.plan.status);
            self.output.extend([0x04, 0x40]);
            self.emit_failure_cleanup(&expression.id, StatusLane::OperationFailure)?;
            self.output.push(0x0c);
            write_u32(
                self.output,
                self.control_depth + self.status_exit_extra_depth,
            );
            self.output.push(0x0b);
        }
        if operation == StringOp::ToI64 {
            let layout = variant_layout(self.variant_layouts, &expression.ty)?;
            let some_id = self
                .program
                .declarations
                .case_id(&layout.variant, "Some")
                .ok_or_else(|| error("Option Some identity missing"))?;
            let none_id = self
                .program
                .declarations
                .case_id(&layout.variant, "None")
                .ok_or_else(|| error("Option None identity missing"))?;
            let some = layout
                .cases
                .iter()
                .find(|case| &case.case == some_id)
                .ok_or_else(|| error("Option Some layout missing"))?;
            let none = layout
                .cases
                .iter()
                .find(|case| &case.case == none_id)
                .ok_or_else(|| error("Option None layout missing"))?;
            if layout.size != 16
                || layout.payload_offset != 8
                || some.fields.len() != 1
                || some.fields[0].ty != ResolvedType::I64
                || some.fields[0].offset != 0
                || !none.fields.is_empty()
            {
                return Err(error("text parse Option packet layout mismatch"));
            }
            self.emit_pointer(pointer);
            self.output.extend([0x28, 0x02, 0x00, 0x41, 0x01, 0x4b]);
            self.trap_if();
            self.emit_pointer(pointer);
            self.emit_pointer(pointer);
            self.output.extend([0x28, 0x02, 0x00, 0x04, I32, 0x41]);
            write_i64(self.output, i64::from(some.tag));
            self.output.extend([0x05, 0x41]);
            write_i64(self.output, i64::from(none.tag));
            self.output.extend([0x0b, 0x36, 0x02, 0x00]);
            Ok(Value::Aggregate {
                pointer,
                ty: expression.ty.clone(),
            })
        } else {
            self.emit_pointer(pointer);
            self.load_scalar(&expression.ty);
            let local = self.plan.expr_scalar(expression)?;
            self.output.push(0x21);
            write_u32(self.output, local);
            if self.standalone_strings && expression.ty == ResolvedType::String {
                self.string_capacity_guard(local, &expression.id)?;
            }
            Ok(Value::Scalar {
                local,
                ty: expression.ty.clone(),
            })
        }
    }
}
