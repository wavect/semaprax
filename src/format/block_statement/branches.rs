//! An `if` whose branches hold `//` comments, printed on lines of its own.
//!
//! `comments` reads the branches as item sequences and marks an `if` that has
//! a comment inside. Only a marked one is printed here, so every other `if`
//! keeps the one-line text of the shared frame formatter.
use super::super::{comments, statement_if, write_indent, write_record_literal_delimited_expr};
use super::{tasks, write_statements, write_tail};
use crate::ast::{Expr, ExprKind, Statement, StatementIfSyntax};

/// One branch with the items that its canonical text shows.
pub(in super::super) struct Arm<'a> {
    /// `None` for the final `else`.
    condition: Option<&'a Expr>,
    pub(in super::super) block: &'a Expr,
    pub(in super::super) statements: &'a [Statement],
    /// `None` where a statement `if` leaves out the generated value.
    pub(in super::super) tail: Option<&'a Expr>,
}

impl Arm<'_> {
    /// An `else if` of a value: the block around the nested `if` has no braces
    /// in the source, so both have the same span.
    pub(in super::super) fn is_else_if(&self) -> bool {
        self.statements.is_empty()
            && self.tail.is_some_and(|tail| {
                matches!(tail.kind, ExprKind::If { .. })
                    && (tail.span.start, tail.span.end)
                        == (self.block.span.start, self.block.span.end)
            })
    }
}

/// The branches of a statement `if`, or of the `if` that a statement binds.
pub(in super::super) fn of_statement(statement: &Statement) -> Option<Vec<Arm<'_>>> {
    if let Some((value, syntax)) = statement_if::prepare(statement) {
        return chain(value, syntax);
    }
    match statement {
        Statement::Let { value, .. } | Statement::Assign { value, .. } => of_value(value),
        _ => None,
    }
}

/// The two branches of a value `if`. A branch that is a task scope stays on
/// one line.
pub(in super::super) fn of_value(value: &Expr) -> Option<Vec<Arm<'_>>> {
    let ExprKind::If {
        condition,
        then_branch,
        else_branch,
    } = &value.kind
    else {
        return None;
    };
    Some(vec![
        value_arm(Some(condition), then_branch)?,
        value_arm(None, else_branch)?,
    ])
}

fn value_arm<'a>(condition: Option<&'a Expr>, block: &'a Expr) -> Option<Arm<'a>> {
    let ExprKind::Block { statements, tail } = &block.kind else {
        return None;
    };
    (!tasks::is_scope(block)).then_some(Arm {
        condition,
        block,
        statements,
        tail: Some(tail),
    })
}

/// Every branch of an `if … else if … else …` statement, in source order.
fn chain<'a>(value: &'a Expr, syntax: &StatementIfSyntax) -> Option<Vec<Arm<'a>>> {
    let count = syntax.branches().len();
    let mut arms = Vec::with_capacity(count + 1);
    let mut current = value;
    for (index, kind) in syntax.branches().iter().enumerate() {
        let ExprKind::If {
            condition,
            then_branch,
            else_branch,
        } = &current.kind
        else {
            return None;
        };
        let (statements, tail) = statement_if::branch(then_branch, *kind)?;
        arms.push(Arm {
            condition: Some(condition),
            block: then_branch,
            statements,
            tail,
        });
        if index + 1 < count {
            current = statement_if::continuation(else_branch)?;
        } else if let Some(kind) = syntax.alternative() {
            let (statements, tail) = statement_if::branch(else_branch, kind)?;
            arms.push(Arm {
                condition: None,
                block: else_branch,
                statements,
                tail,
            });
        }
    }
    Some(arms)
}

/// Prints the `if` of a statement, without its binding and its `;`, when a
/// comment is inside. Otherwise writes nothing and returns `false`.
pub(super) fn write_statement(
    output: &mut impl std::fmt::Write,
    statement: &Statement,
    depth: usize,
    placement: &comments::Placement,
) -> bool {
    placement.has_branch_comments() && write(output, of_statement(statement), depth, placement)
}

/// [`write_statement`] for the tail of a block.
pub(super) fn write_value(
    output: &mut impl std::fmt::Write,
    value: &Expr,
    depth: usize,
    placement: &comments::Placement,
) -> bool {
    placement.has_branch_comments() && write(output, of_value(value), depth, placement)
}

fn write(
    output: &mut impl std::fmt::Write,
    arms: Option<Vec<Arm<'_>>>,
    depth: usize,
    placement: &comments::Placement,
) -> bool {
    let Some(arms) = arms else {
        return false;
    };
    let marked = arms
        .first()
        .is_some_and(|arm| placement.opens_branches(arm.block.span.start));
    if !marked {
        return false;
    }
    for (index, arm) in arms.iter().enumerate() {
        if index > 0 {
            output.write_str(" else ").unwrap();
        }
        if let Some(condition) = arm.condition {
            output.write_str("if ").unwrap();
            write_record_literal_delimited_expr(output, condition);
            output.write_char(' ').unwrap();
        }
        writeln!(output, "{{").unwrap();
        write_statements(output, arm.statements, depth + 1, placement, false);
        if let Some(tail) = arm.tail {
            write_tail(output, tail, depth + 1, placement);
        }
        // The brace of an `else if` is that of the nested `if`, which prints
        // the comments before it.
        if !arm.is_else_if() {
            placement.closing(output, arm.block.span.end.saturating_sub(1), depth + 1);
        }
        write_indent(output, depth);
        output.write_char('}').unwrap();
    }
    true
}
