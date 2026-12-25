//! Bounded lookahead: explicit generics of an expression, and the start of an
//! assignment statement.
use std::collections::HashSet;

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
/// type arguments never start with `<`. A list that names a value is no type
/// list: `f(a < b, b > (0))` passes two comparisons.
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
    let values = value_names(tokens);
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
            TokenKind::Ident(ref word) if values.contains(word.as_str()) => available = 0,
            TokenKind::Ident(_) | TokenKind::Dot | TokenKind::Comma => {}
            _ => available = 0,
        }
    }
    closes
}

/// Lowercase names that the file gives to values and never to a type:
/// parameters, fields, `let` and `for` names, and `result`. The use of a
/// constant is a call or a literal by now, which ends a list by itself.
fn value_names(tokens: &[Token]) -> HashSet<&str> {
    let word = |index: usize| match tokens.get(index).map(|token| &token.kind) {
        Some(TokenKind::Ident(word)) => Some(word.as_str()),
        _ => None,
    };
    let mut values = HashSet::from(["result"]);
    let mut types = HashSet::from([
        "i64", "i32", "u8", "usize", "char", "f32", "f64", "bool", "string", "str",
    ]);
    for index in 0..tokens.len() {
        let Some(name) = word(index) else { continue };
        match index.checked_sub(1).and_then(word) {
            Some("record" | "variant" | "class" | "resource" | "type" | "as") => {
                types.insert(name);
            }
            before => {
                let bound = matches!(before, Some("let" | "mut" | "for"))
                    || tokens
                        .get(index + 1)
                        .is_some_and(|next| next.kind == TokenKind::Colon);
                if bound && name.starts_with(|first: char| first.is_ascii_lowercase()) {
                    values.insert(name);
                }
            }
        }
        // The type parameters of a declaration are types in it.
        if index
            .checked_sub(1)
            .and_then(word)
            .is_some_and(|before| matches!(before, "fn" | "record" | "variant" | "class" | "type"))
            && tokens
                .get(index + 1)
                .is_some_and(|next| next.kind == TokenKind::Lt)
        {
            let mut at = index + 2;
            while let Some(parameter) = word(at) {
                types.insert(parameter);
                at += 2;
            }
        }
    }
    values.retain(|name| !types.contains(name));
    values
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

impl Parser {
    pub(super) fn at_assign_statement(&self) -> bool {
        if !matches!(&self.current().kind, TokenKind::Ident(_)) {
            return false;
        }
        if self.tokens.get(self.cursor + 1).map(|token| &token.kind) == Some(&TokenKind::Eq)
            || self.compound_operator(self.cursor + 1).is_some()
            || self.at_index_assignment()
        {
            return true;
        }
        // Field Mutation v1: `<binding>.<field> = ...`. Deeper chains also
        // enter the assignment statement so they can be rejected there.
        let mut index = self.cursor + 1;
        while matches!(
            self.tokens.get(index).map(|token| &token.kind),
            Some(TokenKind::Dot)
        ) && matches!(
            self.tokens.get(index + 1).map(|token| &token.kind),
            Some(TokenKind::Ident(_))
        ) {
            match self.tokens.get(index + 2).map(|token| &token.kind) {
                Some(TokenKind::Eq) => return true,
                Some(TokenKind::Dot) => index += 2,
                Some(TokenKind::LBracket) => return self.assigned_index(index + 2).is_some(),
                _ => return self.compound_operator(index + 2).is_some(),
            }
        }
        false
    }
}
