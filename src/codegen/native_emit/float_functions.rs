//! Runtime helpers of the `f64` Numeric Functions v1
//! (`docs/NUMERIC-FUNCTIONS-V1.md`).
//!
//! Generated C links without `libm`, and an unoptimized compiler may lower
//! `floor` or even `__builtin_sqrt` to a `libm` call. The helpers therefore
//! work on the IEEE-754 encoding, and square root uses the processor's exact
//! instruction or an integer algorithm that rounds identically.

use super::COutput;
use crate::hir::ResolvedProgram;
use crate::string_ops::StringOp;

pub(super) fn emit_runtime(output: &mut impl COutput, program: &ResolvedProgram) {
    if StringOp::FLOAT_FUNCTIONS
        .into_iter()
        .any(|op| crate::string_ops::program_uses_op(program, op))
    {
        output.push_str(include_str!("float_functions.c"));
    }
}

pub(super) fn helper(op: StringOp) -> Option<&'static str> {
    match op {
        StringOp::F64Sqrt => Some("spx_f64_sqrt"),
        StringOp::F64Floor => Some("spx_f64_floor"),
        StringOp::F64Ceil => Some("spx_f64_ceil"),
        StringOp::F64Trunc => Some("spx_f64_trunc"),
        StringOp::F64Abs => Some("spx_f64_abs"),
        _ => None,
    }
}
