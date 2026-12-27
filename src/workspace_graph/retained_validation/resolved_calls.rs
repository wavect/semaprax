//! Every call of one retained expression, in evaluation order.
use crate::hir;

pub(super) fn visit_resolved_calls<'a>(
    expression: &'a hir::ResolvedExpr,
    visit: &mut impl FnMut(&'a hir::ResolvedExpr, &'a hir::DeclarationId),
) {
    match &expression.kind {
        hir::ResolvedExprKind::Closure { captures, body, .. } => {
            for capture in captures {
                visit_resolved_calls(&capture.value, visit);
            }
            visit_resolved_calls(body, visit);
        }
        hir::ResolvedExprKind::ByteRange {
            source, start, end, ..
        } => {
            visit_resolved_calls(source, visit);
            visit_resolved_calls(start, visit);
            visit_resolved_calls(end, visit);
        }
        hir::ResolvedExprKind::Call { callee, args, .. } => {
            visit(expression, callee);
            for argument in args {
                visit_resolved_calls(argument, visit);
            }
        }
        hir::ResolvedExprKind::LiteralFormat { args, .. }
        | hir::ResolvedExprKind::VecFieldRead { args, .. }
        | hir::ResolvedExprKind::RowLoan { args, .. } => {
            for argument in args {
                visit_resolved_calls(argument, visit);
            }
        }
        hir::ResolvedExprKind::Invoke { callable, args } => {
            visit_resolved_calls(callable, visit);
            for argument in args {
                visit_resolved_calls(argument, visit);
            }
        }
        hir::ResolvedExprKind::NativeRustImportCall(call) => {
            for argument in &call.args {
                visit_resolved_calls(argument, visit);
            }
        }
        hir::ResolvedExprKind::HostCommandCall(call) => {
            for argument in &call.args {
                visit_resolved_calls(argument, visit);
            }
        }
        hir::ResolvedExprKind::LexicalExit { value: None, .. } => {}
        hir::ResolvedExprKind::LexicalExit {
            value: Some(value), ..
        }
        | hir::ResolvedExprKind::Unary { value, .. } => visit_resolved_calls(value, visit),
        hir::ResolvedExprKind::Binary { left, right, .. } => {
            visit_resolved_calls(left, visit);
            visit_resolved_calls(right, visit);
        }
        hir::ResolvedExprKind::String(_) | hir::ResolvedExprKind::BorrowedUtf8Literal(_) => {}
        hir::ResolvedExprKind::ArrayU8(_)
        | hir::ResolvedExprKind::RepeatArrayU8 { .. }
        | hir::ResolvedExprKind::BorrowPlace { .. } => {}
        hir::ResolvedExprKind::Block { statements, tail }
        | hir::ResolvedExprKind::VecConstructor {
            statements, tail, ..
        } => {
            for statement in statements {
                for index in 0..statement.child_count() {
                    visit_resolved_calls(
                        statement
                            .child(index)
                            .expect("resolved statement child count is canonical"),
                        visit,
                    );
                }
            }
            visit_resolved_calls(tail, visit);
        }
        hir::ResolvedExprKind::If {
            condition,
            then_branch,
            else_branch,
        } => {
            visit_resolved_calls(condition, visit);
            visit_resolved_calls(then_branch, visit);
            visit_resolved_calls(else_branch, visit);
        }
        hir::ResolvedExprKind::ConstructRecord { fields, .. }
        | hir::ResolvedExprKind::ConstructVariant { fields, .. } => {
            for field in fields {
                visit_resolved_calls(&field.value, visit);
            }
        }
        hir::ResolvedExprKind::Match {
            scrutinee, arms, ..
        } => {
            visit_resolved_calls(scrutinee, visit);
            for arm in arms {
                if let Some(guard) = &arm.guard {
                    visit_resolved_calls(guard, visit);
                }
                visit_resolved_calls(&arm.value, visit);
            }
        }
        hir::ResolvedExprKind::Try { operand, .. }
        | hir::ResolvedExprKind::TryOption { operand, .. } => {
            visit_resolved_calls(operand, visit);
        }
        hir::ResolvedExprKind::UpdateRecord { base, fields, .. } => {
            visit_resolved_calls(base, visit);
            for field in fields {
                visit_resolved_calls(&field.value, visit);
            }
        }
        hir::ResolvedExprKind::Project { base, .. } => visit_resolved_calls(base, visit),
        hir::ResolvedExprKind::Upcast { source }
        | hir::ResolvedExprKind::Yield { request: source } => visit_resolved_calls(source, visit),
        hir::ResolvedExprKind::Int(_)
        | hir::ResolvedExprKind::Int32(_)
        | hir::ResolvedExprKind::Uint32(_)
        | hir::ResolvedExprKind::Char(_)
        | hir::ResolvedExprKind::Uint8(_)
        | hir::ResolvedExprKind::Usize(_)
        | hir::ResolvedExprKind::Float32(_)
        | hir::ResolvedExprKind::Float64(_)
        | hir::ResolvedExprKind::Bool(_)
        | hir::ResolvedExprKind::Place(_)
        | hir::ResolvedExprKind::FunctionReference { .. } => {}
    }
}
