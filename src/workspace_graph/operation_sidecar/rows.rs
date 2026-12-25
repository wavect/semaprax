//! Rows of a `Vec` of records: the field names inside the literal keys of the
//! row operations, field reads by name, and the loops that lend a row.
use super::*;
use crate::ast::Statement;
use hir::{ResolvedExprKind as R, ResolvedStatement, VecFieldReadOrigin};

type Checked<T> = Result<T, Vec<Diagnostic>>;

/// The arguments of a call that are evaluated. `vec_sort_by`, `vec_unique_by`
/// and `vec_update_field` end with literal keys, which the checked call holds
/// as field identities. Each key becomes a site of its field.
#[allow(clippy::too_many_arguments)]
pub(super) fn evaluated_arguments<'a>(
    program: &Program,
    callee: &str,
    args: &'a [Expr],
    tokens: &[crate::lexer::Token],
    owner: &str,
    index: &BTreeMap<String, usize>,
    declarations: &mut [WorkspaceOperationDeclaration],
) -> Checked<&'a [Expr]> {
    use crate::vec_ops::{field_unique, field_update, sort_keys, string_slot};
    // `str_as_bytes(vec_str_at(texts, at))` is one checked read.
    if callee == string_slot::BYTES_ID {
        return match args {
            [Expr {
                kind:
                    ExprKind::Call {
                        name,
                        type_arguments,
                        args,
                    },
                ..
            }] if name == string_slot::NAME && type_arguments.is_empty() => Ok(args.as_slice()),
            _ => Err(operation_sidecar_disagreement()),
        };
    }
    let sort = callee.starts_with(sort_keys::PREFIX);
    let single =
        callee.starts_with(field_unique::PREFIX) || callee.starts_with(field_update::PREFIX);
    if !sort && !single {
        return Ok(args);
    }
    let fields = sort_keys::bound_fields(callee).ok_or_else(operation_sidecar_disagreement)?;
    let (literal, evaluated) = args
        .split_last()
        .ok_or_else(operation_sidecar_disagreement)?;
    let (text, start) = plain_literal(literal, tokens)?;
    // `name:asc,other:desc` for a sort, and one name for the others.
    let mut offset = 0;
    let mut names = text.split(',').map(|item| {
        let at = offset;
        offset += item.len() + 1;
        let name = if sort {
            item.split_once(':').map_or("", |(name, _)| name)
        } else {
            item
        };
        (at, name)
    });
    for field in fields {
        let (at, name) = names.next().ok_or_else(operation_sidecar_disagreement)?;
        push_key(
            program,
            field,
            name,
            part(start, at, name),
            owner,
            index,
            declarations,
        )?;
    }
    if names.next().is_some() {
        return Err(operation_sidecar_disagreement());
    }
    Ok(evaluated)
}

/// The checked type arguments that the call has a text for. `vec_str_at` takes
/// none: its element is always `string`.
pub(super) fn written_types<'a>(
    callee: &str,
    resolved: &'a [hir::ResolvedType],
) -> &'a [hir::ResolvedType] {
    use crate::vec_ops::string_slot::{BYTES_ID, ID};
    if matches!(callee, ID | BYTES_ID) && resolved == [hir::ResolvedType::String] {
        return &[];
    }
    resolved
}

/// The bytes of `name` at `offset` in a literal of one line.
fn part(first: Span, offset: usize, name: &str) -> Span {
    Span {
        start: first.start + offset,
        end: first.start + offset + name.len(),
        line: first.line,
        column: first.column + offset,
    }
}

/// The text of a literal without escapes and its first byte.
/// An escape is longer than its value, so the length of the token decides.
fn plain_literal<'a>(source: &'a Expr, tokens: &[crate::lexer::Token]) -> Checked<(&'a str, Span)> {
    let ExprKind::String(text) = &source.kind else {
        return Err(operation_sidecar_disagreement());
    };
    tokens
        .binary_search_by_key(&source.span.start, |token| token.span.start)
        .ok()
        .map(|at| &tokens[at])
        .filter(|token| {
            matches!(&token.kind, crate::lexer::TokenKind::String(value) if value == text)
                && token.span.end - token.span.start == text.len() + 2
        })
        .map(|token| (text.as_str(), part(token.span, 1, text)))
        .ok_or_else(operation_sidecar_disagreement)
}

