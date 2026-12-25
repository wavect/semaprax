//! `teams[i].scores.push(x);` and `teams[i].scores[j] = x;` on a `Vec` of a
//! record that owns a vector (`docs/LIST-SYNTAX-V1.md`, a vector in a row).
//!
//! ```text
//! let _i = i;                                      where the index is no name or number
//! let _row: Team = vec_clone_at<Team>(teams, _i);
//! let mut _list: Vec<i64> = _row.scores;
//! _list.push(x);
//! teams = vec_replace<Team>(teams, _i, Team { name: _row.name, scores: _list });
//! ```
//!
//! No operation writes into a row in place, so the row is copied once, as for
//! `grid[row][column] = x;`. `push` (which makes room), `pop`, `clear`, `sort`
//! and an element take this form.

use crate::ast::{Expr, ExprKind, FieldInitializer, LetSyntax, Span, Statement, Type};
use crate::diagnostic::Diagnostic;
use crate::lexer::TokenKind;
use crate::vec_ops::{ast_copy_vec, CLONE_AT_NAME, PUSH_NAME, REPLACE_NAME};

use super::list_syntax::vec_element;
use super::row_writes::repeatable;
use super::Parser;

/// `rows[index].field` at the cursor, before a change of the vector there.
struct Target {
    element: Type,
    record: String,
    /// The type of the vector.
    list: Type,
}

fn call(name: &str, element: &Type, args: Vec<Expr>, span: Span) -> Expr {
    Expr {
        kind: ExprKind::Call {
            name: name.to_owned(),
            type_arguments: vec![element.clone()],
            args,
        },
        span,
    }
}

impl Parser {
    /// The names of all fields of the record `name` of this file, in order.
    fn declared_fields(&self, name: &str) -> Vec<String> {
        let Some(open) = self.record_opens(name) else {
            return Vec::new();
        };
        let body = open + 1..self.strings.closing(open).min(self.tokens.len());
        body.filter(|index| self.tokens[*index].kind == TokenKind::Colon)
            .filter_map(|index| match &self.tokens[index - 1].kind {
                TokenKind::Ident(field) => Some(field.clone()),
                _ => None,
            })
            .collect()
    }

    fn row_vector_target(&mut self) -> Option<Target> {
        let TokenKind::Ident(rows) = &self.current().kind else {
            return None;
        };
        let kind = |at: usize| self.tokens.get(at).map(|token| &token.kind);
        if kind(self.cursor + 1) != Some(&TokenKind::LBracket) {
            return None;
        }
        let mut depth = 0usize;
        let behind = (self.cursor + 1..self.tokens.len()).find_map(|at| {
            match self.tokens[at].kind {
                TokenKind::LBracket => depth += 1,
                TokenKind::RBracket => depth -= 1,
                TokenKind::Semicolon | TokenKind::Eof => return Some(None),
                _ => {}
            }
            (depth == 0).then_some(Some(at + 1))
        })??;
        let (Some(TokenKind::Dot), Some(TokenKind::Ident(field))) =
            (kind(behind), kind(behind + 1))
        else {
            return None;
        };
        let changes = match (kind(behind + 2), kind(behind + 3), kind(behind + 4)) {
            (Some(TokenKind::LBracket), _, _) => self.assigned_index(behind + 2).is_some(),
            (Some(TokenKind::Dot), Some(TokenKind::Ident(method)), Some(TokenKind::LParen)) => {
                match method.as_str() {
                    "push" => true,
                    "pop" | "clear" | "sort" => {
                        kind(behind + 5) == Some(&TokenKind::RParen)
                            && kind(behind + 6) == Some(&TokenKind::Semicolon)
                    }
                    _ => false,
                }
            }
            _ => false,
        };
        if !changes {
            return None;
        }
        let field = field.clone();
        let element = self.strings.element(rows, self.cursor)?.clone();
        let record = match &element {
            Type::Named { name, arguments } if arguments.is_empty() => name.clone(),
            _ => return None,
        };
        // The new row names every field, so this file declares the record.
        self.record_opens(&record)?;
        let list = self.plain_list_field(&record, &field)?;
        ast_copy_vec(&list).then_some(Target {
            element,
            record,
            list,
        })
    }

