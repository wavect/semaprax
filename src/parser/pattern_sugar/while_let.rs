//! `while let pattern = value { body }` as `loop { if let pattern = value
//! { body } else { break; } }`, rewritten in the token stream before parsing, so
//! the exits of the body are read as those of any other loop.
//!
//! A value that starts with `if` or `match` has braces of its own and keeps its
//! tokens, and with them the refusal the parser gives. Loop labels are refused
//! here with the forms that replace them.

use super::super::assertions::{is, word};
use crate::diagnostic::Diagnostic;
use crate::lexer::{Token, TokenKind, LABEL_HELP};

fn ident(text: &str) -> TokenKind {
    TokenKind::Ident(text.to_owned())
}

/// The `{` of the body and its `}` for the `while` at `at`.
fn body(tokens: &[Token], at: usize) -> Option<(usize, usize)> {
    let mut depth = 0usize;
    let mut open = None;
    for index in at + 2..tokens.len() {
        match tokens[index].kind {
            TokenKind::Eq
                if depth == 0 && matches!(word(tokens, index + 1), Some("if" | "match")) =>
            {
                return None;
            }
            TokenKind::LBrace if depth == 0 && open.is_none() => {
                // `Some { value: x } = o` is a pattern with fields, and a `{`
                // behind the `=` begins the value.
                if tokens[index - 1].kind != TokenKind::Eq
                    && (at..index).any(|before| tokens[before].kind == TokenKind::Eq)
                {
                    open = Some(index);
                }
                depth += 1;
            }
            TokenKind::LParen | TokenKind::LBracket | TokenKind::LBrace => depth += 1,
            TokenKind::RParen | TokenKind::RBracket | TokenKind::RBrace => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    if let Some(open) = open {
                        return Some((open, index));
                    }
                }
            }
            TokenKind::Semicolon if depth == 0 => return None,
            _ => {}
        }
    }
    None
}

/// A clause behind the value of the `while let` at `at`, before its `{`.
fn clause(tokens: &[Token], at: usize, open: usize) -> Option<usize> {
    let value = (at..open).find(|index| tokens[*index].kind == TokenKind::Eq)? + 1;
    (value + 1..open).find(|index| {
        matches!(word(tokens, *index), Some("invariant" | "decreases"))
            && matches!(
                tokens[index - 1].kind,
                TokenKind::Ident(_) | TokenKind::RParen | TokenKind::RBracket | TokenKind::RBrace
            )
    })
}

pub(in crate::parser) fn normalize(
    tokens: Vec<Token>,
    path: &str,
) -> Result<Vec<Token>, Diagnostic> {
    let at_let = |index: usize| {
        word(&tokens, index) == Some("while") && word(&tokens, index + 1) == Some("let")
    };
    // `outer: for x in items {` where a statement starts.
    let label = (1..tokens.len()).find(|index| {
        is(&tokens, *index, &TokenKind::Colon)
            && matches!(word(&tokens, index + 1), Some("for" | "while" | "loop"))
            && !is(&tokens, index + 2, &TokenKind::Comma)
            && !is(&tokens, index + 2, &TokenKind::RBrace)
            && index.checked_sub(2).is_some_and(|before| {
                matches!(
                    tokens[before].kind,
                    TokenKind::Semicolon | TokenKind::LBrace | TokenKind::RBrace
                )
            })
    });
    if let Some(label) = label {
        let error = Diagnostic::error("SPX-P106", "a loop has no label", tokens[label - 1].span);
        return Err(error.at_path(path).with_help(LABEL_HELP));
    }
    if !(0..tokens.len()).any(at_let) {
        return Ok(tokens);
    }
    let mut output = Vec::with_capacity(tokens.len() + 16);
    let mut closes = Vec::new();
    for (index, token) in tokens.iter().enumerate() {
        let span = token.span;
        let put = |output: &mut Vec<Token>, kind| output.push(Token { kind, span });
        let loops = at_let(index).then(|| body(&tokens, index)).flatten();
        if let Some((open, close)) = loops {
            if let Some(clause) = clause(&tokens, index, open) {
                let text = "a `while let` takes no `invariant` or `decreases`";
                let error = Diagnostic::error("SPX-P106", text, tokens[clause].span);
                return Err(error.at_path(path).with_help(
                    "write the clause on a `loop` with the pattern inside, \
                     `loop invariant total >= 0 { if let Some(x) = next { … } else { break; } }`",
                ));
            }
            closes.push(close);
            for kind in [ident("loop"), TokenKind::LBrace, ident("if")] {
                put(&mut output, kind);
            }
            continue;
        }
        output.push(token.clone());
        if closes.last() == Some(&index) {
            closes.pop();
            for kind in [
                ident("else"),
                TokenKind::LBrace,
                ident("break"),
                TokenKind::Semicolon,
                TokenKind::RBrace,
                TokenKind::RBrace,
            ] {
                put(&mut output, kind);
            }
        }
    }
    Ok(output)
}