fn push_key(
    program: &Program,
    field: &str,
    name: &str,
    span: Span,
    owner: &str,
    index: &BTreeMap<String, usize>,
    declarations: &mut [WorkspaceOperationDeclaration],
) -> Checked<()> {
    let position = *index
        .get(field)
        .ok_or_else(operation_sidecar_disagreement)?;
    let declaration = &mut declarations[position];
    if declaration.kind != "record_field" || declaration.name != name {
        return Err(operation_sidecar_disagreement());
    }
    reserve_builder_structure(std::mem::size_of::<WorkspaceOperationOccurrence>())?;
    declaration.occurrences.push(WorkspaceOperationOccurrence {
        path: crate::bounded_output::budgeted_clone(&program.path),
        span,
        owner: Some(crate::bounded_output::budgeted_clone(owner)),
        shorthand_binding: None,
    });
    Ok(())
}

/// A field of a row: `vec_field<R>(rows, at, "name")`, or `row.name` in a loop
/// that lends the row. `str_as_bytes` around either is one checked read.
#[allow(clippy::too_many_arguments)]
pub(super) fn field_read(
    program: &Program,
    mut source: &Expr,
    resolved: &hir::ResolvedExpr,
    tokens: &[crate::lexer::Token],
    owner: &str,
    declaration_index: &BTreeMap<String, usize>,
    import_index: &BTreeMap<(String, ModuleUseKind, String, String), usize>,
    declarations: &mut [WorkspaceOperationDeclaration],
    imports: &mut [WorkspaceOperationImport],
) -> Checked<()> {
    let R::VecFieldRead {
        origin,
        element,
        field,
        bytes,
        args: resolved_args,
    } = &resolved.kind
    else {
        return Err(operation_sidecar_disagreement());
    };
    if *bytes {
        source = match &source.kind {
            ExprKind::Call {
                name,
                type_arguments,
                args,
            } if name == crate::byte_ops::ByteOp::StrAsBytes.name()
                && type_arguments.is_empty()
                && args.len() == 1 =>
            {
                &args[0]
            }
            _ => return Err(operation_sidecar_disagreement()),
        };
    }
    match (&source.kind, origin) {
        (
            ExprKind::Project {
                base, field_span, ..
            },
            VecFieldReadOrigin::Traversal,
        ) if matches!(base.kind, ExprKind::Var(_)) && is_row(resolved_args) => {
            push_member_operation_occurrence(
                program,
                field.as_str(),
                *field_span,
                tokens,
                owner,
                None,
                declaration_index,
                declarations,
            )
        }
        (
            ExprKind::Call {
                name,
                type_arguments,
                args,
            },
            VecFieldReadOrigin::Explicit,
        ) if name == crate::vec_field::NAME => {
            let ([ty], [rows, at, key], [resolved_rows, resolved_at]) = (
                type_arguments.as_slice(),
                args.as_slice(),
                resolved_args.as_slice(),
            ) else {
                return Err(operation_sidecar_disagreement());
            };
            let mut cursor =
                find_identifier_token(tokens, name, source.span.start, source.span.end)?.end;
            collect_operation_type_occurrences(
                program,
                ty,
                element,
                tokens,
                &mut cursor,
                source.span.end,
                Some(owner),
                declaration_index,
                import_index,
                declarations,
                imports,
            )?;
            for (argument, resolved_argument) in [(rows, resolved_rows), (at, resolved_at)] {
                collect_operation_expr_occurrences(
                    program,
                    argument,
                    resolved_argument,
                    tokens,
                    owner,
                    declaration_index,
                    import_index,
                    declarations,
                    imports,
                )?;
            }
            let (text, span) = plain_literal(key, tokens)?;
            let field = field.as_str();
            push_key(
                program,
                field,
                text,
                span,
                owner,
                declaration_index,
                declarations,
            )
        }
        _ => Err(operation_sidecar_disagreement()),
    }
}

/// The two places that stand for a lent row: its vector and its index.
fn is_row(args: &[hir::ResolvedExpr]) -> bool {
    args.len() == 2
        && args.iter().all(
            |argument| matches!(&argument.kind, R::Place(place) if place.projections.is_empty()),
        )
}

/// The name of a row, lent to a call or read from a vector of Copy records.
pub(super) fn is_row_name(source: &Expr, resolved: &hir::ResolvedExpr) -> bool {
    matches!(source.kind, ExprKind::Var(_))
        && source.span.start == resolved.span.start
        && match &resolved.kind {
            R::RowLoan { loan, args } => loan.is_bound() && is_row(args),
            R::Call { callee, args, .. } => {
                callee.as_str() == crate::vec_ops::GET_ID && is_row(args)
            }
            _ => false,
        }
}

