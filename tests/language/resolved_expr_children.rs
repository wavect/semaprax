//! The direct sub-expressions of one resolved expression.
//!
//! The scalar-profile tests walk every expression of a resolved program to
//! prove that no node carries an unexpected type. The match is exhaustive on
//! purpose: a new `ResolvedExprKind` fails to compile here until its operands
//! are listed, so no walk can silently skip them.

use semaprax::hir;

pub(crate) fn children(expression: &hir::ResolvedExpr) -> Vec<&hir::ResolvedExpr> {
    match &expression.kind {
        hir::ResolvedExprKind::LexicalExit { value, .. } => {
            value.iter().map(|value| value.as_ref()).collect()
        }
        hir::ResolvedExprKind::Closure { captures, body, .. } => captures
            .iter()
            .map(|capture| &capture.value)
            .chain(std::iter::once(body.as_ref()))
            .collect(),
        hir::ResolvedExprKind::FunctionReference { .. } => Vec::new(),
        hir::ResolvedExprKind::Invoke { callable, args } => std::iter::once(callable.as_ref())
            .chain(args.iter())
            .collect(),
        hir::ResolvedExprKind::Call { args, .. }
        | hir::ResolvedExprKind::LiteralFormat { args, .. }
        | hir::ResolvedExprKind::VecFieldRead { args, .. }
        | hir::ResolvedExprKind::RowLoan { args, .. } => args.iter().collect(),
        hir::ResolvedExprKind::NativeRustImportCall(call) => call.args.iter().collect(),
        hir::ResolvedExprKind::HostCommandCall(call) => call.args.iter().collect(),
        hir::ResolvedExprKind::Unary { value, .. }
        | hir::ResolvedExprKind::Try { operand: value, .. }
        | hir::ResolvedExprKind::TryOption { operand: value, .. }
        | hir::ResolvedExprKind::Project { base: value, .. }
        | hir::ResolvedExprKind::Upcast { source: value }
        | hir::ResolvedExprKind::Yield { request: value } => vec![value.as_ref()],
        hir::ResolvedExprKind::Binary { left, right, .. } => vec![left.as_ref(), right.as_ref()],
        hir::ResolvedExprKind::ByteRange {
            source, start, end, ..
        } => vec![source.as_ref(), start.as_ref(), end.as_ref()],
        hir::ResolvedExprKind::Block { statements, tail }
        | hir::ResolvedExprKind::VecConstructor {
            statements, tail, ..
        } => statements
            .iter()
            .map(|statement| statement.value())
            .chain(std::iter::once(tail.as_ref()))
            .collect(),
        hir::ResolvedExprKind::If {
            condition,
            then_branch,
            else_branch,
        } => vec![
            condition.as_ref(),
            then_branch.as_ref(),
            else_branch.as_ref(),
        ],
        hir::ResolvedExprKind::ConstructRecord { fields, .. }
        | hir::ResolvedExprKind::ConstructVariant { fields, .. } => {
            fields.iter().map(|field| &field.value).collect()
        }
        hir::ResolvedExprKind::Match {
            scrutinee, arms, ..
        } => {
            let mut collected = vec![scrutinee.as_ref()];
            collected.extend(arms.iter().map(|arm| &arm.value));
            collected
        }
        hir::ResolvedExprKind::UpdateRecord { base, fields, .. } => {
            let mut collected = vec![base.as_ref()];
            collected.extend(fields.iter().map(|field| &field.value));
            collected
        }
        hir::ResolvedExprKind::Int(_)
        | hir::ResolvedExprKind::Int32(_)
        | hir::ResolvedExprKind::Uint32(_)
        | hir::ResolvedExprKind::Char(_)
        | hir::ResolvedExprKind::Uint8(_)
        | hir::ResolvedExprKind::Usize(_)
        | hir::ResolvedExprKind::ArrayU8(_)
        | hir::ResolvedExprKind::RepeatArrayU8 { .. }
        | hir::ResolvedExprKind::Float32(_)
        | hir::ResolvedExprKind::Float64(_)
        | hir::ResolvedExprKind::Bool(_)
        | hir::ResolvedExprKind::String(_)
        | hir::ResolvedExprKind::BorrowedUtf8Literal(_)
        | hir::ResolvedExprKind::Place(_)
        | hir::ResolvedExprKind::BorrowPlace { .. } => Vec::new(),
    }
}

/// Collects every direct child expression of a resolved expression.
pub(crate) fn walk<'a>(
    expression: &'a hir::ResolvedExpr,
    visit: &mut impl FnMut(&'a hir::ResolvedExpr),
) {
    visit(expression);
    for child in children(expression) {
        walk(child, visit);
    }
}

/// Single-expression bodies are canonical blocks; this returns the tail.
pub(crate) fn body_tail(function: &hir::ResolvedFunction) -> &hir::ResolvedExpr {
    let hir::ResolvedExprKind::Block { tail, .. } = &function.body.kind else {
        panic!("function bodies are blocks");
    };
    tail
}
