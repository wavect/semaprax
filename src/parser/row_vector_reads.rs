//! Reads of a row that owns data, as part of a larger value
//! (`docs/LIST-SYNTAX-V1.md`, a vector in a row).
//!
//! ```text
//! teams[i].scores          { let _row: Team = vec_clone_at<Team>(teams, i); _row.scores }
//! teams[i].scores[j]       { let _row: Team = …; vec_get<i64>(_row.scores, j) }
//! teams[i].names[j]        { let _row: Team = …; vec_string_at(_row.names, j) }
//! teams[i].names.join(", ")  the same block with string_join(_row.names, ", ")
//! teams[i].members[j].name { let _row: Team = …;
//!                            string_from_str(vec_field<Member>(_row.members, j, "name")) }
//! teams[i].scores.len()    { let _row: Team = …; vec_len<i64>(_row.scores) }
//! people[i] with { n: 7 }  { let _row: P = vec_clone_at<P>(people, i); _row with { n: 7 } }
//! ```
//!
//! No operation lends a vector out of a row, and an update takes a named base,
//! so the row is copied once and dropped with the block. The index `j` runs
//! after that copy, as it stands behind it in the source.

use crate::ast::{BinaryOp, Expr, ExprKind, LetSyntax, Span, Statement, Type};
use crate::diagnostic::Diagnostic;
use crate::lexer::TokenKind;
use crate::vec_ops::{CLONE_AT_NAME, GET_NAME, LEN_NAME};

use super::list_syntax::vec_element;
use super::text_spellings::{joined::JOIN, lists::STRING_AT};
use super::Parser;

/// `value` behind the statement it needs.
pub(super) fn block(statement: Option<Statement>, value: Expr) -> Expr {
    let span = value.span;
    match statement {
        None => value,
        Some(statement) => Expr {
            kind: ExprKind::Block {
                statements: vec![statement],
                tail: Box::new(value),
            },
            span,
        },
    }
}

impl Parser {
    /// A name for the copied row `value`, and the statement that binds it. Any
    /// other value stays.
    pub(super) fn named_row(&mut self, value: &mut Expr) -> Option<Statement> {
        let element = match &value.kind {
            ExprKind::Call {
                name,
                type_arguments,
                ..
            } if name == CLONE_AT_NAME => type_arguments.first()?.clone(),
            _ => return None,
        };
        let (name, span) = (self.discard_name(), value.span);
        let row = Expr {
            kind: ExprKind::Var(name.clone()),
            span,
        };
        Some(Statement::Let {
            syntax: LetSyntax::Authored,
            name,
            name_span: span,
            mutable: false,
            declared: Some(element),
            value: std::mem::replace(value, row),
            span,
        })
    }

