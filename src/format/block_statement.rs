//! Multi-line statement projection for canonical formatting.

use super::*;

#[path = "block_statement/branches.rs"]
pub(super) mod branches;
#[path = "block_statement/pairs.rs"]
pub(super) mod pairs;
#[path = "block_statement/tasks.rs"]
pub(super) mod tasks;

/// Renders one statement of a multi-line block body. Unsafe boundary
/// statements open their own indented braces; their ordinary block bodies
/// recurse through this same helper.
fn write_block_statement(
    output: &mut impl std::fmt::Write,
    statement: &Statement,
    depth: usize,
    placement: &comments::Placement,
) {
    if let Some((value, syntax)) = statement_if::prepare(statement) {
        write_indent(output, depth);
        if !branches::write_statement(output, statement, depth, placement) {
            statement_if::write(output, value, syntax);
        }
        writeln!(output).unwrap();
        return;
    }
    match statement {
        Statement::Let { value, .. } => {
            write_indent(output, depth);
            expression_statement::write_let_prefix(output, statement);
            if !branches::write_statement(output, statement, depth, placement) {
                write_expr(output, value, 0);
            }
            writeln!(output, ";").unwrap();
        }
        Statement::Assign {
            name, field, value, ..
        } => {
            write_indent(output, depth);
            match field {
                Some(field) => write!(output, "{name}.{} = ", field.name).unwrap(),
                None => write!(output, "{name} = ").unwrap(),
            }
            if !branches::write_statement(output, statement, depth, placement) {
                write_expr(output, value, 0);
            }
            writeln!(output, ";").unwrap();
        }
        Statement::Unsafe { audit, body, .. } => {
            write_indent(output, depth);
            write!(output, "@audit(\"").unwrap();
            write_escaped(output, audit);
            writeln!(output, "\") unsafe {{").unwrap();
            let ExprKind::Block { statements, tail } = &body.kind else {
                unreachable!("unsafe bodies always parse as blocks");
            };
            write_block_items(output, statements, tail, depth + 1, placement, false);
            placement.closing(output, body.span.end.saturating_sub(1), depth + 1);
            write_indent(output, depth);
            writeln!(output, "}}").unwrap();
        }
        Statement::While {
            condition, body, ..
        } => {
            let (clauses, condition) = loop_invariants::of_loop(condition, body);
            write_indent(output, depth);
            write!(output, "while ").unwrap();
            tasks::write_head(output, condition);
            for clause in clauses {
                write!(output, " invariant ").unwrap();
                write_record_literal_delimited_expr(output, clause);
            }
            let ExprKind::Block { statements, tail } = &body.kind else {
                unreachable!("while bodies always parse as blocks");
            };
            let (measure, statements) = crate::ast::measure::split(statements);
            if let Some(measure) = measure {
                write!(output, " decreases ").unwrap();
                write_record_literal_delimited_expr(output, measure);
            }
            writeln!(output, " {{").unwrap();
            write_block_items(output, statements, tail, depth + 1, placement, false);
            placement.closing(output, body.span.end.saturating_sub(1), depth + 1);
            write_indent(output, depth);
            writeln!(output, "}}").unwrap();
        }
        Statement::For {
            item, values, body, ..
        }
        | Statement::ForBorrow {
            item, values, body, ..
        }
        | Statement::ForOwn {
            item, values, body, ..
        } => {
            write_indent(output, depth);
            write_traversal_header(output, statement, item);
            tasks::write_head(output, values);
            writeln!(output, " {{").unwrap();
            let ExprKind::Block { statements, tail } = &body.kind else {
                unreachable!("for bodies always parse as blocks");
            };
            write_block_items(output, statements, tail, depth + 1, placement, false);
            placement.closing(output, body.span.end.saturating_sub(1), depth + 1);
            write_indent(output, depth);
            writeln!(output, "}}").unwrap();
        }
    }
}

