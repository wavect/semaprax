//! `let Some(n) = value else { … };` and the same with `Ok`, rewritten in the
//! token stream to the `let` that `let_exit` reads:
//!
//! ```text
//! let Some(n) = find(c) else { return 2; };
//! let n = match find(c) { Some(n) => n, None => { return 2; }, };
//! ```
//!
//! The block after `else` leaves: its last statement is `return`, `break` or
//! `continue`. Every other pattern keeps its tokens and the parser's refusal.

use super::super::assertions::{is, word};
use crate::diagnostic::Diagnostic;
use crate::lexer::{Token, TokenKind};

const LEAVE_HELP: &str = "end the block with `return value;`, `break;` or `continue;`: `let \
                          Some(n) = value else { return 2; };`. To go on with another value, \
                          write `let n = match value { Some(n) => n, None => 0, };`";
const ELSE_HELP: &str = "write `let Some(n) = value else { return 2; };`, where `value` is a name \
                         or a call: bind a `match` or an `if` to a name first";
const NAME_HELP: &str = "bind one name, `let Some(n) = value else { … };`, and take it apart \
                         after it";

fn ident(text: &str) -> TokenKind {
    TokenKind::Ident(text.to_owned())
}

/// One accepted form, by its token places.
struct Form {
    at: usize,
    otherwise: usize,
    /// The `}` of the block.
    close: usize,
}

/// The token after `index`, past the group that `index` opens.
fn next(tokens: &[Token], index: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (at, token) in tokens.iter().enumerate().skip(index) {
        match token.kind {
            TokenKind::LParen | TokenKind::LBrace | TokenKind::LBracket => depth += 1,
            TokenKind::RParen | TokenKind::RBrace | TokenKind::RBracket => {
                depth = depth.checked_sub(1)?;
            }
            _ => {}
        }
        if depth == 0 {
            return Some(at + 1);
        }
    }
    None
}

/// The first token at or after `start` in its group that `stop` accepts.
fn find(tokens: &[Token], start: usize, stop: impl Fn(usize) -> bool) -> Option<usize> {
    let mut index = start;
    while index < tokens.len() {
        if stop(index) {
            return Some(index);
        }
        index = next(tokens, index)?;
    }
    None
}

/// Whether the last statement of the block `open..=close` leaves it.
fn leaves(tokens: &[Token], open: usize, close: usize) -> bool {
    let mut last = open + 1;
    let mut index = last;
    while index < close {
        let ends = is(tokens, index, &TokenKind::Semicolon)
            || is(tokens, index, &TokenKind::LBrace) && word(tokens, last) != Some("return");
        let Some(after) = next(tokens, index) else {
            return false;
        };
        index = after;
        if ends && index < close {
            last = index;
        }
    }
    matches!(word(tokens, last), Some("return" | "break" | "continue"))
}

/// The form at `at`, where `let Some(` or `let Ok(` starts a statement.
fn form(tokens: &[Token], at: usize) -> Result<Form, (usize, &'static str, &'static str)> {
    let named = word(tokens, at + 3).is_some_and(|name| !matches!(name, "_" | "mut"))
        && is(tokens, at + 4, &TokenKind::RParen)
        && is(tokens, at + 5, &TokenKind::Eq);
    if !named {
        let message = "a `let` with `else` binds one name";
        return Err((at + 1, message, NAME_HELP));
    }
    let ends = |index: usize| {
        is(tokens, index, &TokenKind::Semicolon)
            || word(tokens, index) == Some("else") && !is(tokens, index - 1, &TokenKind::RBrace)
    };
    let otherwise = find(tokens, at + 6, ends)
        .filter(|found| is(tokens, found + 1, &TokenKind::LBrace))
        .filter(|found| *found > at + 6 && !matches!(word(tokens, at + 6), Some("if" | "match")));
    let Some(otherwise) = otherwise else {
        let message = "a `let` whose pattern may not match needs an `else` block";
        return Err((at + 1, message, ELSE_HELP));
    };
    let after =
        next(tokens, otherwise + 1).filter(|after| is(tokens, *after, &TokenKind::Semicolon));
    let Some(after) = after else {
        return Err((
            otherwise,
            "expected `;` after the `else` block of a `let`",
            ELSE_HELP,
        ));
    };
    let close = after - 1;
    if !leaves(tokens, otherwise + 1, close) {
        let message = "the `else` block of a `let` has to leave";
        return Err((otherwise, message, LEAVE_HELP));
    }
    Ok(Form {
        at,
        otherwise,
        close,
    })
}

pub(in crate::parser) fn normalize(
    tokens: Vec<Token>,
    path: &str,
) -> Result<Vec<Token>, Diagnostic> {
    let starts = |index: usize| {
        let statement = [TokenKind::LBrace, TokenKind::Semicolon, TokenKind::RBrace];
        word(&tokens, index) == Some("let")
            && matches!(word(&tokens, index + 1), Some("Some" | "Ok"))
            && is(&tokens, index + 2, &TokenKind::LParen)
            && index
                .checked_sub(1)
                .is_some_and(|before| statement.contains(&tokens[before].kind))
    };
    let mut forms = Vec::new();
    for at in (0..tokens.len()).filter(|index| starts(*index)) {
        let form = form(&tokens, at).map_err(|(token, message, help)| {
            Diagnostic::error("SPX-P106", message, tokens[token].span)
                .at_path(path)
                .with_help(help)
        })?;
        forms.push(form);
    }
    if forms.is_empty() {
        return Ok(tokens);
    }
    let mut output = Vec::with_capacity(tokens.len() + forms.len() * 16);
    let mut forms = forms.into_iter().peekable();
    // The forms whose block is not copied yet, the innermost last.
    let mut open: Vec<Form> = Vec::new();
    let mut index = 0;
    while index < tokens.len() {
        let span = tokens[index].span;
        let mut put = |kinds: Vec<TokenKind>| {
            output.extend(kinds.into_iter().map(|kind| Token { kind, span }));
        };
        if let Some(form) = forms.next_if(|form| form.at == index) {
            // `let n = match value`
            put(vec![ident("let"), tokens[index + 3].kind.clone()]);
            put(vec![TokenKind::Eq, ident("match")]);
            open.push(form);
            index += 6;
            continue;
        }
        if let Some(form) = open.last().filter(|form| form.otherwise == index) {
            let (case, name) = (&tokens[form.at + 1].kind, &tokens[form.at + 3].kind);
            let mut kinds = vec![TokenKind::LBrace, case.clone(), TokenKind::LParen];
            kinds.extend([name.clone(), TokenKind::RParen, TokenKind::FatArrow]);
            kinds.extend([name.clone(), TokenKind::Comma]);
            if word(&tokens, form.at + 1) == Some("Some") {
                kinds.push(ident("None"));
            } else {
                kinds.extend([
                    ident("Err"),
                    TokenKind::LParen,
                    ident("_"),
                    TokenKind::RParen,
                ]);
            }
            kinds.push(TokenKind::FatArrow);
            put(kinds);
            index += 1;
            continue;
        }
        put(vec![tokens[index].kind.clone()]);
        if open.last().is_some_and(|form| form.close == index) {
            open.pop();
            put(vec![TokenKind::Comma, TokenKind::RBrace]);
        }
        index += 1;
    }
    Ok(output)
}