/// The source and the body of a loop that consumes an iterator. The rest of
/// the checked loop, which steps the iterator, has no text of its own.
fn consuming_loop(resolved: &ResolvedStatement) -> Option<[&hir::ResolvedExpr; 2]> {
    let block = |expression: &'_ hir::ResolvedExpr| matches!(expression.kind, R::Block { .. });
    let named = |statement: &'_ ResolvedStatement, name: &str| matches!(statement, ResolvedStatement::Let { binding, .. } if binding.name == name);
    if !named(resolved, "#for-own") || !block(resolved.value()) {
        return None;
    }
    let R::Block { statements, .. } = &resolved.value().kind else {
        return None;
    };
    let [first, ResolvedStatement::While { body, .. } | ResolvedStatement::LexicalWhile { body, .. }] =
        statements.as_slice()
    else {
        return None;
    };
    let R::Call { callee, args, .. } = &first.value().kind else {
        return None;
    };
    let [source] = args.as_slice() else {
        return None;
    };
    if !named(first, "#for-own-step") || callee.as_str() != crate::iterator_ops::NEXT_ID {
        return None;
    }
    let R::Block { statements, .. } = &body.kind else {
        return None;
    };
    let [ResolvedStatement::Assign { value, .. }] = statements.as_slice() else {
        return None;
    };
    let R::Match { arms, .. } = &value.kind else {
        return None;
    };
    let [_, step] = arms.as_slice() else {
        return None;
    };
    let R::Block { statements, .. } = &step.value.kind else {
        return None;
    };
    let [authored] = statements.as_slice() else {
        return None;
    };
    named(authored, "#for-own-body").then(|| [source, authored.value()])
}

/// The authored children of a statement with their checked expressions. The
/// loops over a vector or a byte view are checked as a counted `while`, whose
/// other parts have no text of their own.
pub(super) fn statement_children<'a>(
    statement: &'a Statement,
    resolved: &'a ResolvedStatement,
) -> Checked<Vec<(&'a Expr, &'a hir::ResolvedExpr)>> {
    if let Statement::For { values, body, .. } | Statement::ForBorrow { values, body, .. } =
        statement
    {
        return loop_body(resolved)
            .filter(|_| matches!(values.kind, ExprKind::Var(_)))
            .map(|checked| vec![(body.as_ref(), checked)])
            .ok_or_else(operation_sidecar_disagreement);
    }
    if let Statement::ForOwn { values, body, .. } = statement {
        return consuming_loop(resolved)
            .map(|[source, checked]| vec![(values.as_ref(), source), (body.as_ref(), checked)])
            .ok_or_else(operation_sidecar_disagreement);
    }
    let same_kind = matches!(
        (statement, resolved),
        (Statement::Let { .. }, ResolvedStatement::Let { .. })
            | (Statement::Assign { .. }, ResolvedStatement::Assign { .. })
            | (Statement::Unsafe { .. }, ResolvedStatement::Unsafe { .. })
            | (
                Statement::While { .. },
                ResolvedStatement::While { .. } | ResolvedStatement::LexicalWhile { .. }
            )
    ) || matches!(resolved, ResolvedStatement::CopyDiscard { .. })
        && crate::hir::copy_discard_source(statement);
    if !same_kind || statement.child_count() != resolved.child_count() {
        return Err(operation_sidecar_disagreement());
    }
    (0..statement.child_count())
        .map(|index| statement.child(index).zip(resolved.child(index)))
        .collect::<Option<Vec<_>>>()
        .ok_or_else(operation_sidecar_disagreement)
}

fn loop_body(resolved: &ResolvedStatement) -> Option<&hir::ResolvedExpr> {
    let hidden = |statement: &'_ ResolvedStatement, name: &str| matches!(statement, ResolvedStatement::Let { binding, .. } if binding.name.starts_with(name));
    let block = |expression: &'_ hir::ResolvedExpr| matches!(expression.kind, R::Block { .. });
    if !hidden(resolved, "#for") || !block(resolved.value()) {
        return None;
    }
    let R::Block { statements, .. } = &resolved.value().kind else {
        return None;
    };
    let [_, _, ResolvedStatement::While { body, .. } | ResolvedStatement::LexicalWhile { body, .. }] =
        statements.as_slice()
    else {
        return None;
    };
    let R::Block { statements, .. } = &body.kind else {
        return None;
    };
    let [_, authored, _] = statements.as_slice() else {
        return None;
    };
    hidden(authored, "#for-body").then(|| authored.value())
}
