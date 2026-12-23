//! The fixed byte-array literal `[1u8, 2u8]` and `[0u8; 8]`. Split out of
//! `parser.rs` so the grammar root stays under its module-size budget.

use crate::ast::{Expr, ExprKind, Span};
use crate::diagnostic::Diagnostic;
use crate::lexer::TokenKind;

use super::{hints, Parser};

impl Parser {
    pub(super) fn byte_array_literal(&mut self, start: Span) -> Result<Expr, Diagnostic> {
        if self.at(&TokenKind::RBracket) {
            let end = self.bump().span;
            return Ok(Expr {
                kind: ExprKind::ArrayU8(Vec::new()),
                span: start.merge(end),
            });
        }
        let first = self.bump().clone();
        let TokenKind::Uint8(first_value) = first.kind else {
            return Err(Diagnostic::error(
                "SPX-T262",
                "fixed byte-array literal elements must be exact `u8` literals",
                first.span,
            )
            .at_path(&self.path)
            .with_help(hints::ARRAY_LITERAL_HELP));
        };
        if self.take(&TokenKind::Semicolon) {
            let count = self.fixed_array_count()?;
            let end = self
                .expect(
                    &TokenKind::RBracket,
                    "`]` after repeated byte-array literal",
                )?
                .span;
            return Ok(Expr {
                kind: ExprKind::RepeatArrayU8 {
                    value: first_value,
                    count,
                },
                span: start.merge(end),
            });
        }
        let mut values = vec![first_value];
        while self.take(&TokenKind::Comma) {
            if self.at(&TokenKind::RBracket) {
                break;
            }
            let token = self.bump().clone();
            let TokenKind::Uint8(value) = token.kind else {
                return Err(Diagnostic::error(
                    "SPX-T262",
                    "fixed byte-array literal elements must be exact `u8` literals",
                    token.span,
                )
                .at_path(&self.path));
            };
            values.push(value);
            if values.len() > 65_536 {
                return Err(Diagnostic::error(
                    "SPX-T261",
                    "fixed byte-array literal length exceeds 65536 bytes",
                    start.merge(token.span),
                )
                .at_path(&self.path));
            }
        }
        let end = self
            .expect(&TokenKind::RBracket, "`]` after byte-array literal")?
            .span;
        Ok(Expr {
            kind: ExprKind::ArrayU8(values),
            span: start.merge(end),
        })
    }
}
