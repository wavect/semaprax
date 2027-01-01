use super::{COutput, ResolvedExpr, ResolvedExprKind, ResolvedProgram, ResolvedType};
use crate::ast::BinaryOp;

// Keep the full remainder off the fast path. Without a separate fallback,
// Clang can speculate the expensive operation and select its result.
pub(super) struct UsizeRuntime {
    arithmetic: bool,
    reduction: bool,
}

impl UsizeRuntime {
    pub(super) fn new(closures: bool) -> Self {
        Self {
            arithmetic: closures,
            reduction: false,
        }
    }

    pub(super) fn observe(&mut self, op: BinaryOp, left: &ResolvedExpr, right: &ResolvedExpr) {
        self.arithmetic |= left.ty == ResolvedType::Usize;
        self.reduction |= bounded_sum(op, left, right).is_some();
    }

    pub(super) fn emit(self, output: &mut impl COutput) {
        if self.arithmetic {
            output.push_str(super::NATIVE_USIZE_RUNTIME_C);
        }
        if self.reduction {
            output.push_str(LARGE_SUM);
        }
    }
}

const LARGE_SUM: &str = r#"static __attribute__((unused, cold, noinline)) spx_status_token spx_rt_large_sum_rem(
    struct spx_context *spx_ctx, uint64_t a, uint64_t b, uint64_t *result_out
) {
    return spx_rt_usize_rem(spx_ctx, a, b, result_out);
}
"#;

// A common checksum recurrence adds a reduced word to an accumulator.
// This shape predicts a small sum but never proves the accumulator in range.
// Always check the actual sum before selecting the single-subtraction path.
pub(super) fn bounded_sum(op: BinaryOp, sum: &ResolvedExpr, divisor: &ResolvedExpr) -> Option<u64> {
    use ResolvedExprKind::{Binary, Usize};
    if op != BinaryOp::Rem || sum.ty != ResolvedType::Usize {
        return None;
    }
    let Usize(m) = divisor.kind else { return None };
    if m == 0 || m.is_power_of_two() {
        return None;
    }
    let Binary {
        op: BinaryOp::Add,
        left,
        right,
    } = &sum.kind
    else {
        return None;
    };
    let reduced = |term: &ResolvedExpr| {
        matches!(&term.kind, Binary { op: BinaryOp::Rem, right, .. }
            if matches!(right.kind, Usize(k) if k != 0 && k <= m))
    };
    if reduced(left) || reduced(right) {
        m.checked_mul(2)
    } else {
        None
    }
}

pub(super) fn emit_runtime(output: &mut impl COutput, program: &ResolvedProgram) {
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
        if matches!(&expression.kind, ResolvedExprKind::Binary { op: BinaryOp::Rem, left, .. } if left.ty == ResolvedType::U8)
        {
            output.push_str(RUNTIME);
            return;
        }
        crate::hir::push_resolved_expression_children_in_authored_order(expression, &mut pending);
    }
}

const RUNTIME: &str = r#"static __attribute__((unused)) spx_status_token spx_rt_u8_rem(
    struct spx_context *spx_ctx, uint8_t a, uint8_t b, uint8_t *result_out
) {
    if (b == 0) {
        return spx_rt_arithmetic_failure(
            spx_ctx, SPX_STATUS_ARITHMETIC_REMAINDER_BY_ZERO, "invalid remainder"
        );
    }
    *result_out = (uint8_t)((int64_t)a % (int64_t)b);
    return SPX_STATUS_SUCCESS;
}
"#;
