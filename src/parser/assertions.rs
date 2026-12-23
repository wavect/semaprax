//! `assert(condition);` and `assert_eq(a, b);` in test functions, rewritten in
//! the token stream before parsing.
//!
//! ```text
//! assert(ready(x));      if !(ready(x)) { return 1; }
//! assert_eq(f(2), 4);    if (f(2)) != (4) { return 2; }
//! ```
//!
//! A failed assertion ends the test with its position among the function's
//! assertions, counted from 1, so the existing rule that a test passes by
//! returning `0` is unchanged. A file that declares or imports the name keeps
//! its own function.

use std::collections::BTreeSet;

use super::lookahead::{generic_closes, GenericClose};
use crate::ast::Span;
use crate::diagnostic::Diagnostic;
use crate::lexer::{Token, TokenKind};

const NAMES: [&str; 2] = ["assert", "assert_eq"];

pub(super) fn word(tokens: &[Token], index: usize) -> Option<&str> {
    match tokens.get(index).map(|token| &token.kind) {
        Some(TokenKind::Ident(word)) => Some(word),
        _ => None,
    }
}

pub(super) fn is(tokens: &[Token], index: usize, kind: &TokenKind) -> bool {
    tokens.get(index).is_some_and(|token| token.kind == *kind)
}

fn after(span: Span) -> Span {
    Span {
        start: span.end,
        column: span.column + (span.end - span.start),
        ..span
    }
}

/// `fn test_<name>() -> i64`, the shape a Project runs as a test case.
fn is_test(tokens: &[Token], name: usize) -> bool {
    word(tokens, name).is_some_and(|name| name.starts_with("test_"))
        && is(tokens, name + 1, &TokenKind::LParen)
        && is(tokens, name + 2, &TokenKind::RParen)
        && is(tokens, name + 3, &TokenKind::Arrow)
        && word(tokens, name + 4) == Some("i64")
}

/// Names this file binds for itself.
fn own_names(tokens: &[Token]) -> BTreeSet<&str> {
    (0..tokens.len())
        .filter_map(|index| {
            let name = word(tokens, index).filter(|name| NAMES.contains(name))?;
            let before = index.checked_sub(1).and_then(|index| word(tokens, index));
            (matches!(before, Some("fn" | "as" | "let" | "mut"))
                || is(tokens, index + 1, &TokenKind::Colon))
            .then_some(name)
        })
        .collect()
}

/// The `)` closing the `(` at `open`, and the commas between its arguments.
fn arguments(
    tokens: &[Token],
    closes: &[GenericClose],
    open: usize,
) -> Option<(usize, Vec<usize>)> {
    let mut depth = 0usize;
    let mut angles = 0usize;
    let mut commas = Vec::new();
    for index in open..tokens.len() {
        match tokens[index].kind {
            TokenKind::LParen | TokenKind::LBrace | TokenKind::LBracket => depth += 1,
            TokenKind::RParen | TokenKind::RBrace | TokenKind::RBracket => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some((index, commas));
                }
            }
            TokenKind::Lt if depth == 1 && type_arguments(tokens, closes, index) => angles += 1,
            TokenKind::Gt if depth == 1 => angles = angles.saturating_sub(1),
            TokenKind::Comma if depth == 1 && angles == 0 => commas.push(index),
            _ => {}
        }
    }
    None
}

/// Whether the `<` at `open` starts type arguments, by the parser's own rule:
/// a paired list followed by a call, a payload or a case.
pub(super) fn type_arguments(tokens: &[Token], closes: &[GenericClose], open: usize) -> bool {
    if closes[open] == GenericClose::Unmatched {
        return false;
    }
    let mut depth = 0usize;
    for index in open..tokens.len() {
        match tokens[index].kind {
            TokenKind::Lt => depth += 1,
            TokenKind::Gt => {
                depth -= 1;
                if depth == 0 {
                    return matches!(
                        tokens.get(index + 1).map(|token| &token.kind),
                        Some(TokenKind::LParen | TokenKind::LBrace | TokenKind::ColonColon)
                    );
                }
            }
            _ => {}
        }
    }
    false
}

