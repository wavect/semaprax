//! Additive integer conversions: direct extension and checked portable u64 ranges.
use super::{call_import, local_get, local_set, write_i64, ByteOutput, Diagnostic, LocalLayout};
use crate::hir::{ResolvedExprKind, ResolvedProgram};
use crate::string_ops::StringOp;

pub(super) const OUT_OF_RANGE_STATUS: i32 = 21;

pub(super) fn emit_scalar(
    output: &mut impl ByteOutput,
    op: StringOp,
    layout: &LocalLayout,
) -> Result<(), Diagnostic> {
    match op {
        StringOp::I64FromU8 | StringOp::UsizeFromU8 => output.push(0xad),
        StringOp::I64FromI32 => output.push(0xac),
        StringOp::CharFromU8 => {}
        StringOp::U8FromI64 => {
            let scratch = layout.wide_scratch[0];
            local_set(output, scratch);
            for (bound, comparison) in [(0, 0x53), (255, 0x55)] {
                local_get(output, scratch);
                output.push(0x42);
                write_i64(output, bound);
                output.push(comparison); // i64.lt_s / i64.gt_s
                output.extend_bytes(&[0x04, 0x40, 0x41]);
                write_i64(output, i64::from(OUT_OF_RANGE_STATUS));
                call_import(output, 6);
                output.extend_bytes(&[0x00, 0x0b]);
            }
            local_get(output, scratch);
            output.push(0xa7); // i32.wrap_i64, safe after the checked range
        }
        StringOp::CharFromI64 => {
            let scratch = layout.wide_scratch[0];
            local_set(output, scratch);
            for (bound, comparison) in [(0, 0x53), (0x10ffff, 0x55)] {
                local_get(output, scratch);
                output.push(0x42);
                write_i64(output, bound);
                output.push(comparison); // i64.lt_s / i64.gt_s
                scalar_range_failure(output);
            }
            local_get(output, scratch);
            output.push(0x42);
            write_i64(output, 0xd800);
            output.push(0x59); // i64.ge_s
            local_get(output, scratch);
            output.push(0x42);
            write_i64(output, 0xdfff);
            output.extend_bytes(&[0x57, 0x71]); // i64.le_s; i32.and
            scalar_range_failure(output);
            local_get(output, scratch);
            output.push(0xa7); // i32.wrap_i64, after Unicode scalar validation
        }
        StringOp::I64FromUsize | StringOp::UsizeFromI64 => {
            let scratch = layout.wide_scratch[0];
            local_set(output, scratch);
            local_get(output, scratch);
            output.push(0x42);
            write_i64(
                output,
                if op == StringOp::I64FromUsize {
                    i64::MAX
                } else {
                    0
                },
            );
            output.push(if op == StringOp::I64FromUsize {
                0x56
            } else {
                0x53
            }); // gt_u / lt_s
            output.extend_bytes(&[0x04, 0x40, 0x41]);
            write_i64(output, i64::from(OUT_OF_RANGE_STATUS));
            call_import(output, 6);
            output.extend_bytes(&[0x00, 0x0b]);
            local_get(output, scratch);
        }
        _ if op.is_shift() => {
            let count = layout.wide_scratch[0];
            local_set(output, count);
            local_get(output, count);
            output.push(0x42);
            write_i64(output, 63);
            output.push(0x56); // i64.gt_u also rejects every negative count
            scalar_range_failure(output);
            local_get(output, count);
            numeric_opcode(output, op)?;
        }
        StringOp::I64Min | StringOp::I64Max | StringOp::I64Abs => {
            for index in (0..op.arity()).rev() {
                local_set(output, layout.wide_scratch[index]);
            }
            if op == StringOp::I64Abs {
                local_get(output, layout.wide_scratch[0]);
                output.push(0x42);
                write_i64(output, i64::MIN);
                output.push(0x51); // i64.eq
                super::emit_arithmetic_failure_if(output, super::aggregate::STATUS_NEG_OVERFLOW);
            }
            for index in operand_reads(op) {
                local_get(output, layout.wide_scratch[*index]);
            }
            numeric_opcode(output, op)?;
        }
        _ if op.is_numeric_function() => numeric_opcode(output, op)?,
        _ => return Err(crate::string_ops::text_toolkit_wasm_refusal(op)),
    }
    Ok(())
}

/// The operands [`numeric_opcode`] expects on the stack, by position.
pub(super) fn operand_reads(op: StringOp) -> &'static [usize] {
    match op {
        StringOp::I64Min | StringOp::I64Max => &[0, 1, 0, 1],
        StringOp::I64Abs => &[0, 0, 0],
        _ if op.arity() == 1 => &[0],
        _ => &[0, 1],
    }
}

