//! Multi-line statement projection for canonical formatting.

use super::*;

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
        statement_if::write(output, value, syntax);
        writeln!(output).unwrap();
        return;
    }
    match statement {
        Statement::Let { value, .. } => {
            write_indent(output, depth);
            expression_statement::write_let_prefix(output, statement);
            write_expr(output, value, 0);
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
            write_expr(output, value, 0);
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
            write_block_items(output, statements, tail, depth + 1, placement);
            placement.closing(output, body.span.end.saturating_sub(1), depth + 1);
            write_indent(output, depth);
            writeln!(output, "}}").unwrap();
        }
        Statement::While {
            condition, body, ..
        } => {
            write_indent(output, depth);
            write!(output, "while ").unwrap();
            write_expr(output, condition, 0);
            let ExprKind::Block { statements, tail } = &body.kind else {
                unreachable!("while bodies always parse as blocks");
            };
            let (measure, statements) = crate::ast::measure::split(statements);
            if let Some(measure) = measure {
                write!(output, " decreases ").unwrap();
                write_record_literal_delimited_expr(output, measure);
            }
            writeln!(output, " {{").unwrap();
            write_block_items(output, statements, tail, depth + 1, placement);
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
            write_expr(output, values, 0);
            writeln!(output, " {{").unwrap();
            let ExprKind::Block { statements, tail } = &body.kind else {
                unreachable!("for bodies always parse as blocks");
            };
            write_block_items(output, statements, tail, depth + 1, placement);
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
) {
    let mut index = 0;
    while let Some(statement) = statements.get(index) {
        let start = statement_span(statement).start;
        placement.leading(output, start, depth);
        if let Some(range) = range_for::prepare(&statements[index..]) {
            write_indent(output, depth);
            write!(output, "for {} in ", range.item).unwrap();
            write_expr(output, range.first, 0);
            if let Some(limit) = range.limit {
                write!(output, "..").unwrap();
                write_expr(output, limit, 0);
            }
            writeln!(output, " {{").unwrap();
            write_block_items(output, range.statements, range.tail, depth + 1, placement);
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
    placement.leading(output, tail.span.start, depth);
    write_indent(output, depth);
    write_expr(output, tail, 0);
    writeln!(output).unwrap();
    placement.trailing(output, tail.span.start, depth);
}
