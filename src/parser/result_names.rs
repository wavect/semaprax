//! `let result = …;` as `let outcome = …;` (#3054).
//!
//! `result` names the value of a function in its `ensures` and no local, and it
//! is the most common name of a local elsewhere. A function without `ensures`
//! that binds the name in its body gets the name that the refusal proposed, or
//! `outcome_1` and so on where the file has that word:
//!
//! ```text
//! let mut result = [];      let mut outcome = [];
//! Reply { total: result }   Reply { total: outcome }
//! ```
//!
//! Rewritten in the tokens of the file, so that every later reading sees one
//! name. A field, a function and a parameter named `result` keep their name.

use super::assertions::{is, word};
use super::tuple_match::patterns::closing;
use crate::lexer::{Token, TokenKind};

const NAME: &str = "result";

fn named(tokens: &[Token], at: usize) -> bool {
    word(tokens, at) == Some(NAME)
}

/// Whether the token at `at` introduces the name after it: `let result`,
/// `Ok(result) =>`, `Some(result) = …` or `|result|`.
fn introduces(tokens: &[Token], at: usize) -> bool {
    match tokens.get(at).map(|token| &token.kind) {
        Some(TokenKind::Ident(word)) if word == "let" || word == "for" => true,
        Some(TokenKind::Ident(word)) if word == "mut" => {
            at > 0 && self::word(tokens, at - 1) == Some("let")
        }
        Some(TokenKind::LParen) => {
            let case = at > 0 && matches!(word(tokens, at - 1), Some("Some" | "Ok" | "Err"));
            case && is(tokens, at + 2, &TokenKind::RParen)
                && (is(tokens, at + 3, &TokenKind::FatArrow)
                    || is(tokens, at + 3, &TokenKind::Eq)
                    || word(tokens, at + 3) == Some("if"))
        }
        Some(TokenKind::Pipe) => {
            is(tokens, at + 2, &TokenKind::Pipe) || is(tokens, at + 2, &TokenKind::Colon)
        }
        _ => false,
    }
}

/// The body of the function whose `fn` is at `at`, where it has no `ensures`.
fn body(tokens: &[Token], at: usize) -> Option<(usize, usize)> {
    let mut index = at + 1;
    loop {
        match &tokens.get(index)?.kind {
            TokenKind::LParen | TokenKind::LBracket => index = closing(tokens, index)?,
            TokenKind::LBrace => return Some((index, closing(tokens, index)?)),
            TokenKind::Semicolon | TokenKind::RBrace | TokenKind::Eof => return None,
            TokenKind::Ident(word) if word == "ensures" => return None,
            // A parameter is read in `requires` too.
            TokenKind::Ident(word) if word == NAME => return None,
            _ => {}
        }
        index += 1;
    }
}

/// Whether the `{` at `open` holds the fields of a value or a pattern.
fn holds_fields(tokens: &[Token], open: usize) -> bool {
    let Some(before) = open.checked_sub(1) else {
        return false;
    };
    match &tokens[before].kind {
        TokenKind::Gt => true,
        TokenKind::Ident(name) if name == "with" => true,
        TokenKind::Ident(name) => {
            let case = before > 0 && is(tokens, before - 1, &TokenKind::ColonColon);
            let constant = || {
                (1..tokens.len()).any(|at| {
                    word(tokens, at) == Some(name.as_str())
                        && matches!(word(tokens, at - 1), Some("const" | "let" | "mut"))
                })
            };
            case || name.starts_with(char::is_uppercase) && !constant()
        }
        _ => false,
    }
}

pub(super) fn normalize(mut tokens: Vec<Token>) -> Vec<Token> {
    let binds = |at: usize| introduces(&tokens, at) && named(&tokens, at + 1);
    let calls =
        |at: usize| named(&tokens, at + 1) && matches!(word(&tokens, at), Some("fn" | "as"));
    let last = tokens.len();
    if !(0..last).any(binds) || (0..last).any(calls) {
        return tokens;
    }
    let mut bodies = Vec::new();
    let mut at = 0;
    while at < last {
        let found = (word(&tokens, at) == Some("fn")).then(|| body(&tokens, at));
        match found.flatten() {
            Some((open, close)) => {
                if (open..close).any(binds) {
                    bodies.push((open, close));
                }
                at = close;
            }
            None => at += 1,
        }
    }
    if bodies.is_empty() {
        return tokens;
    }
    let taken = |name: &str| {
        tokens.iter().any(|token| {
            matches!(&token.kind, TokenKind::Ident(word) if word == name)
                || matches!(&token.kind, TokenKind::String(text) if text.contains(name))
        })
    };
    let mut name = "outcome".to_owned();
    let mut number = 0;
    while taken(&name) {
        number += 1;
        name = format!("outcome_{number}");
    }
    // A field without a value reads the name: the field stays before it.
    let mut fields = Vec::new();
    let mut names = Vec::new();
    for (open, close) in bodies {
        let mut around = Vec::new();
        for at in open..close {
            match &tokens[at].kind {
                TokenKind::LParen | TokenKind::LBracket | TokenKind::LBrace => around.push(at),
                TokenKind::RParen | TokenKind::RBracket | TokenKind::RBrace => {
                    around.pop();
                }
                _ => {}
            }
            if !named(&tokens, at) || super::list_chains::field(&tokens, at) {
                continue;
            }
            let first = matches!(tokens[at - 1].kind, TokenKind::LBrace | TokenKind::Comma);
            let inside = around.last().is_some_and(|open| {
                is(&tokens, *open, &TokenKind::LBrace) && holds_fields(&tokens, *open)
            });
            if first && inside {
                if is(&tokens, at + 1, &TokenKind::Colon) {
                    continue;
                }
                fields.push(at);
            }
            names.push(at);
        }
    }
    for at in names {
        tokens[at].kind = TokenKind::Ident(name.clone());
    }
    for at in fields.into_iter().rev() {
        let mut span = tokens[at].span;
        span.end = span.start;
        for kind in [TokenKind::Colon, TokenKind::Ident(NAME.to_owned())] {
            tokens.insert(at, Token { kind, span });
        }
    }
    tokens
}
