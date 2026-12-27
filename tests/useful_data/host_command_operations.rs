//! Every host-command operation reachable from one resolved expression.
//!
//! The bounded command and network I/O tests both assert the exact operations
//! a function body resolves to. The traversal is exhaustive on purpose: a new
//! `ResolvedExprKind` fails to compile here until its operands are visited,
//! so an operation nested in it cannot be missed.

use semaprax::hir::{ResolvedExpr, ResolvedExprKind, ResolvedHostCommandOperation};

pub(crate) fn collect_operations(
    expression: &ResolvedExpr,
    operations: &mut Vec<ResolvedHostCommandOperation>,
) {
    if let ResolvedExprKind::HostCommandCall(call) = &expression.kind {
        operations.push(call.operation);
    }
    match &expression.kind {
        ResolvedExprKind::LexicalExit { value, .. } => {
            if let Some(value) = value {
                collect_operations(value, operations);
            }
        }
        ResolvedExprKind::FunctionReference { .. } => {}
        ResolvedExprKind::Invoke { callable, args } => {
            collect_operations(callable, operations);
            for arg in args {
                collect_operations(arg, operations);
            }
        }
        ResolvedExprKind::HostCommandCall(call) => {
            for argument in &call.args {
                collect_operations(argument, operations);
            }
        }
        ResolvedExprKind::Call { args, .. }
        | ResolvedExprKind::LiteralFormat { args, .. }
        | ResolvedExprKind::VecFieldRead { args, .. }
        | ResolvedExprKind::RowLoan { args, .. } => {
            for argument in args {
                collect_operations(argument, operations);
            }
        }
        ResolvedExprKind::Block { statements, tail }
        | ResolvedExprKind::VecConstructor {
            statements, tail, ..
        } => {
            for statement in statements {
                for index in 0..statement.child_count() {
                    if let Some(child) = statement.child(index) {
                        collect_operations(child, operations);
                    }
                }
            }
            collect_operations(tail, operations);
        }
        ResolvedExprKind::Unary { value, .. }
        | ResolvedExprKind::Try { operand: value, .. }
        | ResolvedExprKind::TryOption { operand: value, .. }
        | ResolvedExprKind::Project { base: value, .. }
        | ResolvedExprKind::Upcast { source: value }
        | ResolvedExprKind::Yield { request: value } => collect_operations(value, operations),
        ResolvedExprKind::Binary { left, right, .. } => {
            collect_operations(left, operations);
            collect_operations(right, operations);
        }
        ResolvedExprKind::ByteRange {
            source, start, end, ..
        } => {
            collect_operations(source, operations);
            collect_operations(start, operations);
            collect_operations(end, operations);
        }
        ResolvedExprKind::If {
            condition,
            then_branch,
            else_branch,
        } => {
            collect_operations(condition, operations);
            collect_operations(then_branch, operations);
            collect_operations(else_branch, operations);
        }
        ResolvedExprKind::ConstructRecord { fields, .. }
        | ResolvedExprKind::ConstructVariant { fields, .. } => {
            for field in fields {
                collect_operations(&field.value, operations);
            }
        }
        ResolvedExprKind::Match {
            scrutinee, arms, ..
        } => {
            collect_operations(scrutinee, operations);
            for arm in arms {
                collect_operations(&arm.value, operations);
            }
        }
        ResolvedExprKind::UpdateRecord { base, fields, .. } => {
            collect_operations(base, operations);
            for field in fields {
                collect_operations(&field.value, operations);
            }
        }
        ResolvedExprKind::NativeRustImportCall(call) => {
            for argument in &call.args {
                collect_operations(argument, operations);
            }
        }
        ResolvedExprKind::Closure { captures, body, .. } => {
            for capture in captures {
                collect_operations(&capture.value, operations);
            }
            collect_operations(body, operations);
        }
        ResolvedExprKind::Int(_)
        | ResolvedExprKind::Int32(_)
        | ResolvedExprKind::Uint32(_)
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
