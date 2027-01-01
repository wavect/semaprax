//! Scalar and aggregate Wasm export wrappers and status-to-trap translation.

use super::expressions::emit_arithmetic_trap_case;
use super::*;
use crate::wasm::{host_output, scalar_exports};

pub(super) fn emit_scalar_export_wrapper(
    plan: &scalar_exports::ScalarExportPlan,
    target: u32,
) -> Result<Vec<u8>, Diagnostic> {
    let parameter_count = u32::try_from(plan.params.len())
        .map_err(|_| error("aggregate scalar export parameter count overflows u32"))?;
    let old_stack = parameter_count;
    let frame_base = old_stack + 1;
    let status = old_stack + 2;
    let result = old_stack + 3;
    let mut body = Vec::new();
    write_u32(&mut body, 2);
    write_u32(&mut body, 3);
    body.push(I32);
    write_u32(&mut body, 1);
    body.push(plan.result.wasm_type());

    call_admission::emit_site_reset(&mut body);
    for (index, parameter) in plan.params.iter().enumerate() {
        scalar_exports::emit_boundary_trap(&mut body, *parameter, index as u32);
    }

    body.push(0x23); // global.get shadow stack
    write_u32(&mut body, 0);
    body.push(0x22); // local.tee old stack
    write_u32(&mut body, old_stack);
    body.push(0x41); // i32.const
    write_i64(&mut body, 8);
    body.push(0x49); // i32.lt_u
    body.extend([0x04, 0x40, 0x00, 0x0b]); // if; unreachable; end
    body.push(0x20); // local.get old stack
    write_u32(&mut body, old_stack);
    body.push(0x41); // i32.const
    write_i64(&mut body, 8);
    body.push(0x6b); // i32.sub
    body.push(0x22); // local.tee frame base
    write_u32(&mut body, frame_base);
    body.push(0x24); // global.set shadow stack
    write_u32(&mut body, 0);

    for index in 0..parameter_count {
        body.push(0x20); // local.get public parameter
        write_u32(&mut body, index);
    }
    body.push(0x20); // local.get hidden result pointer
    write_u32(&mut body, frame_base);
    body.push(0x10); // call internal aggregate-lane function
    write_u32(&mut body, target);
    body.push(0x21); // local.set status
    write_u32(&mut body, status);
    body.push(0x20); // local.get old stack
    write_u32(&mut body, old_stack);
    body.push(0x24); // global.set shadow stack
    write_u32(&mut body, 0);

    emit_aggregate_status_traps(&mut body, status);

    body.push(0x20); // local.get result pointer
    write_u32(&mut body, frame_base);
    let (opcode, alignment) = match plan.result.wasm_type() {
        I64 => (0x29, 3),
        I32 => (0x28, 2),
        F32 => (0x2a, 2),
        F64 => (0x2b, 3),
        _ => return Err(error("aggregate scalar export has invalid result type")),
    };
    body.extend([opcode, alignment, 0x00]);
    body.push(0x21); // local.set result
    write_u32(&mut body, result);
    scalar_exports::emit_boundary_trap(&mut body, plan.result, result);
    body.push(0x20); // local.get result
    write_u32(&mut body, result);
    body.push(0x0b);
    Ok(body)
}

fn emit_aggregate_status_traps(body: &mut Vec<u8>, status: u32) {
    body.push(0x20);
    write_u32(body, status);
    body.push(0x41);
    write_i64(body, i64::from(STATUS_INTERNAL_INVALID_TAG));
    body.extend([0x46, 0x04, 0x40, 0x00, 0x0b]);

    emit_arithmetic_trap_case(body, status, STATUS_ADD_OVERFLOW, 0, i64::MAX, 1);
    emit_arithmetic_trap_case(body, status, STATUS_SUB_OVERFLOW, 1, i64::MIN, 1);
    emit_arithmetic_trap_case(body, status, STATUS_MUL_OVERFLOW, 2, i64::MAX, 2);
    emit_arithmetic_trap_case(body, status, STATUS_DIV_ZERO, 3, 1, 0);
    emit_arithmetic_trap_case(body, status, STATUS_DIV_OVERFLOW, 3, i64::MIN, -1);
    emit_arithmetic_trap_case(body, status, STATUS_REM_ZERO, 4, 1, 0);
    emit_arithmetic_trap_case(body, status, STATUS_REM_OVERFLOW, 4, i64::MIN, -1);
    body.push(0x20);
    write_u32(body, status);
    body.push(0x41);
    write_i64(body, i64::from(STATUS_NEG_OVERFLOW));
    body.push(0x46);
    body.extend([0x04, 0x40, 0x42]);
    write_i64(body, i64::MIN);
    body.push(0x10);
    write_u32(body, 5);
    body.extend([0x1a, 0x00, 0x0b]);

    body.push(0x20);
    write_u32(body, status);
    body.push(0x45);
    body.extend([0x04, 0x40]);
    body.push(0x05);
    body.push(0x20);
    write_u32(body, status);
    body.push(0x10);
    write_u32(body, 6);
    body.push(0x00);
    body.push(0x0b);
}

