//! Project a marked block back to `tasks { let a = f(x); let b = g(a); join b }`.
use super::super::{
    closure, expression_statement, write_expr, ExprFormatFrame as Frame, FormatFrameStack,
};
use crate::ast::{Expr, ExprKind, LetSyntax, Statement};

/// Whether `value` still has the shape of a task scope. The marker alone is
/// provenance: a block that a transformation changed prints as an ordinary one.
pub(in super::super) fn is_scope(value: &Expr) -> bool {
    let ExprKind::Block { statements, tail } = &value.kind else {
        return false;
    };
    let ExprKind::Var(joined) = &tail.kind else {
        return false;
    };
    (1..=32).contains(&statements.len())
        && statements.iter().all(|statement| {
            matches!(statement, Statement::Let {
                syntax: LetSyntax::Task,
                mutable: false,
                declared: None,
                value,
                ..
            } if matches!(value.kind, ExprKind::Call { .. }))
        })
        && statements
            .iter()
            .any(|statement| statement.name() == joined)
}

/// Write up to the next task value, or up to the joined name.
pub(in super::super) fn step<'a>(
    output: &mut impl std::fmt::Write,
    frames: &mut FormatFrameStack<Frame<'a>>,
    scope: &'a Expr,
    index: usize,
) {
    let ExprKind::Block { statements, tail } = &scope.kind else {
        unreachable!("authenticated task scope");
    };
    output
        .write_str(if index == 0 { "tasks { " } else { "; " })
        .unwrap();
    if let Some(statement) = statements.get(index) {
        expression_statement::write_let_prefix(output, statement);
        frames.push(Frame::Tasks(scope, index + 1));
        frames.push(Frame::Expr(statement.value(), 0));
    } else {
        output.write_str("join ").unwrap();
        frames.push(Frame::Close('}'));
        frames.push(Frame::Expr(tail, 0));
    }
}

/// Queue a branch or closure body. The grammar wants braces there, so a scope
/// that is the whole body keeps a block around it.
pub(in super::super) fn push_body<'a>(
    output: &mut impl std::fmt::Write,
    frames: &mut FormatFrameStack<Frame<'a>>,
    body: &'a Expr,
) {
    if is_scope(body) {
        output.write_str("{ ").unwrap();
        frames.push(Frame::Close('}'));
    }
    frames.push(Frame::Expr(body, 0));
}

/// Queue a loop head. A `{` after a name opens the loop body there, so a scope
/// needs parentheses.
pub(in super::super) fn push_head<'a>(
    output: &mut impl std::fmt::Write,
    frames: &mut FormatFrameStack<Frame<'a>>,
    head: &'a Expr,
) {
    if closure::contains(head, is_scope) {
        output.write_char('(').unwrap();
        frames.push(Frame::Close(')'));
    }
    frames.push(Frame::Expr(head, 0));
}

/// [`push_head`] for a loop on lines of its own.
pub(super) fn write_head(output: &mut impl std::fmt::Write, head: &Expr) {
    let delimited = closure::contains(head, is_scope);
    if delimited {
        output.write_char('(').unwrap();
    }
    write_expr(output, head, 0);
    if delimited {
        output.write_char(')').unwrap();
    }
}
