//! `f"{m["a"]} {xs.join(", ")}"`: a text in the value of a field. The lexer ends
//! the template at the first inner quote, so the pieces are one literal again.
//!
//! Only a template that no program had is read this way: an `f"…"`, or the first
//! argument of a call that prints, whose text ends inside `{name…(` or
//! `{name…[`, with the rest of the text on the same line.

use super::{Bindings, LINES};
use crate::lexer::{self, Token, TokenKind};
use std::cell::OnceCell;

/// The end of the literal that begins at `start` when quotes in its fields open
/// texts, and the place of each such quote. `None` where it has none.
fn extent(source: &str, start: usize) -> Option<(usize, Vec<usize>)> {
    let mut chars = source[start + 1..].char_indices().peekable();
    let mut quotes = Vec::new();
    // The open brackets of the field.
    let mut field: Option<usize> = None;
    let mut inner = false;
    while let Some((at, c)) = chars.next() {
        let place = start + 1 + at;
        if c == '\n' {
            return None;
        }
        if inner {
            match c {
                '\\' => return None,
                '"' => {
                    quotes.push(place);
                    inner = false;
                }
                _ => {}
            }
            continue;
        }
        if c == '\\' {
            chars.next();
            continue;
        }
        field = match (field, c) {
            (None, '"') => return (!quotes.is_empty()).then_some((place + 1, quotes)),
            (None, '{') => match chars.peek() {
                Some((_, '{')) => {
                    chars.next();
                    None
                }
                Some((_, next)) if next.is_alphabetic() || *next == '_' => Some(0),
                _ => None,
            },
            (None, _) => None,
            (Some(open), '(' | '[') => Some(open + 1),
            (Some(open), ')' | ']') => Some(open.checked_sub(1)?),
            (Some(open), '"') if open > 0 => {
                quotes.push(place);
                inner = true;
                field
            }
            (Some(0), '}') => None,
            (Some(_), '"' | '{' | '}') => return None,
            (Some(_), _) => field,
        };
    }
    None
}

/// Whether the literal at `at` is a template that ends too early.
fn template(tokens: &[Token], at: usize, bindings: &OnceCell<Bindings>) -> bool {
    let kind = |back: usize| at.checked_sub(back).map(|at| &tokens[at].kind);
    if let Some(TokenKind::Ident(word)) = kind(1) {
        return word == "f" && tokens[at - 1].span.end == tokens[at].span.start;
    }
    let (Some(TokenKind::LParen), Some(TokenKind::Ident(name))) = (kind(1), kind(2)) else {
        return false;
    };
    let method = matches!(kind(3), Some(TokenKind::Dot | TokenKind::ColonColon));
    // A whole text with one of these behind it was a value of its own.
    let kind = |at: usize| tokens.get(at).map(|token| &token.kind);
    let whole = match kind(at + 1) {
        Some(TokenKind::Dot) => !matches!(kind(at + 2), Some(TokenKind::String(_))),
        Some(
            TokenKind::RParen
            | TokenKind::LBracket
            | TokenKind::Plus
            | TokenKind::EqEq
            | TokenKind::BangEq
            | TokenKind::Lt
            | TokenKind::Le
            | TokenKind::Gt
            | TokenKind::Ge
            | TokenKind::Eof,
        )
        | None => true,
        _ => false,
    };
    let reads = LINES.contains(&name.as_str()) || name == crate::literal_format::NAME;
    reads && !whole && !method && !bindings.get_or_init(|| Bindings::of(tokens)).owns(name, at)
}

/// The literal at `at` with the pieces behind it, and the last of them.
fn literal(tokens: &[Token], at: usize, source: &str) -> Option<(Token, usize)> {
    let start = tokens[at].span.start;
    let (end, quotes) = extent(source, start)?;
    let mut last = at;
    while tokens.get(last)?.span.end < end {
        last += 1;
    }
    let whole = tokens[last].span.end == end && matches!(tokens[last].kind, TokenKind::String(_));
    if !whole {
        return None;
    }
    let mut text = String::with_capacity(end - start + quotes.len());
    let mut from = start;
    for quote in quotes {
        text.push_str(&source[from..quote]);
        text.push('\\');
        from = quote;
    }
    text.push_str(&source[from..end]);
    let read = lexer::lex(&text, "").ok()?;
    let kind = read.into_iter().next()?.kind;
    let span = tokens[at].span.merge(tokens[last].span);
    matches!(kind, TokenKind::String(_)).then_some((Token { kind, span }, last))
}

pub(super) fn joined(tokens: Vec<Token>, source: &str) -> Vec<Token> {
    let bindings = OnceCell::new();
    let early = |at: usize| {
        matches!(&tokens[at].kind, TokenKind::String(text) if text.contains('{'))
            && template(&tokens, at, &bindings)
    };
    let mut found = Vec::new();
    let mut at = 1;
    while at < tokens.len() {
        if early(at) {
            if let Some((token, last)) = literal(&tokens, at, source) {
                found.push((at, last, token));
                at = last;
            }
        }
        at += 1;
    }
    if found.is_empty() {
        return tokens;
    }
    let mut output = Vec::with_capacity(tokens.len());
    let mut from = 0;
    for (at, last, token) in found {
        output.extend_from_slice(&tokens[from..at]);
        output.push(token);
        from = last + 1;
    }
    output.extend_from_slice(&tokens[from..]);
    output
}
