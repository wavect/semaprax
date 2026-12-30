//! Native lowering for compiler-owned owned-string operations.

use super::{backend_error, c_value_type, is_direct_plan_owned, CEmitter, COutput, CValue};
use crate::diagnostic::Diagnostic;
use crate::hir::{self, ExpressionId, ResolvedExpr, ResolvedType};

impl<'a, O: COutput> CEmitter<'a, O> {
    pub(in crate::codegen::native_emit) fn temporary(
        &mut self,
        ty: &ResolvedType,
    ) -> Result<String, Diagnostic> {
        if *ty == ResolvedType::Never {
            return Ok(String::new());
        }
        if matches!(ty, ResolvedType::ArrayU8(0)) {
            return Ok("UINT8_C(0)".to_owned());
        }
        let name = format!("spx_internal_{}", self.next_local);
        self.next_local += 1;
        if matches!(ty, ResolvedType::String) {
            if let Some(cells) = &mut self.owned_strings {
                cells.register(&name, true)?;
                self.string_require_dead(&name);
                return Ok(name);
            }
        }
        // A runtime helper writes its out-parameter only on success and the
        // caller jumps to the epilogue first, but a compiler that cannot prove
        // that across the status check reports the slot as maybe-uninitialized.
        // Zero it the way the function result slot already is. Mark as unused
        // to avoid -Werror=unused-but-set-variable when the String path is
        // later optimized away and the slot remains set but not read.
        self.line(&format!(
            "{} __attribute__((unused)) {name} = {{0}};",
            c_value_type(self.program, self.resource_abi, ty)?
        ));
        Ok(name)
    }

    pub(in crate::codegen::native_emit) fn call_result_temporary(
        &mut self,
        ty: &ResolvedType,
    ) -> Result<String, Diagnostic> {
        if matches!(ty, ResolvedType::ArrayU8(0)) {
            let name = format!("spx_internal_{}", self.next_local);
            self.next_local += 1;
            self.line(&format!("uint8_t {name} = UINT8_C(0);"));
            Ok(name)
        } else {
            self.temporary(ty)
        }
    }