pub(super) fn write_traversal_header(
    output: &mut impl std::fmt::Write,
    statement: &Statement,
    item: &str,
) {
    let prefix = match statement {
        Statement::ForOwn { .. } => "for own",
        Statement::ForBorrow { .. } => "for borrow",
        _ => "for",
    };
    write!(output, "{prefix} {item}").unwrap();
    if let Statement::ForBorrow {
        index: Some(index), ..
    } = statement
    {
        write!(output, " at {}", index.name).unwrap();
    }
    write!(output, " in ").unwrap();
}

/// Renders the statements and tail of a block body at `depth`, with the
/// comments that lead or trail each of them.
pub(super) fn write_block_items(
    output: &mut impl std::fmt::Write,
    statements: &[Statement],
    tail: &Expr,
    depth: usize,
    placement: &comments::Placement,
    compact: bool,
) {
    write_statements(output, statements, depth, placement, compact);
    write_tail(output, tail, depth, placement);
}

/// The statements of [`write_block_items`].
fn write_statements(
    output: &mut impl std::fmt::Write,
    statements: &[Statement],
    depth: usize,
    placement: &comments::Placement,
    compact: bool,
) {
    let mut index = 0;
    while let Some(statement) = statements.get(index) {
        if loop_invariants::is_minted(statement) {
            index += 1;
            continue;
        }
        let start = statement_span(statement).start;
        placement.leading(output, start, depth);
        let pair = if compact {
            pairs::binding(&statements[index..])
        } else {
            None
        };
        if let Some((left, right, value)) = pair {
            write_indent(output, depth);
            write!(output, "let ({left}, {right}) = ").unwrap();
            write_expr(output, value, 0);
            writeln!(output, ";").unwrap();
            index += 3;
        } else if let Some(range) = range_for::prepare(&statements[index..]) {
            write_indent(output, depth);
            write!(output, "for {} in ", range.item).unwrap();
            write_expr(output, range.first, 0);
            if let Some(limit) = range.limit {
                write!(output, "..").unwrap();
                write_expr(output, limit, 0);
            }
            writeln!(output, " {{").unwrap();
            write_block_items(
                output,
                range.statements,
                range.tail,
                depth + 1,
                placement,
                false,
            );
            placement.closing(output, range.body.span.end.saturating_sub(1), depth + 1);
            write_indent(output, depth);
            writeln!(output, "}}").unwrap();
            index += range.width;
        } else {
            write_block_statement(output, statement, depth, placement);
            index += 1;
        }
        placement.trailing(output, start, depth);
    }
}

/// The tail of [`write_block_items`].
fn write_tail(
    output: &mut impl std::fmt::Write,
    tail: &Expr,
    depth: usize,
    placement: &comments::Placement,
) {
    placement.leading(output, tail.span.start, depth);
    write_indent(output, depth);
    if !branches::write_value(output, tail, depth, placement) {
        write_expr(output, tail, 0);
    }
    writeln!(output).unwrap();
    placement.trailing(output, tail.span.start, depth);
}

/// The invariant `index` of a `while` that stands in one line, or its body.
pub(super) fn write_while_clause<'a>(
    output: &mut impl std::fmt::Write,
    frames: &mut FormatFrameStack<ExprFormatFrame<'a>>,
    condition: &'a Expr,
    (body, index): (&'a Expr, usize),
) {
    use ExprFormatFrame as Frame;
    let (clauses, _) = loop_invariants::of_loop(condition, body);
    let Some(clause) = clauses.get(index).copied() else {
        frames.push(Frame::WhileBody(body));
        return;
    };
    write!(output, " invariant ").unwrap();
    frames.push(Frame::WhileClauses(condition, body, index + 1));
    if contains_record_construction(clause) {
        write!(output, "(").unwrap();
        frames.push(Frame::Close(')'));
    }
    frames.push(Frame::Expr(clause, 0));
}

pub(super) fn statement_span(statement: &Statement) -> crate::ast::Span {
    match statement {
        Statement::Let { span, .. }
        | Statement::Assign { span, .. }
        | Statement::Unsafe { span, .. }
        | Statement::While { span, .. }
        | Statement::For { span, .. }
        | Statement::ForBorrow { span, .. }
        | Statement::ForOwn { span, .. } => *span,
    }
}
