//! Project the parser-normalized range, text and vector loops back to
//! `for i in a..b { … }`, `for ch in text { … }` and `for name in names { … }`.
use super::{ExprFormatFrame as Frame, FormatFrameStack, Statement};
use crate::ast::text_for::TextFor;
use crate::ast::{BinaryOp, Expr, ExprKind, LetSyntax};
use std::collections::HashMap;

pub(super) struct RangeFor<'a> {
    pub item: &'a str,
    pub first: &'a Expr,
    /// The exclusive limit of a range; `None` for a text or vector loop.
    pub limit: Option<&'a Expr>,
    /// A loop over the elements of a string vector.
    pub vector: bool,
    pub body: &'a Expr,
    /// The authored statements, without the item binding and the step.
    pub statements: &'a [Statement],
    pub tail: &'a Expr,
    /// Statements the normalized loop occupies in its block.
    pub width: usize,
}

fn minted<'a>(statement: &'a Statement, mutability: bool) -> Option<(&'a str, &'a Expr)> {
    match statement {
        Statement::Let {
            syntax: LetSyntax::RangeFor,
            name,
            mutable,
            declared: None,
            value,
            ..
        } if *mutable == mutability => Some((name, value)),
        _ => None,
    }
}

pub(super) fn reads(expression: &Expr, name: &str) -> bool {
    matches!(&expression.kind, ExprKind::Var(read) if read == name)
}

/// The step literal `parser::for_loop` mints for these bounds.
fn steps(step: &Expr, first: &Expr, limit: &Expr) -> bool {
    let expected = [&first.kind, &limit.kind]
        .into_iter()
        .find_map(|bound| match bound {
            ExprKind::Usize(_) => Some(ExprKind::Usize(1)),
            ExprKind::Int32(_) => Some(ExprKind::Int32(1)),
            ExprKind::Uint8(_) => Some(ExprKind::Uint8(1)),
            _ => None,
        })
        .unwrap_or(ExprKind::Int(1));
    step.kind == expected
}

/// Authenticate the complete normal form. Anything else, such as a program
/// transformation that changed the step, prints as its ordinary statements.
pub(super) fn prepare(statements: &[Statement]) -> Option<RangeFor<'_>> {
    range(statements).or_else(|| text(statements))
}

fn text(statements: &[Statement]) -> Option<RangeFor<'_>> {
    let (items, width) = match scope(statements.first()?) {
        Some(items) => (items, 1),
        None => (statements.get(..3)?, 3),
    };
    let (
        Statement::While {
            condition, body, ..
        },
        bindings,
    ) = items.split_last()?
    else {
        return None;
    };
    let ExprKind::Block { statements, tail } = &body.kind else {
        return None;
    };
    let (form, first) = TextFor::authenticate(bindings, condition, statements.get(..2)?)?;
    if form.view.is_some() != (width == 1) || super::contains_record_construction(first) {
        return None;
    }
    let (item, _) = minted(&statements[0], false)?;
    Some(RangeFor {
        item,
        first,
        limit: None,
        vector: false,
        body,
        statements: &statements[2..],
        tail,
        width,
    })
}

/// The statements of the generated `if true { … }` around a text loop.
fn scope(statement: &Statement) -> Option<&[Statement]> {
    let (value, syntax) = super::statement_if::prepare(statement)?;
    let ExprKind::If {
        condition,
        then_branch,
        ..
    } = &value.kind
    else {
        return None;
    };
    let ExprKind::Block { statements, .. } = &then_branch.kind else {
        return None;
    };
    (condition.kind == ExprKind::Bool(true)
        && syntax.branches() == [crate::ast::BranchTail::Absent]
        && syntax.alternative().is_none())
    .then_some(statements)
}

