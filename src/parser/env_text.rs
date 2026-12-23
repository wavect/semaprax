//! `env_get_or(name, fallback)`: one environment variable by its name, as a
//! parse-level spelling of a walk over the snapshot
//! (`docs/BOUNDED-ENVIRONMENT-IO-V1.md`).
//!
//! ```text
//! env_get_or("HOME", "/")  { let mut found = "/";
//!                            let total = env_len();
//!                            let mut index = 0usize;
//!                            while index < total {
//!                                let entry = env_name_utf8(index);
//!                                if entry == str"HOME" {
//!                                    let value = env_value_utf8(index);
//!                                    found = string_from_str(value);
//!                                }
//!                                index = index + 1usize;
//!                                0
//!                            }
//!                            string_concat(found, "") }
//! ```
//!
//! The call keeps requiring `process.environment.read`. The names of a
//! snapshot are unique, so at most one entry answers. Both texts are read, not
//! consumed, from left to right before the snapshot.

use crate::ast::{BinaryOp, Expr, ExprKind, Span, Statement};

use super::text_spellings::At;
use super::Parser;

pub(super) const NAME: &str = "env_get_or";

impl Parser {
    /// The walk `env_get_or(args)` means, or `None` where the source does not
    /// spell two texts.
    pub(super) fn env_get_or(&mut self, args: &[Expr], span: Span) -> Option<Expr> {
        let [name, fallback] = args else {
            return None;
        };
        if ![name, fallback]
            .iter()
            .all(|text| self.is_string_text(text) || self.is_str_text(text))
        {
            return None;
        }
        let at = At(span);
        let mut statements = Vec::new();
        let wanted = match &name.kind {
            ExprKind::String(text) | ExprKind::BorrowedUtf8Literal(text) => {
                at.at(ExprKind::BorrowedUtf8Literal(text.clone()))
            }
            kind => {
                let named = match kind {
                    ExprKind::Var(_) => name.clone(),
                    _ => self.bind(name.clone(), &mut statements),
                };
                if self.is_string_text(name) {
                    at.call("string_as_str", vec![named])
                } else {
                    named
                }
            }
        };
        let owned_name = matches!(fallback.kind, ExprKind::Var(_)) && self.is_string_text(fallback);
        let default = if owned_name {
            let view = at.call("string_as_str", vec![fallback.clone()]);
            at.call("string_from_str", vec![view])
        } else {
            self.owned_text(fallback.clone())
        };
        let [found, total, index, entry, value] = std::array::from_fn(|_| self.discard_name());
        let assign = |name: &str, value| Statement::Assign {
            name: name.to_owned(),
            name_span: span,
            field: None,
            value,
            span,
        };
        statements.push(at.bind(&found, true, default));
        statements.push(at.bind(&total, false, at.call("env_len", Vec::new())));
        statements.push(at.bind(&index, true, at.at(ExprKind::Usize(0))));
        let answer = vec![
            at.bind(
                &value,
                false,
                at.call("env_value_utf8", vec![at.var(&index)]),
            ),
            assign(&found, at.call("string_from_str", vec![at.var(&value)])),
        ];
        let matches = at.binary(BinaryOp::Eq, at.var(&entry), wanted);
        let next = at.binary(BinaryOp::Add, at.var(&index), at.at(ExprKind::Usize(1)));
        let body = vec![
            at.bind(
                &entry,
                false,
                at.call("env_name_utf8", vec![at.var(&index)]),
            ),
            self.conditional(matches, answer, span),
            assign(&index, next),
        ];
        statements.push(Statement::While {
            condition: Box::new(at.binary(BinaryOp::Lt, at.var(&index), at.var(&total))),
            body: Box::new(at.block(body, super::statement_if::zero_at_end(span))),
            span,
        });
        // The value is a call, so the canonical text spells a `string` too.
        let text = at.call(
            super::string_plus::CONCAT,
            vec![at.var(&found), at.text("")],
        );
        Some(at.block(statements, text))
    }
}
