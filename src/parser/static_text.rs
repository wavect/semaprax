//! Explicit adjacent borrowed literal spelling; parsing supplies no authority.
use super::*;
pub(super) fn adjacent_literal(prefix: Span, literal: &Token) -> bool {
    // Provided source is lexed first, then split::append gives both
    // tokens of str"…" the same call span. Distinct tokens written by
    // the user never share a nonempty span, even across a comment.
    matches!(literal.kind, TokenKind::String(_))
        && (literal.span.start == prefix.end
            || (prefix.start < prefix.end && literal.span == prefix))
}

impl Parser {
    pub(super) fn adjacent_text_literal(&self, prefix: Span) -> bool {
        adjacent_literal(prefix, self.current())
    }
    pub(super) fn static_text_literal(&mut self, prefix: Span) -> Expr {
        let token = self.bump().clone();
        let TokenKind::String(value) = token.kind else {
            unreachable!("checked adjacent String token")
        };
        Expr {
            kind: ExprKind::BorrowedUtf8Literal(value),
            span: prefix.merge(token.span),
        }
    }
}
