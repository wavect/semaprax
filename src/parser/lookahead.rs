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
/// with a stack bounded by MAX_SOURCE_NESTING. A touching `<<` is a shift:
/// type arguments never start with `<`.
pub(super) fn generic_closes(tokens: &[Token]) -> Vec<GenericClose> {
    let mut closes = vec![GenericClose::Unmatched; tokens.len()];
    let mut available = 0usize;
    let shift = |index: usize| {
        tokens[index].kind == TokenKind::Lt
            && tokens
                .get(index + 1)
                .is_some_and(|next| next.kind == TokenKind::Lt)
            && bit_operators::touches(tokens, index)
    };
    for (index, close) in closes.iter_mut().enumerate().rev() {
        match tokens[index].kind {
            TokenKind::Lt if shift(index) || index.checked_sub(1).is_some_and(shift) => {
                available = 0;
            }
            TokenKind::Gt => available += 1,
            TokenKind::Lt if available != 0 => {
                *close = GenericClose::Other;
                available -= 1;
            }
            // A type list cannot run from one contract clause into the
            // next: `requires a < b ensures c > (0)` compares twice.
            TokenKind::Ident(ref word)
                if matches!(word.as_str(), "requires" | "ensures" | "decreases")
                    && index
                        .checked_sub(1)
                        .is_some_and(|at| matches!(tokens[at].kind, TokenKind::Ident(_))) =>
            {
                available = 0;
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