pub(super) fn normalize(tokens: Vec<Token>, path: &str) -> Result<Vec<Token>, Diagnostic> {
    if !(0..tokens.len()).any(|index| word(&tokens, index).is_some_and(|w| NAMES.contains(&w))) {
        return Ok(tokens);
    }
    let own = own_names(&tokens);
    let closes = generic_closes(&tokens);
    let mut output = Vec::with_capacity(tokens.len() + 64);
    let mut in_test = false;
    let mut count = 0i64;
    // Tokens replaced while copying the arguments of the current assertion.
    let mut comma = None;
    let mut close = None;
    for (index, token) in tokens.iter().enumerate() {
        let at = |kind: TokenKind, span: Span| Token { kind, span };
        if word(&tokens, index) == Some("fn") && word(&tokens, index + 1).is_some() {
            in_test = is_test(&tokens, index + 1);
            count = 0;
        }
        if comma == Some(index) {
            output.push(at(TokenKind::RParen, token.span));
            output.push(at(TokenKind::BangEq, token.span));
            output.push(at(TokenKind::LParen, after(token.span)));
            continue;
        }
        if close == Some(index) {
            let end = after(token.span);
            output.push(token.clone());
            output.push(at(TokenKind::LBrace, end));
            output.push(at(TokenKind::Ident("return".to_owned()), end));
            output.push(at(TokenKind::Int(count), end));
            continue;
        }
        if close.is_some_and(|close| close + 1 == index) {
            output.push(token.clone());
            output.push(at(TokenKind::RBrace, after(token.span)));
            close = None;
            continue;
        }
        let name = word(&tokens, index)
            .filter(|name| NAMES.contains(name) && !own.contains(name))
            .filter(|_| {
                index
                    .checked_sub(1)
                    .and_then(|before| tokens.get(before))
                    .is_some_and(|before| {
                        matches!(
                            before.kind,
                            TokenKind::LBrace | TokenKind::RBrace | TokenKind::Semicolon
                        )
                    })
            });
        let Some(name) = name else {
            output.push(token.clone());
            continue;
        };
        let refuse = |message: String, help: &str| {
            Err(Diagnostic::error("SPX-P106", message, token.span)
                .at_path(path)
                .with_help(help))
        };
        if is(&tokens, index + 1, &TokenKind::Bang) && is(&tokens, index + 2, &TokenKind::LParen) {
            return refuse(
                format!("`{name}!` is not a macro here"),
                "write `assert(condition);` or `assert_eq(a, b);` without `!`, in a test function",
            );
        }
        if !is(&tokens, index + 1, &TokenKind::LParen) {
            output.push(token.clone());
            continue;
        }
        let Some((end, commas)) = arguments(&tokens, &closes, index + 1) else {
            output.push(token.clone());
            continue;
        };
        let statement = is(&tokens, end + 1, &TokenKind::Semicolon);
        if !in_test && !statement {
            // An unknown function used as a value; the verifier names it.
            output.push(token.clone());
            continue;
        }
        if !in_test {
            return refuse(
                format!("`{name}` is a statement of test functions"),
                "state what a caller owes as `requires condition` and what the function promises as `ensures condition`, both before `{`; a test is `fn test_<name>() -> i64`",
            );
        }
        if commas.len() != usize::from(name == "assert_eq")
            || end == index + 2
            || commas.iter().any(|comma| comma + 1 == end)
        {
            return refuse(
                format!("`{name}` takes {}", if name == "assert" { "one condition" } else { "two values" }),
                "write `assert(condition);` or `assert_eq(a, b);` without a message; a failed test reports the condition and both values",
            );
        }
        if !statement {
            return refuse(
                format!("`{name}` is a statement without a value"),
                "end it with `;` and let the test return `0`",
            );
        }
        count += 1;
        output.push(at(TokenKind::Ident("if".to_owned()), token.span));
        if name == "assert" {
            output.push(at(TokenKind::Bang, after(token.span)));
        }
        comma = commas.first().copied();
        close = Some(end);
    }
    Ok(output)
}
