//! The `string` fields of a record of this file, where a loop lends its rows
//! or a line prints one (`docs/STRING-PLUS-V1.md`).
//!
//! ```text
//! for borrow row in rows { println(row.item); }    row.item is a `str`
//! println(sale.item);                              println(string_as_str(sale.item));
//! ```
//!
//! While a loop over `rows` is parsed, `row.item` is a name of its own, with a
//! space that no identifier of the source has and the scope of the loop body.

use crate::ast::{Expr, ExprKind, Type};
use crate::lexer::TokenKind;

use super::Parser;

/// The scope name of the view `row.field`.
pub(super) fn view_name(row: &str, field: &str) -> String {
    format!("{row} {field}")
}

impl Parser {
    fn ident_at(&self, index: usize) -> Option<&str> {
        match self.tokens.get(index).map(|token| &token.kind) {
            Some(TokenKind::Ident(word)) => Some(word),
            _ => None,
        }
    }

    /// The fields that `record name { … }` of this file declares as `string`.
    fn record_texts(&self, name: &str) -> Vec<&str> {
        let open = (2..self.tokens.len()).find(|index| {
            self.tokens[*index].kind == TokenKind::LBrace
                && self.ident_at(index - 1) == Some(name)
                && self.ident_at(index - 2) == Some("record")
        });
        let Some(open) = open else {
            return Vec::new();
        };
        let body = open + 1..self.strings.closing(open).min(self.tokens.len());
        body.filter(|index| {
            self.tokens[*index].kind == TokenKind::Colon
                && self.ident_at(index + 1) == Some("string")
                && matches!(
                    self.tokens.get(index + 2).map(|token| &token.kind),
                    Some(TokenKind::Comma | TokenKind::RBrace)
                )
        })
        .filter_map(|index| self.ident_at(index - 1))
        .collect()
    }

    /// The views that a loop over `values` lends as `item.field`, by their
    /// scope names.
    pub(super) fn lent_texts(&self, item: &str, values: &Expr) -> Vec<String> {
        let ExprKind::Var(rows) = &values.kind else {
            return Vec::new();
        };
        match self.strings.element(rows, self.cursor) {
            Some(Type::Named { name, arguments }) if arguments.is_empty() => self
                .record_texts(name)
                .into_iter()
                .map(|field| view_name(item, field))
                .collect(),
            _ => Vec::new(),
        }
    }

    /// `string_as_str(name.field)` where `value` is the `string` field of a
    /// record that a name owns or borrows: a line reads it and moves nothing.
    pub(super) fn text_field_view(&self, value: &Expr) -> Option<Expr> {
        let ExprKind::Project { base, field, .. } = &value.kind else {
            return None;
        };
        let ExprKind::Var(name) = &base.kind else {
            return None;
        };
        if self.strings.lends_field(name, field, self.cursor) {
            return None;
        }
        let record = match self.strings.declared(name, self.cursor)? {
            Type::Named { name, arguments } if arguments.is_empty() => name,
            _ => return None,
        };
        self.record_texts(record)
            .contains(&field.as_str())
            .then(|| Expr {
                span: value.span,
                kind: ExprKind::Call {
                    name: "string_as_str".to_owned(),
                    type_arguments: Vec::new(),
                    args: vec![value.clone()],
                },
            })
    }
}
