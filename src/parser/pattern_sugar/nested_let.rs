//! `if let Err(Bank::NoFunds { need }) = value { a } else { b }`, a pattern
//! inside a pattern, as the `match` it stands for (`tuple_match`), rewritten in
//! the token stream before parsing:
//!
//! ```text
//! match value { Err(Bank::NoFunds { need }) => { a } _ => { b } }
//! ```
//!
//! Without `else` the last arm is `{}`. Behind an `else` the `match` stands in
//! its own braces. `while let` is such an `if let` in a `loop` by then. An
//! `if let` that goes on with `&&` keeps its tokens.

use super::super::assertions::{is, word};
use super::super::tuple_match::patterns::{closing, nested};
use crate::lexer::{Token, TokenKind};

/// One such `if let`.
struct Choice {
    pattern: (usize, usize),
    value: (usize, usize),
    /// The braces of the first block.
    then: (usize, usize),
    /// What stands behind `else`, and the token after all of it.
    otherwise: Option<(usize, usize)>,
    end: usize,
}

/// The first token of the kind from `index` on that stands in no bracket.
fn find(tokens: &[Token], mut index: usize, kind: &TokenKind) -> Option<usize> {
    loop {
        if is(tokens, index, kind) {
            return Some(index);
        }
        index = match tokens.get(index)?.kind {
            TokenKind::LParen | TokenKind::LBracket | TokenKind::LBrace => {
                closing(tokens, index)? + 1
            }
            TokenKind::RParen
            | TokenKind::RBracket
            | TokenKind::RBrace
            | TokenKind::Semicolon
            | TokenKind::Eof => return None,
            _ => index + 1,
        };
    }
}

/// The token after the `if` chain whose `if` is at `at`.
fn chain_end(tokens: &[Token], mut at: usize) -> Option<usize> {
    loop {
        let mut from = at + 1;
        if word(tokens, from) == Some("let") {
            from = find(tokens, from, &TokenKind::Eq)? + 1;
        }
        let close = closing(tokens, find(tokens, from, &TokenKind::LBrace)?)?;
        if word(tokens, close + 1) != Some("else") {
            return Some(close + 1);
        }
        if word(tokens, close + 2) != Some("if") {
            return Some(closing(tokens, close + 2)? + 1);
        }
        at = close + 2;
    }
}

fn choice(tokens: &[Token], at: usize) -> Option<Choice> {
    if word(tokens, at) != Some("if") || word(tokens, at + 1) != Some("let") {
        return None;
    }
    let equals = find(tokens, at + 2, &TokenKind::Eq)?;
    if !nested(tokens, at + 2, equals) {
        return None;
    }
    let open = find(tokens, equals + 1, &TokenKind::LBrace)?;
    let joined = (equals + 1..open).any(|index| is(tokens, index, &TokenKind::AndAnd));
    if joined || matches!(word(tokens, equals + 1), Some("if" | "match")) {
        return None;
    }
    let close = closing(tokens, open)?;
    let otherwise = (word(tokens, close + 1) == Some("else")).then_some(close + 2);
    let end = match otherwise {
        None => close + 1,
        Some(start) if word(tokens, start) == Some("if") => chain_end(tokens, start)?,
        Some(start) => closing(tokens, start)? + 1,
    };
    Some(Choice {
        pattern: (at + 2, equals),
        value: (equals + 1, open),
        then: (open, close + 1),
        otherwise: otherwise.map(|start| (start, end)),
        end,
    })
}

fn rewrite(tokens: &[Token], start: usize, end: usize, output: &mut Vec<Token>) {
    let mut index = start;
    while index < end {
        let Some(choice) = choice(tokens, index).filter(|choice| choice.end <= end) else {
            output.push(tokens[index].clone());
            index += 1;
            continue;
        };
        let put = |output: &mut Vec<Token>, kinds: &[TokenKind], at: usize| {
            let span = tokens[at].span;
            output.extend(kinds.iter().map(|kind| Token {
                kind: kind.clone(),
                span,
            }));
        };
        let ident = |text: &str| TokenKind::Ident(text.to_owned());
        let braces = index > 0 && word(tokens, index - 1) == Some("else");
        if braces {
            put(output, &[TokenKind::LBrace], index);
        }
        put(output, &[ident("match")], index);
        rewrite(tokens, choice.value.0, choice.value.1, output);
        put(output, &[TokenKind::LBrace], index + 1);
        output.extend_from_slice(&tokens[choice.pattern.0..choice.pattern.1]);
        put(output, &[TokenKind::FatArrow], choice.pattern.1);
        rewrite(tokens, choice.then.0, choice.then.1, output);
        let last = choice.then.1 - 1;
        put(output, &[ident("_"), TokenKind::FatArrow], last);
        match choice.otherwise {
            None => put(output, &[TokenKind::LBrace, TokenKind::RBrace], last),
            Some((from, to)) if word(tokens, from) == Some("if") => {
                put(output, &[TokenKind::LBrace], last);
                rewrite(tokens, from, to, output);
                put(output, &[TokenKind::RBrace], to - 1);
            }
            Some((from, to)) => rewrite(tokens, from, to, output),
        }
        put(output, &[TokenKind::RBrace], choice.end - 1);
        if braces {
            put(output, &[TokenKind::RBrace], choice.end - 1);
        }
        index = choice.end;
    }
}

pub(in crate::parser) fn normalize(tokens: Vec<Token>) -> Vec<Token> {
    if !(0..tokens.len()).any(|index| choice(&tokens, index).is_some()) {
        return tokens;
    }
    let mut output = Vec::with_capacity(tokens.len() + 32);
    rewrite(&tokens, 0, tokens.len(), &mut output);
    output
}