    /// `.field` behind the row that `args` of `vec_clone_at` name, where the
    /// field is a vector that is copied with its row, with a read of it that
    /// follows.
    pub(super) fn row_vector_read(
        &mut self,
        element: &Type,
        args: &[Expr],
        span: Span,
    ) -> Result<Option<Expr>, Diagnostic> {
        let kind = |ahead: usize| {
            self.tokens
                .get(self.cursor + ahead)
                .map(|token| &token.kind)
        };
        let (Some(TokenKind::Dot), Some(TokenKind::Ident(field))) = (kind(0), kind(1)) else {
            return Ok(None);
        };
        let (field, calls) = (field.clone(), kind(2) == Some(&TokenKind::LParen));
        let record = match element {
            Type::Named { name, arguments } if arguments.is_empty() && !calls => name.clone(),
            _ => return Ok(None),
        };
        let list = self.plain_list_field(&record, &field);
        let list = list.filter(|list| self.copied_list(list));
        let Some(scalar) = list.as_ref().and_then(vec_element).cloned() else {
            return Ok(None);
        };
        if self.introduces(CLONE_AT_NAME) {
            return Ok(None);
        }
        let call = |name: &str, of: &Type, args: Vec<Expr>, span: Span| Expr {
            kind: ExprKind::Call {
                name: name.to_owned(),
                type_arguments: vec![of.clone()],
                args,
            },
            span,
        };
        let mut row = call(CLONE_AT_NAME, element, args.to_vec(), span);
        let statement = self.named_row(&mut row);
        self.bump();
        let field_span = self.bump().span;
        let vector = Expr {
            kind: ExprKind::Project {
                base: Box::new(row),
                field,
                field_span,
            },
            span: span.merge(field_span),
        };
        if self.at(&TokenKind::LBracket) {
            let (index, end) = self.bracket_index()?;
            let span = span.merge(end);
            let read = if self.text_row(&scalar) {
                self.text_row_read(&scalar, vec![vector, index], span)?
            } else {
                call(GET_NAME, &scalar, vec![vector, index], span)
            };
            return Ok(Some(block(statement, read)));
        }
        let kind = |ahead: usize| {
            self.tokens
                .get(self.cursor + ahead)
                .map(|token| &token.kind)
        };
        let joins = scalar == Type::String
            && matches!(kind(1), Some(TokenKind::Ident(method)) if method == "join")
            && (kind(0), kind(2)) == (Some(&TokenKind::Dot), Some(&TokenKind::LParen));
        if joins {
            for _ in 0..3 {
                self.bump();
            }
            let separator = self.expression(0)?;
            let close = self.expect(&TokenKind::RParen, "`)` after method arguments")?;
            let span = span.merge(close.span);
            self.strings.text_methods.read(JOIN, span);
            let mut read = call(JOIN, &scalar, vec![vector, separator], span);
            if let ExprKind::Call { type_arguments, .. } = &mut read.kind {
                type_arguments.clear();
            }
            return Ok(Some(block(statement, read)));
        }
        let method = match (kind(0), kind(1), kind(2), kind(3)) {
            (
                Some(TokenKind::Dot),
                Some(TokenKind::Ident(method)),
                Some(TokenKind::LParen),
                Some(TokenKind::RParen),
            ) if matches!(method.as_str(), "len" | "is_empty") => method.clone(),
            _ => return Ok(Some(block(statement, vector))),
        };
        let mut end = field_span;
        for _ in 0..4 {
            end = self.bump().span;
        }
        let span = span.merge(end);
        let mut read = call(LEN_NAME, &scalar, vec![vector], span);
        if method == "is_empty" {
            let zero = Expr {
                kind: ExprKind::Usize(0),
                span,
            };
            read = super::lazy_run::pair(read, BinaryOp::Eq, zero);
        }
        Ok(Some(block(statement, read)))
    }

    /// The element that `args` name in a vector of a copied row, with the cursor
    /// behind its `]`: a text, one field, or the whole record. The row ends with
    /// its block, so a text is copied out of it.
    fn text_row_read(
        &mut self,
        element: &Type,
        args: Vec<Expr>,
        span: Span,
    ) -> Result<Expr, Diagnostic> {
        let call = |name: &str, type_arguments: Vec<Type>| Expr {
            kind: ExprKind::Call {
                name: name.to_owned(),
                type_arguments,
                args,
            },
            span,
        };
        if *element == Type::String {
            self.strings.text_methods.read(STRING_AT, span);
            return Ok(call(STRING_AT, Vec::new()));
        }
        let kind = |ahead: usize| {
            self.tokens
                .get(self.cursor + ahead)
                .map(|token| &token.kind)
        };
        let field = matches!(kind(1), Some(TokenKind::Ident(_)))
            && self.at(&TokenKind::Dot)
            && kind(2) != Some(&TokenKind::LParen);
        if !field {
            return Ok(call(CLONE_AT_NAME, vec![element.clone()]));
        }
        self.bump();
        let (field, field_span) = self.ident("field name")?;
        let row = call(GET_NAME, vec![element.clone()]);
        let mut read = self.field_read(row, field, field_span);
        self.own_text(&mut read);
        Ok(read)
    }

    /// The element type of the vector that a block of [`Self::row_vector_read`]
    /// gives.
    pub(super) fn row_vector_element(&mut self, value: &Expr) -> Option<Type> {
        let ExprKind::Block { statements, tail } = &value.kind else {
            return None;
        };
        let (
            [Statement::Let {
                name,
                declared:
                    Some(Type::Named {
                        name: record,
                        arguments,
                    }),
                ..
            }],
            ExprKind::Project { base, field, .. },
        ) = (statements.as_slice(), &tail.kind)
        else {
            return None;
        };
        if !arguments.is_empty() || !matches!(&base.kind, ExprKind::Var(base) if base == name) {
            return None;
        }
        self.plain_list_field(record, field)
            .as_ref()
            .and_then(vec_element)
            .cloned()
    }
}
