//! Deterministic direct-child enumeration shared by interpreter analyses.

use crate::hir::{ResolvedExpr, ResolvedExprKind};

pub(super) fn child_expressions(expression: &ResolvedExpr) -> Vec<&ResolvedExpr> {
    let mut children = Vec::new();
    push_child_expressions(expression, &mut children);
    children
}

/// [`child_expressions`] onto a worklist, without a list for each node.
pub(super) fn push_child_expressions<'a>(
    expression: &'a ResolvedExpr,
    pending: &mut Vec<&'a ResolvedExpr>,
) {
    match &expression.kind {
        ResolvedExprKind::LexicalExit { value, .. } => pending.extend(value.as_deref()),
        ResolvedExprKind::Closure { captures, .. } => {
            pending.extend(captures.iter().map(|capture| &capture.value));
        }
        ResolvedExprKind::Call { args, .. }
        | ResolvedExprKind::LiteralFormat { args, .. }
        | ResolvedExprKind::VecFieldRead { args, .. }
        | ResolvedExprKind::RowLoan { args, .. } => pending.extend(args),
        ResolvedExprKind::Invoke { callable, args } => {
            pending.push(callable);
            pending.extend(args);
        }
        ResolvedExprKind::NativeRustImportCall(call) => pending.extend(&call.args),
        ResolvedExprKind::HostCommandCall(call) => pending.extend(&call.args),
        ResolvedExprKind::Unary { value, .. }
        | ResolvedExprKind::Try { operand: value, .. }
        | ResolvedExprKind::TryOption { operand: value, .. }
        | ResolvedExprKind::Project { base: value, .. }
        | ResolvedExprKind::Upcast { source: value }
        | ResolvedExprKind::Yield { request: value } => pending.push(value),
        ResolvedExprKind::Binary { left, right, .. } => {
            pending.push(left);
            pending.push(right);
        }
        ResolvedExprKind::ByteRange {
            source, start, end, ..
        } => {
            pending.push(source);
            pending.push(start);
            pending.push(end);
        }
        ResolvedExprKind::Block { statements, tail }
        | ResolvedExprKind::VecConstructor {
            statements, tail, ..
        } => {
            for statement in statements {
                pending.extend(
                    (0..statement.child_count()).filter_map(|index| statement.child(index)),
                );
            }
            pending.push(tail);
        }
        ResolvedExprKind::If {
            condition,
            then_branch,
            else_branch,
        } => {
            pending.push(condition);
            pending.push(then_branch);
            pending.push(else_branch);
        }
        ResolvedExprKind::ConstructRecord { fields, .. }
        | ResolvedExprKind::ConstructVariant { fields, .. } => {
            pending.extend(fields.iter().map(|field| &field.value));
        }
        ResolvedExprKind::Match {
            scrutinee, arms, ..
        } => {
            pending.push(scrutinee);
            for arm in arms {
                pending.extend(arm.guard.as_deref());
                pending.push(&arm.value);
            }
        }
        ResolvedExprKind::UpdateRecord { base, fields, .. } => {
            pending.push(base);
            pending.extend(fields.iter().map(|field| &field.value));
        }
        ResolvedExprKind::FunctionReference { .. }
        | ResolvedExprKind::Int(_)
        | ResolvedExprKind::Uint32(_)
        | ResolvedExprKind::Int32(_)
        | ResolvedExprKind::Char(_)
        | ResolvedExprKind::Uint8(_)
        | ResolvedExprKind::Usize(_)
        | ResolvedExprKind::ArrayU8(_)
        | ResolvedExprKind::RepeatArrayU8 { .. }
        | ResolvedExprKind::Float32(_)
        | ResolvedExprKind::Float64(_)
        | ResolvedExprKind::Bool(_)
        | ResolvedExprKind::String(_)
        | ResolvedExprKind::BorrowedUtf8Literal(_)
        | ResolvedExprKind::Place(_)
        | ResolvedExprKind::BorrowPlace { .. } => {}
    }
}
