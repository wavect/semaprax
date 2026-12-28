//! Inline checked `i64` arithmetic for the legacy scalar lane.
//!
//! The module computes the result itself. Operands that have no result go to the
//! host function that has always performed the operation, and it raises the
//! failure. No failure code is chosen here, so the codes cannot differ from the
//! host's.
//!
//! The Kernel-0 file proof covers modules that call the host for every
//! operation. [`through_host`] emits that shape.

use std::cell::Cell;

use super::{write_i64, write_u32, ByteOutput};
use crate::ast::{BinaryOp, UnaryOp};
use crate::diagnostic::Diagnostic;
use crate::hir::{ResolvedExpr, ResolvedExprKind, ResolvedType};

const GET: u8 = 0x20;
const SET: u8 = 0x21;
const TEE: u8 = 0x22;
const LT_S: u8 = 0x53;
const LE_U: u8 = 0x58;
const EQ: u8 = 0x51;
const NE: u8 = 0x52;
const ADD: u8 = 0x7c;
const SUB: u8 = 0x7d;
const MUL: u8 = 0x7e;
const DIV_S: u8 = 0x7f;
const REM_S: u8 = 0x81;
const AND: u8 = 0x83;
const OR: u8 = 0x84;
const XOR: u8 = 0x85;
const SHR_U: u8 = 0x88;
const EQZ: u8 = 0x50;
const AND_I32: u8 = 0x71;
const OR_I32: u8 = 0x72;
const I32: u8 = 0x7f;
const I64: u8 = 0x7e;

/// Left operand, right operand and result.
pub(super) type Scratch = [u32; 3];

thread_local! {
    static THROUGH_HOST: Cell<bool> = const { Cell::new(false) };
}

struct Restore(bool);

impl Drop for Restore {
    fn drop(&mut self) {
        THROUGH_HOST.set(self.0);
    }
}

/// Run `emit` with every arithmetic operation as a call of its host import.
pub(super) fn through_host<T>(emit: impl FnOnce() -> T) -> T {
    let _restore = Restore(THROUGH_HOST.replace(true));
    emit()
}

/// Whether `expression` needs the scratch locals of this module.
pub(super) fn contains(expression: &ResolvedExpr) -> bool {
    if THROUGH_HOST.get() {
        return false;
    }
    let mut pending = vec![expression];
    while let Some(expression) = pending.pop() {
        match &expression.kind {
            ResolvedExprKind::Binary {
                op: BinaryOp::Add | BinaryOp::Sub | BinaryOp::Mul | BinaryOp::Div | BinaryOp::Rem,
                left,
                ..
            } if left.ty == ResolvedType::I64 => return true,
            ResolvedExprKind::Unary {
                op: UnaryOp::Neg,
                value,
            } if value.ty == ResolvedType::I64 => return true,
            _ => {}
        }
        crate::hir::push_resolved_expression_children_in_authored_order(expression, &mut pending);
    }
    false
}

/// Whether operations are calls of their host imports.
pub(super) fn calls_host() -> bool {
    THROUGH_HOST.get()
}

struct Code<'a, O> {
    output: &'a mut O,
    scratch: Scratch,
}

impl<O: ByteOutput> Code<'_, O> {
    fn ops(&mut self, ops: &[u8]) {
        self.output.extend_bytes(ops);
    }

    fn local(&mut self, op: u8, slot: usize) {
        self.output.push(op);
        write_u32(self.output, self.scratch[slot]);
    }

    fn constant(&mut self, value: i64) {
        self.output.push(0x42);
        write_i64(self.output, value);
    }

    fn operands(&mut self) {
        self.local(GET, 0);
        self.local(GET, 1);
    }

    /// `if failing { host(left, right) } else { … }`; the caller emits the
    /// other branch and `end`.
    fn host_if(&mut self, import: u32) {
        self.ops(&[0x04, I64]);
        self.operands();
        self.output.push(0x10);
        write_u32(self.output, import);
        self.output.push(0x05);
    }
}

