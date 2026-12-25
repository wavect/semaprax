//! `{"a": 1, "b": 2}`: a map with these entries.
//!
//! ```text
//! let m = {"a": 1};   let m = {
//!                         let mut entries = map_new<string, i64>(65536usize);
//!                         entries = map_set<string, i64>(entries, "a", 1);
//!                         entries
//!                     };
//! ```
//!
//! The first entry shows both types. Entries are read left to right, and a
//! later entry replaces an earlier one with the same key.

use crate::ast::{Expr, ExprKind, LetSyntax, Span, Statement, Type};
use crate::diagnostic::Diagnostic;
use crate::lexer::TokenKind;
use crate::map_ops::MapOp;

use super::super::Parser;
use super::{block, call, ROOM};

impl Parser {
    /// Whether the token at the cursor, behind a `{`, is the first key of a map.
    /// No block has a `:` there.
    pub(in crate::parser) fn at_map_literal(&self) -> bool {
        let kind = |offset: usize| {
            self.tokens
                .get(self.cursor + offset)
                .map(|token| &token.kind)
        };
        let key = match kind(0) {
            Some(TokenKind::Minus) => 1,
            _ => 0,
        };
        self.in_function_body
            && matches!(
                kind(key),
                Some(
                    TokenKind::String(_)
                        | TokenKind::Int(_)
                        | TokenKind::Usize(_)
                        | TokenKind::Uint8(_)
                        | TokenKind::Char(_)
                        | TokenKind::Ident(_)
                )
            )
            && kind(key + 1) == Some(&TokenKind::Colon)
    }

    /// Whether the token at the cursor, behind a `{`, is the `}` of an empty map
    /// that a body gives as its value: `fn empty() -> Map<string, i64> { {} }`.
    /// No other block without a value ends the body of such a function.
    pub(in crate::parser) fn at_empty_map(&self) -> bool {
        let closes = |at: usize| {
            self.tokens
                .get(at)
                .is_some_and(|token| token.kind == TokenKind::RBrace)
        };
        self.in_function_body
            && closes(self.cursor)
            && closes(self.cursor + 1)
            && self.return_type.as_ref().and_then(super::entry).is_some()
    }

    /// `{}` whose `{` was consumed, as `map_new()`. The result of the function
    /// gives it its types.
    pub(in crate::parser) fn empty_map(&mut self, start: Span) -> Expr {
        let span = start.merge(self.bump().span);
        let room = Expr {
            kind: ExprKind::Usize(ROOM),
            span,
        };
        Expr {
            kind: ExprKind::Call {
                name: MapOp::New.name().to_owned(),
                type_arguments: Vec::new(),
                args: vec![room],
            },
            span,
        }
    }

    /// A map literal whose `{` was consumed.
    #[inline(never)]
    pub(in crate::parser) fn map_literal(&mut self, start: Span) -> Result<Expr, Diagnostic> {
        let mut entries = Vec::new();
        loop {
            let key = self.expression(0)?;
            self.expect(&TokenKind::Colon, "`:` after map key")?;
            entries.push((key, self.expression(0)?));
            if !self.take(&TokenKind::Comma) || self.at(&TokenKind::RBrace) {
                break;
            }
        }
        let end = self
            .expect(&TokenKind::RBrace, "`}` after map entries")?
            .span;
        let span = start.merge(end);
        let shown = entries.first().cloned().and_then(|(key, value)| {
            let key = match self.shown_value(&key)? {
                Type::Char => Type::String,
                key => key,
            };
            Some([key, self.shown_value(&value)?])
        });
        let Some(entry) = shown else {
            return Err(Diagnostic::error(
                "SPX-P106",
                "the first entry of a map literal does not show its types",
                span,
            )
            .at_path(&self.path)
            .with_help(
                "declare an empty map and fill it: `let mut m: Map<string, i64> = map_new();`, \
                 then `m[key] = value;`",
            ));
        };
        let name = self.discard_name();
        let map = Expr {
            kind: ExprKind::Var(name.clone()),
            span: start,
        };
        let room = Expr {
            kind: ExprKind::Usize(ROOM),
            span: start,
        };
        let mut statements = vec![Statement::Let {
            syntax: LetSyntax::Authored,
            name: name.clone(),
            name_span: start,
            mutable: true,
            declared: None,
            value: call(MapOp::New, &entry, vec![room], start),
            span: start,
        }];
        for (mut key, mut value) in entries {
            self.own_entry(&mut key, &entry[0]);
            self.own_entry(&mut value, &entry[1]);
            let span = key.span.merge(value.span);
            statements.push(Statement::Assign {
                name: name.clone(),
                name_span: span,
                field: None,
                value: call(MapOp::Set, &entry, vec![map.clone(), key, value], span),
                span,
            });
        }
        let mut literal = block(statements, map);
        literal.span = span;
        Ok(literal)
    }
}