    /// One of the statements of this module at the cursor. Any other is left.
    pub(super) fn row_vector_change(
        &mut self,
        statements: &mut Vec<Statement>,
    ) -> Result<bool, Diagnostic> {
        let Some(target) = self.row_vector_target() else {
            return Ok(false);
        };
        let Some(scalar) = vec_element(&target.list).cloned() else {
            return Ok(false);
        };
        let Target {
            element,
            record,
            list,
        } = target;
        let (rows, rows_span) = self.ident("assignable binding name")?;
        self.refuse_traversed(&rows, rows_span)?;
        let first = self.cursor;
        let (mut index, close) = self.bracket_index()?;
        if !repeatable(&index) || self.uses(first, &rows, false) {
            index = self.bind(index, statements);
        }
        self.expect(&TokenKind::Dot, "`.` before field name")?;
        let (field, field_span) = self.ident("field name")?;
        let span = rows_span.merge(field_span);
        let var = |name: &str| Expr {
            kind: ExprKind::Var(name.to_owned()),
            span,
        };
        let (row, vector) = (self.discard_name(), self.discard_name());
        let read = |field: &str| Expr {
            kind: ExprKind::Project {
                base: Box::new(var(&row)),
                field: field.to_owned(),
                field_span: span,
            },
            span,
        };
        let bind = |name: &str, mutable: bool, declared: &Type, value: Expr| Statement::Let {
            syntax: LetSyntax::Authored,
            name: name.to_owned(),
            name_span: span,
            mutable,
            declared: Some(declared.clone()),
            value,
            span,
        };
        let copy = call(
            CLONE_AT_NAME,
            &element,
            vec![var(&rows), index.clone()],
            rows_span.merge(close),
        );
        statements.push(bind(&row, false, &element, copy));
        statements.push(bind(&vector, true, &list, read(&field)));
        // The vector has its name from here on, as a `let` would give it.
        let until = self.strings.closing(self.cursor);
        self.strings
            .learn(&vector, self.cursor, until, list.clone());
        let change = if self.at(&TokenKind::LBracket) {
            self.index_assignment(vector.clone(), span)?
        } else {
            self.row_vector_method(&vector, &scalar, span)?
        };
        statements.push(change);
        let fields = self.declared_fields(&record);
        let fields = fields.into_iter().map(|name| FieldInitializer {
            value: if name == field {
                var(&vector)
            } else {
                read(&name)
            },
            name,
            name_span: span,
            span,
        });
        let next = Expr {
            kind: ExprKind::ConstructRecord {
                type_name: record,
                type_span: span,
                type_arguments: Vec::new(),
                fields: fields.collect(),
            },
            span,
        };
        statements.push(Statement::Assign {
            value: call(REPLACE_NAME, &element, vec![var(&rows), index, next], span),
            name: rows,
            name_span: rows_span,
            field: None,
            span,
        });
        Ok(true)
    }

    /// `.push(x);`, `.pop();`, `.clear();` or `.sort();` on the vector `name`,
    /// with the cursor at the `.`.
    fn row_vector_method(
        &mut self,
        name: &str,
        scalar: &Type,
        span: Span,
    ) -> Result<Statement, Diagnostic> {
        self.bump();
        let (method, method_span) = self.ident("method name")?;
        self.expect(&TokenKind::LParen, "`(` after method name")?;
        let mut args = Vec::new();
        if method == "push" {
            args.push(self.expression(0)?);
        }
        let close = self
            .expect(&TokenKind::RParen, "`)` after method arguments")?
            .span;
        let end = self
            .expect(&TokenKind::Semicolon, "`;` after a change of a vector")?
            .span;
        let receiver = Expr {
            kind: ExprKind::Var(name.to_owned()),
            span,
        };
        if let Some(value) = args.pop() {
            let push = Statement::Assign {
                name: name.to_owned(),
                name_span: span,
                field: None,
                value: call(
                    PUSH_NAME,
                    scalar,
                    vec![receiver.clone(), value],
                    span.merge(close),
                ),
                span: span.merge(end),
            };
            return Ok(match self.reserve_of(scalar) {
                Some(reserve) => self.growing_push(name, &receiver, scalar, reserve, push),
                None => push,
            });
        }
        let value = Expr {
            kind: ExprKind::MethodCall {
                receiver: Box::new(receiver),
                method,
                method_span,
                type_arguments: Vec::new(),
                args,
            },
            span: span.merge(close),
        };
        self.push_statement(value, end)
            .map_err(|value| self.expression_statement(&value))
    }
}