    pub(super) fn emit_string_op(
        &mut self,
        op: crate::string_ops::StringOp,
        args: &[ResolvedExpr],
        result_type: &ResolvedType,
        expression: &ExpressionId,
    ) -> Result<CValue, Diagnostic> {
        // Arguments evaluate left-to-right. Only concat reaches a consuming
        // CallArgument epoch; borrowed temporaries remain plan-live until the
        // canonical region finalizer selects their cleanup.
        let mut appended = None;
        let mut arguments: Vec<CValue> = Vec::with_capacity(args.len());
        for (index, argument) in args.iter().enumerate() {
            if index == 1 && op == crate::string_ops::StringOp::Concat {
                let left = arguments[0].code.clone();
                appended = self.emit_appended_piece(argument, &left, expression)?;
                if appended.is_some() {
                    continue;
                }
            }
            if index == 1 && op.keyed_map() {
                if let Some(key) = self.emit_key_in_place(args)? {
                    arguments.push(key);
                    continue;
                }
            }
            if let Some(view) = self.emit_view_operand(argument)? {
                arguments.push(view);
                continue;
            }
            let value = self.emit_expr(argument)?;
            self.require_type(
                &value.ty,
                &op.param_types()[index],
                "string operation argument",
            )?;
            arguments.push(if op.param_ownership(index) == hir::OwnershipMode::Own {
                self.stage_bytes_call_argument(
                    expression,
                    index,
                    argument,
                    hir::OwnershipMode::Own,
                    value,
                )?
            } else {
                value
            });
        }
        self.require_type(result_type, &op.return_type(), "string operation result")?;
        let temporary = if is_direct_plan_owned(self.program, &op.return_type()) {
            self.bytes_plan
                .ok_or_else(|| backend_error("owned String operation has no cleanup plan"))?
                .value(&crate::cleanup_plan::StorageId::Temporary(
                    expression.clone(),
                ))?
                .to_owned()
        } else {
            self.temporary(&op.return_type())?
        };
        if !self.emit_checked_string_operation(op, &arguments, &temporary, expression)?
            && !self.emit_view_read(op, &arguments, &temporary)?
        {
            match op {
                crate::string_ops::StringOp::Take => {
                    let input = &arguments[0].code;
                    self.line(&format!("{temporary} = {input};"));
                }
                crate::string_ops::StringOp::Len => {
                    let input = &arguments[0].code;
                    self.line(&format!("{temporary} = spx_string_len({input});"));
                }
                crate::string_ops::StringOp::IsEmpty => {
                    let input = &arguments[0].code;
                    self.line(&format!("{temporary} = spx_string_is_empty({input});"));
                }
                crate::string_ops::StringOp::Concat => {
                    let left = &arguments[0].code;
                    if let Some(piece) = &appended {
                        self.emit_piece_append(&temporary, left, piece)?;
                    } else if self.string_appends.contains(expression) {
                        let right = &arguments[1].code;
                        self.emit_text_join_check(left, right)?;
                        self.emit_string_append(&temporary, left, right)?;
                    } else {
                        let right = &arguments[1].code;
                        self.emit_text_join_check(left, right)?;
                        self.emit_resource_concat_check(left, right)?;
                        self.line(&format!(
                            "{temporary} = spx_string_concat({left}, {right});"
                        ));
                        self.string_drop(left);
                        self.string_drop(right);
                        self.emit_text_allocation_check(&temporary)?;
                    }
                }
                crate::string_ops::StringOp::StartsWith => {
                    let value = &arguments[0].code;
                    let prefix = &arguments[1].code;
                    self.line(&format!(
                        "{temporary} = spx_string_starts_with({value}, {prefix});"
                    ));
                }
                crate::string_ops::StringOp::Contains => {
                    let value = &arguments[0].code;
                    let needle = &arguments[1].code;
                    self.line(&format!(
                        "{temporary} = spx_string_contains({value}, {needle});"
                    ));
                }
                crate::string_ops::StringOp::LenChars => {
                    let input = &arguments[0].code;
                    self.line(&format!("{temporary} = spx_string_len_chars({input});"));
                }
                crate::string_ops::StringOp::FromChar => {
                    let scalar = &arguments[0].code;
                    self.line(&format!("{temporary} = spx_string_from_char({scalar});"));
                    self.emit_text_allocation_check(&temporary)?;
                }
                crate::string_ops::StringOp::FromI64 => {
                    let value = &arguments[0].code;
                    self.line(&format!("{temporary} = spx_string_from_i64({value});"));
                    self.emit_text_allocation_check(&temporary)?;
                }
                crate::string_ops::StringOp::FromUsize => {
                    let value = &arguments[0].code;
                    self.line(&format!("{temporary} = spx_string_from_usize({value});"));
                    self.emit_text_allocation_check(&temporary)?;
                }
                crate::string_ops::StringOp::Slice
                | crate::string_ops::StringOp::Find
                | crate::string_ops::StringOp::ToI64
                | crate::string_ops::StringOp::Trim
                | crate::string_ops::StringOp::ByteAt
                | crate::string_ops::StringOp::FileReadText
                | crate::string_ops::StringOp::FileStatus => {
                    self.emit_text_toolkit_op(op, &arguments, &temporary, expression)?;
                }
                crate::string_ops::StringOp::Compare
                | crate::string_ops::StringOp::MapNew
                | crate::string_ops::StringOp::MapAdd
                | crate::string_ops::StringOp::MapSet
                | crate::string_ops::StringOp::MapGetOr
                | crate::string_ops::StringOp::MapHas
                | crate::string_ops::StringOp::MapLen
                | crate::string_ops::StringOp::MapKeyAt
                | crate::string_ops::StringOp::MapValueAt
                | crate::string_ops::StringOp::MapRemove => {
                    self.emit_collection_op(op, &arguments, &temporary, expression)?;
                }
                crate::string_ops::StringOp::FromStr
                | crate::string_ops::StringOp::FromUtf8
                | crate::string_ops::StringOp::F64FromI64
                | crate::string_ops::StringOp::I64FromF64
                | crate::string_ops::StringOp::UsizeFromI64
                | crate::string_ops::StringOp::I64FromU8
                | crate::string_ops::StringOp::I64FromI32
                | crate::string_ops::StringOp::UsizeFromU8
                | crate::string_ops::StringOp::U8FromI64
                | crate::string_ops::StringOp::CharFromU8
                | crate::string_ops::StringOp::CharFromI64
                | crate::string_ops::StringOp::I64FromUsize => {
                    self.emit_conversion_op(op, &arguments[0].code, &temporary)?;
                }
                crate::string_ops::StringOp::I64BitAnd
                | crate::string_ops::StringOp::I64BitOr
                | crate::string_ops::StringOp::I64BitXor
                | crate::string_ops::StringOp::I64BitNot
                | crate::string_ops::StringOp::I64Shl
                | crate::string_ops::StringOp::I64Shr
                | crate::string_ops::StringOp::I64Ushr
                | crate::string_ops::StringOp::F64Sqrt
                | crate::string_ops::StringOp::F64Floor
                | crate::string_ops::StringOp::F64Ceil
                | crate::string_ops::StringOp::F64Trunc
                | crate::string_ops::StringOp::F64Abs
                | crate::string_ops::StringOp::I64Min
                | crate::string_ops::StringOp::I64Max
                | crate::string_ops::StringOp::I64Abs
                | crate::string_ops::StringOp::I64FromChar => {
                    self.emit_numeric_function(op, &arguments, &temporary)?;
                }
            }
        }
        let code = if is_direct_plan_owned(self.program, &op.return_type()) {
            self.apply_owned_plan_at_value(
                expression,
                &CValue {
                    code: temporary.clone(),
                    ty: op.return_type(),
                },
            )?;
            self.bytes_plan
                .and_then(|plan| plan.result_at(expression))
                .ok_or_else(|| {
                    backend_error("owned String operation has no canonical result transfer")
                })?
                .to_owned()
        } else {
            temporary
        };
        Ok(CValue {
            code,
            ty: op.return_type(),
        })
    }