pub(super) fn emit_wrapper(
    main_index: u32,
    host_output: bool,
    list_heap_global: Option<u32>,
    resets: Vec<u32>,
    truth: bool,
) -> Vec<u8> {
    let old_stack = 0_u32;
    let frame_base = 1_u32;
    let status = 2_u32;
    let mut body = Vec::new();
    write_u32(&mut body, 3);
    write_u32(&mut body, 1);
    body.push(I32);
    write_u32(&mut body, 1);
    body.push(I32);
    write_u32(&mut body, 1);
    body.push(I32);
    call_admission::emit_site_reset(&mut body);
    list_ops::emit_heap_reset(
        &mut body,
        list_heap_global,
        shadow_stack::top(list_ops::HEAP_START),
    );
    for reset in resets {
        body.push(0x10);
        write_u32(&mut body, reset);
    }
    if host_output {
        host_output::emit_reset(&mut body, host_output::ROOT_GLOBALS);
    }

    body.push(0x23);
    write_u32(&mut body, 0);
    body.push(0x22);
    write_u32(&mut body, old_stack);
    body.push(0x41);
    write_i64(&mut body, 8);
    body.push(0x49);
    body.extend([0x04, 0x40, 0x00, 0x0b]);
    body.push(0x20);
    write_u32(&mut body, old_stack);
    body.push(0x41);
    write_i64(&mut body, 8);
    body.push(0x6b);
    body.push(0x22);
    write_u32(&mut body, frame_base);
    body.push(0x24);
    write_u32(&mut body, 0);
    body.push(0x20);
    write_u32(&mut body, frame_base);
    body.push(0x10);
    write_u32(&mut body, main_index);
    body.push(0x21);
    write_u32(&mut body, status);
    body.push(0x20);
    write_u32(&mut body, old_stack);
    body.push(0x24);
    write_u32(&mut body, 0);

    if host_output {
        body.push(0x20);
        write_u32(&mut body, status);
        body.extend([0x04, 0x40]);
        host_output::emit_discard(&mut body, host_output::ROOT_GLOBALS);
        body.push(0x05);
        host_output::emit_publish(&mut body, host_output::ROOT_GLOBALS);
        body.push(0x0b);
    }

    body.push(0x20);
    write_u32(&mut body, status);
    body.push(0x41);
    write_i64(&mut body, i64::from(STATUS_INTERNAL_INVALID_TAG));
    body.extend([0x46, 0x04, 0x40, 0x00, 0x0b]);

    emit_arithmetic_trap_case(&mut body, status, STATUS_ADD_OVERFLOW, 0, i64::MAX, 1);
    emit_arithmetic_trap_case(&mut body, status, STATUS_SUB_OVERFLOW, 1, i64::MIN, 1);
    emit_arithmetic_trap_case(&mut body, status, STATUS_MUL_OVERFLOW, 2, i64::MAX, 2);
    emit_arithmetic_trap_case(&mut body, status, STATUS_DIV_ZERO, 3, 1, 0);
    emit_arithmetic_trap_case(&mut body, status, STATUS_DIV_OVERFLOW, 3, i64::MIN, -1);
    emit_arithmetic_trap_case(&mut body, status, STATUS_REM_ZERO, 4, 1, 0);
    emit_arithmetic_trap_case(&mut body, status, STATUS_REM_OVERFLOW, 4, i64::MIN, -1);
    body.push(0x20);
    write_u32(&mut body, status);
    body.push(0x41);
    write_i64(&mut body, i64::from(STATUS_NEG_OVERFLOW));
    body.push(0x46);
    body.extend([0x04, 0x40, 0x42]);
    write_i64(&mut body, i64::MIN);
    body.push(0x10);
    write_u32(&mut body, 5);
    body.extend([0x1a, 0x00, 0x0b]);

    body.push(0x20);
    write_u32(&mut body, status);
    body.push(0x45);
    body.extend([0x04, 0x40]);
    body.push(0x05);
    body.push(0x20);
    write_u32(&mut body, status);
    body.push(0x10);
    write_u32(&mut body, 6);
    body.push(0x00);
    body.push(0x0b);
    body.push(0x20);
    write_u32(&mut body, frame_base);
    if truth {
        body.extend([0x28, 0x02, 0x00, 0xad, 0x0b]); // i64.extend_i32_u
    } else {
        body.extend([0x29, 0x03, 0x00, 0x0b]);
    }
    body
}
