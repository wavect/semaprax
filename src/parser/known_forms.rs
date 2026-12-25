//! Forms of other languages with one meaning here (#3054):
//!
//! ```text
//! enum Light { Red, Green }            variant Light { Red, Green }
//! struct Point { x: i64, y: i64 }      record Point { x: i64, y: i64 }
//! w.parse::<i64>().unwrap_or(0)        string_to_i64(w).unwrap_or(0)
//! match w.parse::<i64>() { Ok(n) => n, Err(_) => 0, }
//!                                      match string_to_i64(w) { Some(n) => n, None => 0, }
//! if let Ok(n) = w.parse::<i64>()      if let Some(n) = string_to_i64(w)
//! let n = w.parse::<i64>()?;           let n = string_to_i64(w).ok_or("invalid number")?;
//! c.to_digit(10)                       string_to_i64(c.to_string())
//! let names = counts.keys();           let mut names = []; for (key, _) in counts { names.push(key); }
//! ```
//!
//! Rewritten in the tokens before parsing. `string_to_i64` takes an optional `-`
//! and digits, so a `+` in front is no number, as it is documented there. The keys
//! and the values of a map come in the order of the keys. A function of the file
//! with one of these names keeps it.

use super::assertions::{is, word};
use super::list_chains::{ident, value_start, view_end};
use super::pattern_sugar::copy_try::fresh;
use super::tuple_match::patterns::closing;
use crate::lexer::{Token, TokenKind};

/// `enum Name {` and `struct Name {` as the declarations they are.
pub(super) fn declarations(mut tokens: Vec<Token>) -> Vec<Token> {
    let mut at = 0;
    while at < tokens.len() {
        let kind = match word(&tokens, at) {
            Some("enum") => Some("variant"),
            Some("struct") => Some("record"),
            _ => None,
        };
        let opens = is(&tokens, at + 2, &TokenKind::LBrace) || is(&tokens, at + 2, &TokenKind::Lt);
        if let Some(kind) = kind.filter(|_| opens && word(&tokens, at + 1).is_some()) {
            tokens[at].kind = TokenKind::Ident(kind.to_owned());
        }
        // Declarations stand outside of every bracket.
        let open = matches!(
            tokens[at].kind,
            TokenKind::LBrace | TokenKind::LParen | TokenKind::LBracket
        );
        at = match open.then(|| closing(&tokens, at)).flatten() {
            Some(close) => close + 1,
            None => at + 1,
        };
    }
    tokens
}

/// Whether the file declares a function or a method `name`.
pub(super) fn declares(tokens: &[Token], name: &str) -> bool {
    (1..tokens.len()).any(|at| word(tokens, at) == Some(name) && word(tokens, at - 1) == Some("fn"))
}

/// What replaces the tokens from `start` to `end`.
struct Change {
    start: usize,
    end: usize,
    tokens: Vec<Token>,
}

fn text(word: &str, like: &Token) -> Token {
    ident(word, like.span)
}

fn mark(kind: TokenKind, like: &Token) -> Token {
    Token {
        kind,
        span: like.span,
    }
}

/// `value.parse::<i64>()` with its `.` at `dot`.
fn parsed(tokens: &[Token], dot: usize) -> Option<Change> {
    let open = dot + 6;
    let form = is(tokens, dot, &TokenKind::Dot)
        && word(tokens, dot + 1) == Some("parse")
        && is(tokens, dot + 2, &TokenKind::ColonColon)
        && is(tokens, dot + 3, &TokenKind::Lt)
        && word(tokens, dot + 4) == Some("i64")
        && is(tokens, dot + 5, &TokenKind::Gt)
        && is(tokens, open, &TokenKind::LParen)
        && is(tokens, open + 1, &TokenKind::RParen);
    if !form {
        return None;
    }
    let start = value_start(tokens, dot)?;
    let like = &tokens[dot + 1];
    let mut made = vec![text("string_to_i64", like), mark(TokenKind::LParen, like)];
    made.extend_from_slice(&tokens[start..dot]);
    made.push(mark(TokenKind::RParen, like));
    let after = open + 2;
    if let Some(change) = matched(tokens, start, after, &made) {
        return Some(change);
    }
    let method = is(tokens, after, &TokenKind::Dot)
        .then(|| word(tokens, after + 1))
        .flatten();
    let end = match method {
        Some("ok") if is(tokens, after + 2, &TokenKind::LParen) => after + 4,
        Some("unwrap" | "unwrap_or") => after,
        _ => {
            made.extend([
                mark(TokenKind::Dot, like),
                text("ok_or", like),
                mark(TokenKind::LParen, like),
                mark(TokenKind::String("invalid number".to_owned()), like),
                mark(TokenKind::RParen, like),
            ]);
            after
        }
    };
    Some(Change {
        start,
        end,
        tokens: made,
    })
}