    /// Numeric Functions v1 (`docs/NUMERIC-FUNCTIONS-V1.md`). Shifts run on
    /// `uint64_t` after the count check, so no C operand is ever undefined.
    fn emit_numeric_function(
        &mut self,
        op: crate::string_ops::StringOp,
        arguments: &[CValue],
        temporary: &str,
    ) -> Result<(), Diagnostic> {
        use crate::string_ops::{StringOp, CONVERT_OUT_OF_RANGE_CODE, CONVERT_STATUS_DOMAIN};
        let a = arguments[0].code.as_str();
        if let Some(helper) = super::float_functions::helper(op) {
            self.line(&format!("{temporary} = {helper}({a});"));
            return Ok(());
        }
        if op == StringOp::I64BitNot {
            self.line(&format!("{temporary} = ~({a});"));
            return Ok(());
        }
        if op == StringOp::I64FromChar {
            self.line(&format!("{temporary} = (int64_t)({a});"));
            return Ok(());
        }
        if op == StringOp::I64Abs {
            let jump = self.operation_failure_jump()?;
            self.line(&format!(
                "if (({a}) < INT64_C(0)) {{ spx_status = spx_rt_neg(spx_ctx, {a}, &{temporary}); if (spx_status != SPX_STATUS_SUCCESS) {{ {jump} }} }} else {{ {temporary} = {a}; }}"
            ));
            return Ok(());
        }
        let b = arguments[1].code.as_str();
        let value = match op {
            StringOp::I64Min => format!("({a}) < ({b}) ? ({a}) : ({b})"),
            StringOp::I64Max => format!("({a}) > ({b}) ? ({a}) : ({b})"),
            StringOp::I64BitAnd => format!("({a}) & ({b})"),
            StringOp::I64BitOr => format!("({a}) | ({b})"),
            StringOp::I64BitXor => format!("({a}) ^ ({b})"),
            StringOp::I64Shl => format!("(int64_t)((uint64_t)({a}) << (unsigned)({b}))"),
            StringOp::I64Ushr => format!("(int64_t)((uint64_t)({a}) >> (unsigned)({b}))"),
            // Shifting the complement of a negative value fills with ones.
            StringOp::I64Shr => format!(
                "({a}) < INT64_C(0) ? (int64_t)~(~(uint64_t)({a}) >> (unsigned)({b})) : (int64_t)((uint64_t)({a}) >> (unsigned)({b}))"
            ),
            _ => return Err(backend_error("operation is not a Numeric Functions v1 call")),
        };
        if op.is_shift() {
            let jump = self.operation_failure_jump()?;
            self.line(&format!(
                "if ((uint64_t)({b}) > UINT64_C(63)) {{ if (!spx_status_record_adapter(spx_ctx, \"{CONVERT_STATUS_DOMAIN}\", UINT32_C({CONVERT_OUT_OF_RANGE_CODE}), SPX_STATUS_CLASS_ADAPTER, SPX_RETRYABILITY_FALSE, &spx_status)) spx_runtime_invariant_failure(\"shift status could not be recorded\"); {jump} }}"
            ));
        }
        self.line(&format!("{temporary} = {value};"));
        Ok(())
    }

