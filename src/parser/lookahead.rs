//! Bounded explicit-generic lookahead shared by expression parsing.
use super::*;
/// A balanced angle list inside the token alphabet used by generic
/// lookahead. The parser still validates every argument. In particular,
/// malformed `f<A,>(x)` must select the generic diagnostic, as before.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum GenericClose {
    Unmatched,
    Other,
    Variant,
    Record,
    Call,
}

/// Mark only matched openers in the generic fallback alphabet. Counting
/// backwards needs one integer even for a million sibling comparisons.
/// The forward depth check resolves the qualifier following each close
/// with a stack bounded by MAX_SOURCE_NESTING.
pub(super) fn generic_closes(tokens: &[Token]) -> Vec<GenericClose> {
    let mut closes = vec![GenericClose::Unmatched; tokens.len()];
    let mut available = 0usize;
    for (token, close) in tokens.iter().zip(&mut closes).rev() {
        match token.kind {
            TokenKind::Gt => available += 1,
            TokenKind::Lt if available != 0 => {
                *close = GenericClose::Other;
                available -= 1;
            }
            TokenKind::Ident(_) | TokenKind::Dot | TokenKind::Comma => {}
            _ => available = 0,
        }
    }
    closes
}

impl Parser {
    /// Whether the `{` after `Type::Case` opens a payload: it does when the
    /// next token closes it or names a field with `:`.
    pub(super) fn at_variant_payload(&self) -> bool {
        let kind = |offset: usize| self.tokens.get(self.cursor + offset).map(|t| &t.kind);
        kind(0) == Some(&TokenKind::LBrace)
            && (kind(1) == Some(&TokenKind::RBrace)
                || (matches!(kind(1), Some(TokenKind::Ident(_)))
                    && kind(2) == Some(&TokenKind::Colon)))
    }

    pub(super) fn looks_like_generic_variant_qualifier(&self) -> bool {
        self.generic_closes.get(self.cursor) == Some(&GenericClose::Variant)
    }

    pub(super) fn looks_like_generic_record_qualifier(&self) -> bool {
        self.generic_closes.get(self.cursor) == Some(&GenericClose::Record)
    }

    pub(super) fn looks_like_generic_function_call(&self) -> bool {
        self.generic_closes.get(self.cursor) == Some(&GenericClose::Call)
    }
}