fn range(statements: &[Statement]) -> Option<RangeFor<'_>> {
    let [counter, limit, repeat, ..] = statements else {
        return None;
    };
    let (counter, first) = minted(counter, true)?;
    let (limit_name, limit) = minted(limit, false)?;
    let Statement::While {
        condition, body, ..
    } = repeat
    else {
        return None;
    };
    let ExprKind::Binary {
        op: BinaryOp::Lt,
        left,
        right,
    } = &condition.kind
    else {
        return None;
    };
    let ExprKind::Block { statements, tail } = &body.kind else {
        return None;
    };
    let [binding, advance, statements @ ..] = statements.as_slice() else {
        return None;
    };
    let (item, current) = minted(binding, false)?;
    let Statement::Assign {
        name,
        field: None,
        value,
        ..
    } = advance
    else {
        return None;
    };
    let ExprKind::Binary {
        op: BinaryOp::Add,
        left: previous,
        right: step,
    } = &value.kind
    else {
        return None;
    };
    let (source, end) = if reads(current, counter) {
        (first, Some(limit))
    } else {
        (
            super::vec_for::source(first, limit, current, counter)?,
            None,
        )
    };
    (reads(left, counter)
        && reads(right, limit_name)
        && name == counter
        && reads(previous, counter)
        && steps(step, first, limit)
        && !super::contains_record_construction(first)
        && !super::contains_record_construction(limit))
    .then_some(RangeFor {
        item,
        first: source,
        limit: end,
        vector: end.is_none(),
        body,
        statements,
        tail,
        width: 3,
    })
}

/// Queue the inline rendering of a prepared loop and what follows it.
pub(super) fn begin<'a>(
    frames: &mut FormatFrameStack<Frame<'a>>,
    range: &RangeFor<'a>,
    lengths: Option<&mut HashMap<(usize, u8), usize>>,
    block: &'a [Statement],
) {
    if let Some(lengths) = lengths {
        if range.limit.is_some() {
            measure_erased(block, lengths);
        } else if range.vector {
            super::vec_for::measure_erased(block, lengths);
        } else {
            measure_erased_text(block, range.body, lengths);
        }
    }
    frames.push(Frame::RangeBody(range.body));
    if let Some(limit) = range.limit {
        frames.push(Frame::Expr(limit, 0));
        frames.push(Frame::Fields(&[], 0, ".."));
    }
    frames.push(Frame::Expr(range.first, 0));
}

/// Omitted normalization nodes occupy zero source bytes.
fn measure_erased(block: &[Statement], lengths: &mut HashMap<(usize, u8), usize>) {
    let mut erase = |root: &Expr| {
        lengths.insert((root as *const Expr as usize, 0), 0);
        if let ExprKind::Binary { op, left, right } = &root.kind {
            let precedence = op.precedence();
            for (operand, precedence) in [(left, precedence), (right, precedence + 1)] {
                lengths.insert((operand.as_ref() as *const Expr as usize, precedence), 0);
            }
        }
    };
    let Statement::While {
        condition, body, ..
    } = &block[2]
    else {
        unreachable!("prepared range loop");
    };
    erase(condition);
    let ExprKind::Block { statements, .. } = &body.kind else {
        unreachable!("prepared range loop");
    };
    erase(statements[0].value());
    erase(statements[1].value());
}

/// Every generated node of a text loop; the visible source overwrites its own
/// entries when it is printed.
fn measure_erased_text(
    block: &[Statement],
    body: &Expr,
    lengths: &mut HashMap<(usize, u8), usize>,
) {
    let mut erase = |root: &Expr| {
        lengths.extend(
            super::rendered_expr_lengths(root, 0)
                .into_keys()
                .map(|key| (key, 0)),
        );
    };
    let mut scoped = None;
    let items = scope(&block[0]).map_or(block, |items| {
        scoped = Some(block[0].value());
        items
    });
    for statement in items {
        match statement {
            Statement::While { condition, .. } => {
                erase(condition);
                break;
            }
            _ => erase(statement.value()),
        }
    }
    let ExprKind::Block { statements, .. } = &body.kind else {
        unreachable!("prepared text loop");
    };
    erase(statements[0].value());
    erase(statements[1].value());
    let Some(value) = scoped else { return };
    lengths.insert((value as *const Expr as usize, 0), 0);
    let ExprKind::If {
        condition,
        then_branch,
        else_branch,
    } = &value.kind
    else {
        unreachable!("prepared text scope");
    };
    lengths.insert((condition.as_ref() as *const Expr as usize, 0), 0);
    for branch in [then_branch, else_branch] {
        lengths.insert((branch.as_ref() as *const Expr as usize, 0), 0);
        let ExprKind::Block { tail, .. } = &branch.kind else {
            unreachable!("prepared text scope");
        };
        lengths.insert((tail.as_ref() as *const Expr as usize, 0), 0);
    }
}

/// The braces and authored items of the loop body.
pub(super) fn open_body<'a>(frames: &mut FormatFrameStack<Frame<'a>>, body: &'a Expr) {
    let ExprKind::Block { statements, tail } = &body.kind else {
        unreachable!("prepared range loop");
    };
    frames.push(Frame::Block(&statements[2..], Some(tail), 0));
}