/// The Core Wasm instructions of a numeric function whose [`operand_reads`]
/// are on the stack; the caller has already checked a shift count and the
/// operand of `i64_abs`.
pub(super) fn numeric_opcode(output: &mut impl ByteOutput, op: StringOp) -> Result<(), Diagnostic> {
    match op {
        StringOp::I64BitAnd => output.push(0x83),
        StringOp::I64BitOr => output.push(0x84),
        StringOp::I64BitXor => output.push(0x85),
        StringOp::I64BitNot => output.extend_bytes(&[0x42, 0x7f, 0x85]), // i64.const -1; i64.xor
        StringOp::I64Shl => output.push(0x86),
        StringOp::I64Shr => output.push(0x87),
        StringOp::I64Ushr => output.push(0x88),
        StringOp::F64Abs => output.push(0x99),
        StringOp::F64Ceil => output.push(0x9b),
        StringOp::F64Floor => output.push(0x9c),
        StringOp::F64Trunc => output.push(0x9d),
        StringOp::F64Sqrt => output.push(0x9f),
        StringOp::I64FromChar => output.push(0xad), // i64.extend_i32_u
        StringOp::I64Min => output.extend_bytes(&[0x53, 0x1b]), // i64.lt_s; select
        StringOp::I64Max => output.extend_bytes(&[0x55, 0x1b]), // i64.gt_s; select
        // value - 2 * (value & (value >> 63))
        StringOp::I64Abs => {
            output.extend_bytes(&[0x42, 0x3f, 0x87, 0x83, 0x42, 0x01, 0x86, 0x7d]);
        }
        _ => return Err(crate::string_ops::text_toolkit_wasm_refusal(op)),
    }
    Ok(())
}

fn scalar_range_failure(output: &mut impl ByteOutput) {
    output.extend_bytes(&[0x04, 0x40, 0x41]);
    write_i64(output, i64::from(OUT_OF_RANGE_STATUS));
    call_import(output, 6);
    output.extend_bytes(&[0x00, 0x0b]);
}

pub(super) fn expression_uses_integer_conversion(expression: &crate::hir::ResolvedExpr) -> bool {
    let mut pending = vec![expression];
    while let Some(expression) = pending.pop() {
        if matches!(&expression.kind, ResolvedExprKind::Call { callee, .. } if crate::string_ops::by_id(callee.as_str()).is_some_and(|op| op.selects_convert_status()))
        {
            return true;
        }
        crate::hir::push_resolved_expression_children_in_authored_order(expression, &mut pending);
    }
    false
}

pub(crate) fn used(program: &ResolvedProgram) -> bool {
    let mut pending = Vec::new();
    for function in program.functions.iter().chain(
        program
            .function_instances
            .iter()
            .map(|instance| &instance.function),
    ) {
        pending.push(&function.body);
        pending.extend(function.requires.iter().chain(&function.ensures));
    }
    while let Some(expression) = pending.pop() {
        if expression_uses_integer_conversion(expression) {
            return true;
        }
    }
    false
}

pub(super) fn runtime(program: &ResolvedProgram) -> String {
    const FAILURE: &str = "    spx_contract_fail: code => {";
    let mut runtime = super::browser_runtime().to_owned();
    if used(program) {
        runtime = runtime.replace(FAILURE, "    spx_contract_fail: code => {\n      if (code === 21) throw new SpxSemanticFailure(\"semaprax.convert.v1\", 1, \"SEMAPRAX conversion out of range\");");
    }
    // Only a package with lists can fail this way, so others keep their bytes.
    if crate::list_ops::resolved_program_uses_list(program) {
        runtime = runtime.replace(FAILURE, "    spx_contract_fail: code => {\n      if (code === 19 || code === 20) throw new SpxSemanticFailure(\"semaprax.runtime.v1\", 2, \"SEMAPRAX List limit exceeded\");");
    }
    // The same holds for a package with nodes.
    if crate::recursive_variants::program_uses(program) {
        runtime = runtime.replace(FAILURE, "    spx_contract_fail: code => {\n      if (code === 37) throw new SpxSemanticFailure(\"semaprax.runtime.v1\", 4, \"SEMAPRAX recursive variant node limit exceeded\");");
    }
    runtime
}

pub(super) fn declarations(text: String, program: &ResolvedProgram) -> String {
    if used(program) {
        text.replace("export type ScalarStatus =", "export type ScalarStatus = Readonly<{ schema: \"semaprax.status.v1\"; domain_id: \"semaprax.convert.v1\"; code: 1 }> |")
    } else {
        text
    }
}
