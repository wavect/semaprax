//! Functions without a result type: `declaration_sugar` ends their body with a
//! `0` of no width. A value before it, or a returned one, was meant as a result.

use super::Parser;
use crate::ast::Expr;
use crate::diagnostic::Diagnostic;
use crate::lexer::TokenKind;

impl Parser {
    fn at_inserted_zero(&self) -> bool {
        let token = self.current();
        token.kind == TokenKind::Int(0) && token.span.start == token.span.end
    }

    /// At the inserted final `0` of a body.
    pub(super) fn at_implied_zero(&self) -> bool {
        self.at_inserted_zero()
            && self
                .tokens
                .get(self.cursor + 1)
                .is_some_and(|token| token.kind == TokenKind::RBrace)
    }

    /// Every path has returned, so the inserted `0` is not needed.
    pub(super) fn skip_implied_zero(&mut self) {
        if self.at_implied_zero() {
            self.bump();
        }
    }

    /// The body ends with a value although the signature declares no result.
    pub(super) fn forgotten_result(&self) -> Diagnostic {
        let span = self.no_result.unwrap_or(self.current().span);
        Diagnostic::error("SPX-P106", "expected `->` before return type", span)
            .at_path(&self.path)
            .with_help(super::hints::RETURN_TYPE_HELP)
    }

    /// Whether a branch whose `}` was just consumed ended with a value.
    pub(super) fn ends_with_value(&self, tail: Option<&Expr>) -> bool {
        tail.map_or(self.discarded_end + 1 == self.cursor, |tail| {
            !crate::ast::has_no_normal_completion(tail)
        })
    }

    /// A statement `if` without `;` ends here and may discard branch values.
    /// As the last item of a body without a result type it is refused.
    pub(super) fn final_discard(&mut self, discards: bool) -> Result<(), Diagnostic> {
        if discards && !self.at(&TokenKind::Semicolon) {
            if self.at_implied_zero() {
                return Err(self.forgotten_result());
            }
            self.discarded_end = self.cursor;
        }
        Ok(())
    }

    /// `return value;` needs a declared result. `return;` carries the `0`, and a
    /// failed `assert` its position; no authored number has a token of no width.
    pub(super) fn refuse_returned_value(&self) -> Result<(), Diagnostic> {
        let token = self.current();
        let inserted =
            matches!(token.kind, TokenKind::Int(_)) && token.span.start == token.span.end;
        if self.no_result.is_none() || inserted {
            return Ok(());
        }
        Err(self
            .error_here(
                "SPX-P106",
                "a function without a result type cannot return a value",
            )
            .with_help("declare the type, `fn name() -> i64`, or write `return;`"))
    }
}
