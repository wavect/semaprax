//! The `decreases` measure of a function or a `while`.
//!
//! The parser puts it in front of the body as a hidden `let` of type `i64`, so
//! checking and every engine treat it as an ordinary expression. Only source
//! printing, `properties` and `check --lint` know the difference.
use super::{Expr, ExprKind, LetSyntax, Statement};

/// The measure in front of the statements of a body, and the written ones.
pub fn split(statements: &[Statement]) -> (Option<&Expr>, &[Statement]) {
    match statements {
        [Statement::Let {
            syntax: LetSyntax::Decreases,
            value,
            ..
        }, rest @ ..] => (Some(value), rest),
        _ => (None, statements),
    }
}

/// The measure of a function or loop body.
pub fn of(body: &Expr) -> Option<&Expr> {
    match &body.kind {
        ExprKind::Block { statements, .. } => split(statements).0,
        _ => None,
    }
}
