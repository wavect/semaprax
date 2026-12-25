//! The form that a statement `if c { …; return x; }` has in the printed text.
//!
//! A rewrite of this module leaves a function by such a statement, built
//! after the file was read. The text that `fmt` prints for it is read like
//! any text: where the parser takes a guard and what follows it as
//! `if c { …; x } else { … }`, the value of the block, the program built
//! here has to hold that value too, or the source and its printed text are
//! two programs. The parse of the printed text says where: this module gives
//! the program the same form at each such place and nowhere else.

use crate::ast::{Expr, ExprKind, LexicalExitKind, Statement};

use super::super::{discard_order, take};

/// Whether `statement` is `if c { …; return x; }` that the parser built.
fn guard(statement: &Statement) -> bool {
    let Statement::Let { name, value, .. } = statement else {
        return false;
    };
    let ExprKind::If {
        then_branch,
        else_branch,
        ..
    } = &value.kind
    else {
        return false;
    };
    let returns = matches!(
        &then_branch.kind,
        ExprKind::Block { tail, .. } if matches!(
            &tail.kind,
            ExprKind::LexicalExit { kind: LexicalExitKind::Return, value: Some(_) }
        )
    );
    let nothing = match &else_branch.kind {
        ExprKind::Block { statements, tail } => {
            statements.is_empty() && matches!(tail.kind, ExprKind::Int(0))
        }
        ExprKind::Int(0) => true,
        _ => false,
    };
    discard_order::made(name) && returns && nothing
}

/// Give `ours` the form of `theirs`, the same value read from its printed
/// text, wherever a guard of `ours` is the value of a block in `theirs`.
pub(super) fn follow(ours: &mut Expr, theirs: &Expr) {
    match (&mut ours.kind, &theirs.kind) {
        (
            ExprKind::Block { statements, tail },
            ExprKind::Block {
                statements: read,
                tail: end,
            },
        ) => {
            let at = read.len();
            if statements.len() > at
                && matches!(end.kind, ExprKind::If { .. })
                && guard(&statements[at])
            {
                let rest: Vec<Statement> = statements.drain(at + 1..).collect();
                let Some(Statement::Let { value, .. }) = statements.pop() else {
                    return;
                };
                let last = take(tail);
                let span = value.span;
                let ExprKind::If {
                    condition,
                    mut then_branch,
                    ..
                } = value.kind
                else {
                    return;
                };
                // The branch that left yields what it returned.
                if let ExprKind::Block { tail, .. } = &mut then_branch.kind {
                    if let ExprKind::LexicalExit {
                        value: Some(returned),
                        ..
                    } = &mut tail.kind
                    {
                        let returned = take(returned);
                        **tail = returned;
                    }
                }
                let else_branch = Expr {
                    span: last.span,
                    kind: ExprKind::Block {
                        statements: rest,
                        tail: Box::new(last),
                    },
                };
                **tail = Expr {
                    kind: ExprKind::If {
                        condition,
                        then_branch,
                        else_branch: Box::new(else_branch),
                    },
                    span,
                };
            }
            // A branch that the text ends in `return x;` and that is read as
            // the value `x`: the last branch of the value of a function.
            if let ExprKind::LexicalExit {
                kind: LexicalExitKind::Return,
                value: Some(returned),
            } = &mut tail.kind
            {
                if !matches!(end.kind, ExprKind::LexicalExit { .. }) {
                    let returned = take(returned);
                    **tail = returned;
                }
            }
            for (statement, other) in statements.iter_mut().zip(read) {
                match (statement, other) {
                    (Statement::Let { value, .. }, Statement::Let { value: other, .. })
                    | (Statement::Assign { value, .. }, Statement::Assign { value: other, .. }) => {
                        follow(value, other);
                    }
                    (Statement::While { body, .. }, Statement::While { body: other, .. })
                    | (Statement::For { body, .. }, Statement::For { body: other, .. })
                    | (
                        Statement::ForBorrow { body, .. },
                        Statement::ForBorrow { body: other, .. },
                    )
                    | (Statement::ForOwn { body, .. }, Statement::ForOwn { body: other, .. })
                    | (Statement::Unsafe { body, .. }, Statement::Unsafe { body: other, .. }) => {
                        follow(body, other);
                    }
                    _ => {}
                }
            }
            follow(tail, end);
        }
        (
            ExprKind::If {
                then_branch,
                else_branch,
                ..
            },
            ExprKind::If {
                then_branch: then_read,
                else_branch: else_read,
                ..
            },
        ) => {
            follow(then_branch, then_read);
            follow(else_branch, else_read);
        }
        (ExprKind::Match { arms, .. }, ExprKind::Match { arms: read, .. }) => {
            for (arm, other) in arms.iter_mut().zip(read) {
                follow(&mut arm.value, &other.value);
            }
        }
        _ => {}
    }
}
