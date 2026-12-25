//! `Counter::new()`, a function of a class without `self`
//! (`docs/METHOD-CALLS-V1.md`):
//!
//! ```text
//! class Counter { n: i64, fn from(n: i64) -> Self { Self { n: n } } }
//! Counter::from(3)
//!
//! class Counter { n: i64, }
//! fn Counter_from(n: i64) -> Counter { Counter { n: n } }
//! Counter_from(3)
//! ```
//!
//! Rewritten in the token stream before parsing. Only a function that the file
//! calls this way moves behind its class, so a class that parsed before stays as
//! it is. `Self` in a function of a class without type parameters is the class.

use std::collections::BTreeSet;

use super::assertions::{is, word};
use super::tuple_match::patterns::closing;
use super::Parser;
use crate::lexer::{Token, TokenKind};

/// A class and its functions.
pub(super) struct Class {
    pub(super) name: String,
    pub(super) open: usize,
    pub(super) close: usize,
    pub(super) functions: Vec<Function>,
}

pub(super) struct Function {
    pub(super) name: String,
    /// The first token, that of its attribute if it has one.
    pub(super) start: usize,
    /// The `fn`.
    pub(super) keyword: usize,
    /// The token after its `}`.
    pub(super) end: usize,
    pub(super) receiver: bool,
}

/// The class whose `class` is at `at`, unless it has type parameters.
pub(super) fn class(tokens: &[Token], at: usize) -> Option<Class> {
    if word(tokens, at) != Some("class") {
        return None;
    }
    let name = word(tokens, at + 1)?.to_owned();
    if is(tokens, at + 2, &TokenKind::Lt) {
        return None;
    }
    let open =
        (at + 2..tokens.len().min(at + 12)).find(|index| is(tokens, *index, &TokenKind::LBrace))?;
    members(tokens, name, open)
}

/// What the `{` at `open` holds for `name`.
pub(super) fn members(tokens: &[Token], name: String, open: usize) -> Option<Class> {
    let close = closing(tokens, open)?;
    let mut functions = Vec::new();
    let mut start = open + 1;
    let mut index = open + 1;
    while index < close {
        match &tokens[index].kind {
            // The end of a field.
            TokenKind::Comma => start = index + 1,
            TokenKind::LParen | TokenKind::LBracket | TokenKind::LBrace => {
                index = closing(tokens, index)?;
            }
            TokenKind::Ident(keyword)
                if keyword == "fn" && is(tokens, index + 2, &TokenKind::LParen) =>
            {
                let end = closing(tokens, index + 2)?;
                let body = (end..close).find(|at| {
                    matches!(tokens[*at].kind, TokenKind::LBrace | TokenKind::Semicolon)
                })?;
                let last = closing(tokens, body)?;
                functions.push(Function {
                    name: word(tokens, index + 1)?.to_owned(),
                    start,
                    keyword: index,
                    end: last + 1,
                    receiver: (index + 3..end).any(|at| word(tokens, at) == Some("self")),
                });
                start = last + 1;
                index = last;
            }
            _ => {}
        }
        index += 1;
    }
    Some(Class {
        name,
        open,
        close,
        functions,
    })
}

/// The name of the free function.
fn free(class: &str, function: &str) -> String {
    format!("{class}_{function}")
}

pub(super) fn normalize(mut tokens: Vec<Token>) -> Vec<Token> {
    let classes: Vec<Class> = (0..tokens.len())
        .filter_map(|at| class(&tokens, at))
        .collect();
    if classes.is_empty() {
        return tokens;
    }
    for class in &classes {
        for function in &class.functions {
            for token in &mut tokens[function.start..function.end] {
                if matches!(&token.kind, TokenKind::Ident(word) if word == "Self") {
                    token.kind = TokenKind::Ident(class.name.clone());
                }
            }
        }
    }
    let names: BTreeSet<&str> = (0..tokens.len())
        .filter_map(|at| word(&tokens, at))
        .collect();
    let mut calls = BTreeSet::new();
    let mut called = BTreeSet::new();
    for at in 0..tokens.len() {
        let (Some(name), Some(function)) = (word(&tokens, at), word(&tokens, at + 2)) else {
            continue;
        };
        if is(&tokens, at + 1, &TokenKind::ColonColon)
            && is(&tokens, at + 3, &TokenKind::LParen)
            && !names.contains(free(name, function).as_str())
            && classes.iter().any(|class| {
                class.name == name
                    && (class.functions.iter())
                        .any(|known| known.name == function && !known.receiver)
            })
        {
            calls.insert(at);
            called.insert(free(name, function));
        }
    }
    if calls.is_empty() {
        return tokens;
    }
    // Calls keep their place, then functions move behind the class.
    let copied = |range: std::ops::Range<usize>, output: &mut Vec<Token>| {
        let mut at = range.start;
        while at < range.end {
            if calls.contains(&at) {
                let (Some(name), Some(function)) = (word(&tokens, at), word(&tokens, at + 2))
                else {
                    unreachable!("a call has two names");
                };
                output.push(Token {
                    kind: TokenKind::Ident(free(name, function)),
                    span: tokens[at].span.merge(tokens[at + 2].span),
                });
                at += 3;
            } else {
                output.push(tokens[at].clone());
                at += 1;
            }
        }
    };
    let mut output = Vec::with_capacity(tokens.len());
    let mut from = 0;
    for class in &classes {
        let moved = |function: &&Function| {
            !function.receiver && called.contains(&free(&class.name, &function.name))
        };
        for function in class.functions.iter().filter(moved) {
            copied(from..function.start, &mut output);
            from = function.end;
        }
        copied(from..class.close + 1, &mut output);
        from = class.close + 1;
        for function in class.functions.iter().filter(moved) {
            // `pub` between the attribute and `fn` is for methods only.
            let attribute = if is(&tokens, function.start, &TokenKind::At) {
                closing(&tokens, function.start + 2).map_or(function.start, |close| close + 1)
            } else {
                function.start
            };
            copied(function.start..attribute, &mut output);
            output.push(tokens[function.keyword].clone());
            output.push(Token {
                kind: TokenKind::Ident(free(&class.name, &function.name)),
                span: tokens[function.keyword + 1].span,
            });
            copied(function.keyword + 2..function.end, &mut output);
        }
    }
    copied(from..tokens.len(), &mut output);
    output
}

impl Parser {
    /// What to write for `Counter::name(…)` where no such function moved.
    pub(super) fn class_call_help(&self, class: &str, function: &str) -> Option<String> {
        let declared = (1..self.tokens.len()).any(|at| {
            word(&self.tokens, at) == Some(class) && word(&self.tokens, at - 1) == Some("class")
        });
        declared.then(|| {
            format!(
                "`{class}::{function}(…)` calls a function that the class `{class}` declares \
                 without `self`, `fn {function}(…) -> {class} {{ … }}`, in a class without type \
                 parameters and a file without another `{class}_{function}`; a method with \
                 `self` is called on a value, `value.{function}(…)`"
            )
        })
    }
}