    /// Conversions v1 (`docs/LANGUAGE-ERGONOMICS-V1.md`). A checked operand
    /// is copied into a fresh local so it is read exactly once; a value the
    /// target type cannot hold records the checked `semaprax.convert.v1`
    /// status and leaves the result slot unwritten.
    fn emit_conversion_op(
        &mut self,
        op: crate::string_ops::StringOp,
        operand: &str,
        temporary: &str,
    ) -> Result<(), Diagnostic> {
        use crate::string_ops::{StringOp, CONVERT_NAN_CODE, CONVERT_OUT_OF_RANGE_CODE};
        let (input_type, target) = match op {
            StringOp::FromUtf8 => {
                if self.output_profile == super::NativeOutputProfile::SelectedFinalUtf8 {
                    let jump = self.operation_failure_jump()?;
                    self.line(&format!("spx_status = spx_final_utf8_construct(spx_ctx, (const uint8_t *)({operand}).ptr, ({operand}).len, &{temporary});"));
                    self.line(&format!(
                        "if (spx_status != SPX_STATUS_SUCCESS) {{ {jump} }}"
                    ));
                    return Ok(());
                }
                if !self.output_profile.string_runtime().length_delimited {
                    return Err(backend_error(
                        "string_from_utf8 requires a length-delimited native String profile",
                    ));
                }
                // Slice authority/range came from ordinary argument replay; do
                // not reapply a foreign-root byte limit to an internal view.
                // Stream places retain their descriptor, so authenticate its
                // current epoch and shape before any pointed read.
                if self.output_profile.string_runtime().stream_epochs {
                    self.line(&format!("spx_slice_u8_require_text_view_valid({operand});"));
                }
                self.line(&format!("if (({operand}).len > (uint64_t)SIZE_MAX || (({operand}).len != UINT64_C(0) && ({operand}).ptr == NULL)) spx_runtime_invariant_failure(\"invalid UTF-8 input slice\");"));
                let jump = self.operation_failure_jump()?;
                self.line(&format!("if (!spx_status_domain_is_utf8((const char *)({operand}).ptr, (size_t)({operand}).len)) {{ if (!spx_status_record_adapter(spx_ctx, \"{}\", UINT32_C(1), SPX_STATUS_CLASS_ADAPTER, SPX_RETRYABILITY_FALSE, &spx_status)) spx_runtime_invariant_failure(\"conversion status could not be recorded\"); {jump} }}", crate::string_ops::CONVERT_STATUS_DOMAIN));
                self.line(&format!("{temporary} = spx_string_from_literal((const char *)({operand}).ptr, ({operand}).len);"));
                self.emit_text_allocation_check(temporary)?;
                return Ok(());
            }
            StringOp::FromStr => {
                self.line(&format!(
                    "{temporary} = spx_string_from_literal((const char *)({operand}).data, ({operand}).len);"
                ));
                self.emit_text_allocation_check(temporary)?;
                return Ok(());
            }
            StringOp::F64FromI64 => {
                // C converts to the nearest double, ties to even, under the
                // default rounding mode the runtime never changes.
                self.line(&format!("{temporary} = (double)({operand});"));
                return Ok(());
            }
            StringOp::I64FromU8 | StringOp::I64FromI32 | StringOp::UsizeFromU8 => {
                let target = if op == StringOp::UsizeFromU8 {
                    "uint64_t"
                } else {
                    "int64_t"
                };
                self.line(&format!("{temporary} = ({target})({operand});"));
                return Ok(());
            }
            StringOp::CharFromU8 => {
                self.line(&format!("{temporary} = (uint32_t)({operand});"));
                return Ok(());
            }
            StringOp::I64FromF64 => (ResolvedType::F64, "int64_t"),
            StringOp::UsizeFromI64 => (ResolvedType::I64, "uint64_t"),
            StringOp::I64FromUsize => (ResolvedType::Usize, "int64_t"),
            StringOp::U8FromI64 => (ResolvedType::I64, "uint8_t"),
            StringOp::CharFromI64 => (ResolvedType::I64, "uint32_t"),
            _ => {
                return Err(super::backend_error(
                    "operation is not a Conversions v1 call",
                ))
            }
        };
        let input = self.temporary(&input_type)?;
        self.line(&format!("{input} = {operand};"));
        let failures = match op {
            StringOp::I64FromF64 => vec![
                (format!("{input} != {input}"), CONVERT_NAN_CODE),
                (
                    format!(
                        "!({input} >= -9223372036854775808.0 && {input} < 9223372036854775808.0)"
                    ),
                    CONVERT_OUT_OF_RANGE_CODE,
                ),
            ],
            StringOp::UsizeFromI64 => {
                vec![(format!("{input} < INT64_C(0)"), CONVERT_OUT_OF_RANGE_CODE)]
            }
            StringOp::U8FromI64 => vec![(
                format!("{input} < INT64_C(0) || {input} > INT64_C(255)"),
                CONVERT_OUT_OF_RANGE_CODE,
            )],
            StringOp::CharFromI64 => vec![(
                format!("{input} < INT64_C(0) || {input} > INT64_C(1114111) || ({input} >= INT64_C(55296) && {input} <= INT64_C(57343))"),
                CONVERT_OUT_OF_RANGE_CODE,
            )],
            _ => vec![(
                format!("{input} > (uint64_t)INT64_MAX"),
                CONVERT_OUT_OF_RANGE_CODE,
            )],
        };
        for (condition, code) in failures {
            let jump = self.operation_failure_jump()?;
            self.line(&format!(
                "if ({condition}) {{ if (!spx_status_record_adapter(spx_ctx, \"{}\", UINT32_C({code}), SPX_STATUS_CLASS_ADAPTER, SPX_RETRYABILITY_FALSE, &spx_status)) spx_runtime_invariant_failure(\"conversion status could not be recorded\"); {jump} }}",
                crate::string_ops::CONVERT_STATUS_DOMAIN
            ));
        }
        self.line(&format!("{temporary} = ({target}){input};"));
        Ok(())
    }
}