/// The `Ok` of `match value {` or `let Ok(n) = value` as `Some`, where `value`,
/// from `start` to `end`, is read by `made` and no arm looks at the error.
fn matched(tokens: &[Token], start: usize, end: usize, made: &[Token]) -> Option<Change> {
    let some = |at: usize| ident("Some", tokens[at].span);
    let before = start.checked_sub(1)?;
    if is(tokens, before, &TokenKind::Eq) {
        // `let Ok(n) =`
        let first = (1..before)
            .rev()
            .find(|at| word(tokens, *at) == Some("let"))?
            + 1;
        let ends = !matches!(
            tokens.get(end).map(|token| &token.kind),
            Some(TokenKind::Dot | TokenKind::Question)
        );
        let form = ends
            && word(tokens, first) == Some("Ok")
            && is(tokens, first + 1, &TokenKind::LParen)
            && closing(tokens, first + 1) == Some(before - 1);
        let mut output = vec![some(first)];
        output.extend_from_slice(&tokens[first + 1..start]);
        output.extend_from_slice(made);
        return form.then_some(Change {
            start: first,
            end,
            tokens: output,
        });
    }
    if word(tokens, before) != Some("match") || !is(tokens, end, &TokenKind::LBrace) {
        return None;
    }
    let close = closing(tokens, end)?;
    let mut output = made.to_vec();
    output.push(tokens[end].clone());
    let (mut at, mut pattern, mut found) = (end + 1, true, false);
    while at < close {
        if pattern && matches!(word(tokens, at), Some("Ok" | "Err")) {
            let inner =
                closing(tokens, at + 1).filter(|_| is(tokens, at + 1, &TokenKind::LParen))?;
            if word(tokens, at) == Some("Ok") {
                output.push(some(at));
                output.extend_from_slice(&tokens[at + 1..=inner]);
            } else if inner == at + 3 && word(tokens, at + 2) == Some("_") {
                output.push(ident("None", tokens[at].span));
            } else {
                return None;
            }
            (at, found) = (inner + 1, true);
        } else if matches!(
            tokens[at].kind,
            TokenKind::LParen | TokenKind::LBracket | TokenKind::LBrace
        ) {
            let inner = closing(tokens, at)?;
            output.extend_from_slice(&tokens[at..=inner]);
            // A block arm may leave out its comma.
            pattern = is(tokens, inner, &TokenKind::RBrace);
            at = inner + 1;
            continue;
        } else {
            output.push(tokens[at].clone());
            pattern = is(tokens, at, &TokenKind::Comma);
            at += 1;
            continue;
        }
        pattern = false;
    }
    found.then_some(Change {
        start,
        end: close,
        tokens: output,
    })
}

/// `c.to_digit(10)` with its `.` at `dot`.
fn digit(tokens: &[Token], dot: usize) -> Option<Change> {
    let form = is(tokens, dot, &TokenKind::Dot)
        && word(tokens, dot + 1) == Some("to_digit")
        && is(tokens, dot + 2, &TokenKind::LParen)
        && is(tokens, dot + 3, &TokenKind::Int(10))
        && is(tokens, dot + 4, &TokenKind::RParen);
    if !form {
        return None;
    }
    let start = value_start(tokens, dot)?;
    let like = &tokens[dot + 1];
    let mut made = vec![text("string_to_i64", like), mark(TokenKind::LParen, like)];
    made.extend_from_slice(&tokens[start..dot]);
    made.extend([
        mark(TokenKind::Dot, like),
        text("to_string", like),
        mark(TokenKind::LParen, like),
        mark(TokenKind::RParen, like),
        mark(TokenKind::RParen, like),
    ]);
    Some(Change {
        start,
        end: dot + 5,
        tokens: made,
    })
}

