//! `fib.push(fib[i - 1] + fib[i - 2]);`: a value read from the list or the map
//! that takes it.
//!
//! ```text
//! let fib_value = fib[i - 1] + fib[i - 2];
//! fib.push(fib_value);
//! ```
//!
//! The push takes the list before its operands run, so the value was refused
//! with `SPX-O101`. It gets a name in front of the statement, in the order in
//! which the operands stand. A text that a list lends is copied. A file that
//! declares a method `push` or `insert` keeps its tokens.

use super::assertions::{is, word};
use super::known_forms::declares;
use super::let_exit::before;
use super::list_chains::{field, ident};
use super::tuple_match::patterns::closing;
use crate::ast::Span;
use crate::lexer::{Token, TokenKind};
use std::collections::BTreeSet;

/// The tokens, and whether any left its source order.
pub(super) fn normalize(tokens: Vec<Token>) -> (Vec<Token>, bool) {
    let calls = |at: usize| {
        at > 0
            && matches!(word(&tokens, at + 2), Some("push" | "insert"))
            && is(&tokens, at + 1, &TokenKind::Dot)
            && is(&tokens, at + 3, &TokenKind::LParen)
            && [TokenKind::LBrace, TokenKind::RBrace, TokenKind::Semicolon]
                .iter()
                .any(|kind| is(&tokens, at - 1, kind))
    };
    let found: Vec<usize> = (0..tokens.len()).filter(|at| calls(*at)).collect();
    if found.is_empty()
        || ["push", "insert"]
            .iter()
            .any(|name| declares(&tokens, name))
    {
        return (tokens, false);
    }
    let mut output = Vec::with_capacity(tokens.len() + 16);
    let mut copied = 0;
    let mut taken: BTreeSet<String> = (0..tokens.len())
        .filter_map(|index| word(&tokens, index))
        .map(str::to_owned)
        .collect();
    for at in found {
        let Some(name) = word(&tokens, at) else {
            continue;
        };
        let Some(close) = closing(&tokens, at + 3) else {
            continue;
        };
        if at < copied || !is(&tokens, close + 1, &TokenKind::Semicolon) {
            continue;
        }
        let operands = operands(&tokens, at + 4, close);
        // Any other number holds the commas of type arguments.
        let most = 1 + usize::from(word(&tokens, at + 2) == Some("insert"));
        if operands.len() > most {
            continue;
        }
        let reads = |(from, to): (usize, usize)| {
            (from..to).any(|index| {
                word(&tokens, index) == Some(name)
                    && !field(&tokens, index)
                    && !is(&tokens, index + 1, &TokenKind::Colon)
            })
        };
        let whole =
            |(from, to): (usize, usize)| to == from + 1 && word(&tokens, from) == Some(name);
        let Some(last) = operands.iter().rposition(|operand| reads(*operand)) else {
            continue;
        };
        if operands.iter().any(|operand| whole(*operand)) {
            continue;
        }
        output.extend_from_slice(&tokens[copied..at]);
        let mut call = tokens[at..at + 4].to_vec();
        for (index, (from, to)) in operands.iter().copied().enumerate() {
            if index > 0 {
                call.push(tokens[from - 1].clone());
            }
            // A name or a literal reads the same behind the others.
            if index > last || to == from + 1 {
                call.extend_from_slice(&tokens[from..to]);
                continue;
            }
            let front = before(tokens[at].span);
            let behind = before(tokens[to].span);
            let part = if index + 1 == operands.len() {
                "value"
            } else {
                "key"
            };
            let mut held = format!("{name}_{part}");
            let mut number = 0usize;
            while !taken.insert(held.clone()) {
                number += 1;
                held = format!("{name}_{part}_{number}");
            }
            output.push(ident("let", front));
            output.push(ident(&held, front));
            output.push(plain(TokenKind::Eq, front));
            let lent = lends(&tokens, name, at)
                && is(&tokens, from + 1, &TokenKind::LBracket)
                && closing(&tokens, from + 1) == Some(to - 1);
            if lent {
                output.push(ident("string_from_str", front));
                output.push(plain(TokenKind::LParen, front));
            }
            output.extend_from_slice(&tokens[from..to]);
            if lent {
                output.push(plain(TokenKind::RParen, behind));
            }
            output.push(plain(TokenKind::Semicolon, behind));
            call.push(ident(&held, behind));
        }
        output.append(&mut call);
        copied = close;
    }
    if copied == 0 {
        return (tokens, false);
    }
    output.extend_from_slice(&tokens[copied..]);
    (output, true)
}

fn plain(kind: TokenKind, span: Span) -> Token {
    Token { kind, span }
}

/// The operands in `from..close`, without the commas between them.
fn operands(tokens: &[Token], from: usize, close: usize) -> Vec<(usize, usize)> {
    let mut found = Vec::new();
    let (mut start, mut at) = (from, from);
    while at < close {
        if is(tokens, at, &TokenKind::Comma) {
            found.push((start, at));
            start = at + 1;
        }
        let opens = matches!(
            tokens[at].kind,
            TokenKind::LParen | TokenKind::LBracket | TokenKind::LBrace
        );
        at = opens
            .then(|| closing(tokens, at))
            .flatten()
            .map_or(at + 1, |end| end + 1);
    }
    if start < close {
        found.push((start, close));
    }
    found
}

/// Whether the nearest declaration of `name` in front of `at` shows a list of
/// texts, whose elements are views.
fn lends(tokens: &[Token], name: &str, at: usize) -> bool {
    let shown = (0..at).rev().find_map(|index| {
        if word(tokens, index) != Some(name) || field(tokens, index) {
            return None;
        }
        if is(tokens, index + 1, &TokenKind::Colon) {
            let ty =
                index + 2 + usize::from(matches!(word(tokens, index + 2), Some("own" | "borrow")));
            return Some(
                word(tokens, ty) == Some("Vec")
                    && is(tokens, ty + 1, &TokenKind::Lt)
                    && word(tokens, ty + 2) == Some("string"),
            );
        }
        let declared = index > 0 && matches!(word(tokens, index - 1), Some("let" | "mut"));
        (declared && is(tokens, index + 1, &TokenKind::Eq)).then(|| {
            is(tokens, index + 2, &TokenKind::LBracket)
                && tokens
                    .get(index + 3)
                    .is_some_and(|token| matches!(token.kind, TokenKind::String(_)))
        })
    });
    shown.unwrap_or(false)
}