/// The stack holds the two operands; it receives the result.
pub(super) fn binary<O: ByteOutput>(
    output: &mut O,
    op: BinaryOp,
    scratch: Option<Scratch>,
) -> Result<(), Diagnostic> {
    if THROUGH_HOST.get() {
        let import = match op {
            BinaryOp::Add => 0,
            BinaryOp::Sub => 1,
            BinaryOp::Mul => 2,
            BinaryOp::Div => 3,
            BinaryOp::Rem => 4,
            _ => return Err(missing_scratch()),
        };
        output.push(0x10);
        write_u32(output, import);
        return Ok(());
    }
    let mut code = Code {
        output,
        scratch: scratch.ok_or_else(missing_scratch)?,
    };
    code.local(SET, 1);
    code.local(SET, 0);
    match op {
        BinaryOp::Add | BinaryOp::Sub => {
            let add = op == BinaryOp::Add;
            code.operands();
            code.ops(&[if add { ADD } else { SUB }]);
            code.local(SET, 2);
            // The sign differs from both addends, or from the minuend when the
            // operands have different signs.
            code.local(GET, 0);
            code.local(GET, if add { 2 } else { 1 });
            code.ops(&[XOR]);
            code.local(GET, if add { 1 } else { 0 });
            code.local(GET, 2);
            code.ops(&[XOR, AND]);
            code.constant(0);
            code.ops(&[LT_S]);
            code.host_if(u32::from(!add));
            code.local(GET, 2);
        }
        BinaryOp::Mul => {
            code.operands();
            code.ops(&[MUL]);
            code.local(SET, 2);
            // Two 32-bit operands cannot overflow. Otherwise divide back,
            // except by 0, which never overflows, and by -1, which does so for
            // the minimum only.
            for operand in 0..2 {
                code.local(GET, operand);
                code.constant(1 << 31);
                code.ops(&[ADD]);
            }
            code.ops(&[OR]);
            code.constant(32);
            code.ops(&[SHR_U]);
            code.constant(0);
            code.ops(&[EQ, 0x04, I64]);
            code.local(GET, 2);
            code.ops(&[0x05]);
            code.zero_or_minus_one(0);
            code.ops(&[0x04, I32]);
            code.local(GET, 0);
            code.constant(-1);
            code.ops(&[EQ]);
            code.local(GET, 1);
            code.constant(i64::MIN);
            code.ops(&[EQ, AND_I32, 0x05]);
            code.local(GET, 2);
            code.local(GET, 0);
            code.ops(&[DIV_S]);
            code.local(GET, 1);
            code.ops(&[NE, 0x0b]);
            code.host_if(2);
            code.local(GET, 2);
            code.ops(&[0x0b]);
        }
        BinaryOp::Div | BinaryOp::Rem => {
            let divide = op == BinaryOp::Div;
            // Only 0 and -1 can fail: 0 always, -1 for the minimum.
            code.zero_or_minus_one(1);
            code.ops(&[0x04, I32]);
            code.local(GET, 1);
            code.ops(&[EQZ]);
            code.local(GET, 0);
            code.constant(i64::MIN);
            code.ops(&[EQ, OR_I32, 0x05, 0x41, 0x00, 0x0b]);
            code.host_if(if divide { 3 } else { 4 });
            code.operands();
            code.ops(&[if divide { DIV_S } else { REM_S }]);
        }
        _ => {
            return Err(Diagnostic::io(
                "SPX-W102",
                "operation is not checked i64 arithmetic",
            ))
        }
    }
    code.ops(&[0x0b]);
    Ok(())
}

impl<O: ByteOutput> Code<'_, O> {
    fn zero_or_minus_one(&mut self, slot: usize) {
        self.local(GET, slot);
        self.constant(1);
        self.ops(&[ADD]);
        self.constant(1);
        self.ops(&[LE_U]);
    }
}

/// The stack holds the operand; it receives the negated value.
pub(super) fn negate<O: ByteOutput>(
    output: &mut O,
    scratch: Option<Scratch>,
) -> Result<(), Diagnostic> {
    if THROUGH_HOST.get() {
        output.push(0x10);
        write_u32(output, 5);
        return Ok(());
    }
    let mut code = Code {
        output,
        scratch: scratch.ok_or_else(missing_scratch)?,
    };
    code.local(TEE, 0);
    code.constant(i64::MIN);
    code.ops(&[EQ, 0x04, I64]);
    code.local(GET, 0);
    code.ops(&[0x10]);
    write_u32(code.output, 5);
    code.ops(&[0x05]);
    code.constant(0);
    code.local(GET, 0);
    code.ops(&[SUB, 0x0b]);
    Ok(())
}

fn missing_scratch() -> Diagnostic {
    Diagnostic::io(
        "SPX-W108",
        "missing WebAssembly local layout for checked i64 arithmetic",
    )
}