/// `let names = map.keys();` with its `.` at `dot`.
fn listed(tokens: &[Token], dot: usize) -> Option<Change> {
    let keys = match word(tokens, dot + 1) {
        Some("keys") => true,
        Some("values") => false,
        _ => return None,
    };
    let form = is(tokens, dot, &TokenKind::Dot)
        && is(tokens, dot + 2, &TokenKind::LParen)
        && is(tokens, dot + 3, &TokenKind::RParen);
    if !form {
        return None;
    }
    let mut end = dot + 4;
    while let Some(after) = view_end(tokens, end) {
        end = after;
    }
    let start = value_start(tokens, dot)?;
    if !is(tokens, end, &TokenKind::Semicolon) || !is(tokens, start.checked_sub(1)?, &TokenKind::Eq)
    {
        return None;
    }
    let first = (0..start).rev().find(|at| {
        word(tokens, *at) == Some("let")
            || matches!(
                tokens[*at].kind,
                TokenKind::Semicolon | TokenKind::LBrace | TokenKind::RBrace
            )
    })?;
    if word(tokens, first) != Some("let") {
        return None;
    }
    let name = first + 1 + usize::from(word(tokens, first + 1) == Some("mut"));
    word(tokens, name)?;
    // Without a type the pushes show it.
    if name + 2 != start && !is(tokens, name + 1, &TokenKind::Colon) {
        return None;
    }
    let like = &tokens[dot + 1];
    let item = Token {
        kind: fresh(tokens, if keys { "key" } else { "value" }),
        span: like.span,
    };
    let skipped = text("_", like);
    let mut made = vec![tokens[first].clone(), text("mut", &tokens[first])];
    made.extend_from_slice(&tokens[name..start]);
    made.extend([
        mark(TokenKind::LBracket, like),
        mark(TokenKind::RBracket, like),
        mark(TokenKind::Semicolon, like),
        text("for", like),
        mark(TokenKind::LParen, like),
    ]);
    let (left, right) = if keys {
        (item.clone(), skipped)
    } else {
        (skipped, item.clone())
    };
    made.extend([
        left,
        mark(TokenKind::Comma, like),
        right,
        mark(TokenKind::RParen, like),
        text("in", like),
    ]);
    made.extend_from_slice(&tokens[start..dot]);
    made.extend([
        mark(TokenKind::LBrace, like),
        Token {
            span: like.span,
            ..tokens[name].clone()
        },
        mark(TokenKind::Dot, like),
        text("push", like),
        mark(TokenKind::LParen, like),
        item,
        mark(TokenKind::RParen, like),
        mark(TokenKind::Semicolon, like),
        mark(TokenKind::RBrace, like),
    ]);
    Some(Change {
        start: first,
        end: end + 1,
        tokens: made,
    })
}

/// The calls above, from the first one on.
pub(super) fn calls(mut tokens: Vec<Token>) -> Vec<Token> {
    type Form = fn(&[Token], usize) -> Option<Change>;
    let forms: [(&str, Form); 4] = [
        ("parse", parsed),
        ("to_digit", digit),
        ("keys", listed),
        ("values", listed),
    ];
    for (name, form) in forms {
        let named = (0..tokens.len()).any(|at| word(&tokens, at) == Some(name));
        if !named || declares(&tokens, name) {
            continue;
        }
        let mut dot = 0;
        while dot < tokens.len() {
            let found = (word(&tokens, dot + 1) == Some(name)).then(|| form(&tokens, dot));
            if let Some(change) = found.flatten() {
                dot = change.start;
                tokens.splice(change.start..change.end, change.tokens);
            }
            dot += 1;
        }
    }
    tokens
}
