//! `let n = option.ok_or(error)?;` as the `let` that `let_exit` reads:
//!
//! ```text
//! let n = string_to_i64(text).ok_or("no number")?;
//! let n = match string_to_i64(text) { Some(value) => value, None => { return Err("no number"); }, };
//! ```
//!
//! The same for `n = …;` and `n += …;`. A value that leaves this way may stand
//! in a loop and beside a live text, where a `?` may not. The option is a call
//! or a name whose scalar the tokens show, `v.pop()` or `m.get(key)`, and the
//! error is a literal, a name, a field, or a text or a record of those, so that
//! nothing shows when it is evaluated for `None` only. Every other `ok_or` is `method_calls::ok_or`.

use super::super::assertions::{is, word};
use super::super::casts::scalar_word;
use super::super::prelude_constructor::own_names;
use super::copy_try::{fresh, Source};
use crate::lexer::{Token, TokenKind};

/// One accepted `ok_or`: the first token of the option, the `.`, and the `?`.
struct Form {
    option: usize,
    dot: usize,
    question: usize,
}

/// Whether the fields between two brackets only read.
fn plain_fields(source: &Source<'_>, from: usize, until: usize) -> bool {
    source.tokens[from..until].iter().all(|token| {
        matches!(
            token.kind,
            TokenKind::Ident(_)
                | TokenKind::String(_)
                | TokenKind::Int(_)
                | TokenKind::Int32(_)
                | TokenKind::Uint32(_)
                | TokenKind::Uint8(_)
                | TokenKind::Usize(_)
                | TokenKind::Char(_)
                | TokenKind::Colon
                | TokenKind::Comma
                | TokenKind::Dot
                | TokenKind::Minus
        )
    })
}

impl Source<'_> {
    /// Whether the tokens from `from` to `until` are one error that only reads.
    fn plain_error(&self, from: usize, until: usize) -> bool {
        let place = |from: usize, until: usize| {
            until > from
                && (until - from) % 2 == 1
                && (from..until).all(|index| {
                    if (index - from).is_multiple_of(2) {
                        self.word(index).is_some()
                    } else {
                        self.is(index, &TokenKind::Dot)
                    }
                })
        };
        let kind = |index: usize| self.tokens.get(index).map(|token| &token.kind);
        let literal = |index: usize| {
            matches!(
                kind(index),
                Some(
                    TokenKind::String(_)
                        | TokenKind::Int(_)
                        | TokenKind::Int32(_)
                        | TokenKind::Uint32(_)
                        | TokenKind::Uint8(_)
                        | TokenKind::Usize(_)
                        | TokenKind::Char(_)
                )
            )
        };
        let quiet_text = |index: usize| matches!(kind(index), Some(TokenKind::String(text)) if holes_only_read(text));
        match until - from {
            0 => return false,
            1 if literal(from) => return true,
            2 if self.is(from, &TokenKind::Minus) && literal(from + 1) => return true,
            2 if self.word(from) == Some("f") => return quiet_text(from + 1),
            _ => {}
        }
        if place(from, until) {
            return true;
        }
        // `Bad::Low` or `Bad::Low { by: 4 }`.
        if self.word(from).is_some()
            && self.is(from + 1, &TokenKind::ColonColon)
            && self.word(from + 2).is_some()
        {
            return until == from + 3
                || (self.is(from + 3, &TokenKind::LBrace)
                    && self.partner.get(from + 3).copied().flatten() == Some(until - 1)
                    && plain_fields(self, from + 4, until - 1));
        }
        // A record of the file: `Bad { code: 4 }` or `Bad(4)`.
        let record = (1..self.tokens.len()).any(|index| {
            self.word(index - 1) == Some("record") && self.word(index) == self.word(from)
        });
        if record && self.partner.get(from + 1).copied().flatten() == Some(until - 1) {
            return plain_fields(self, from + 2, until - 1);
        }
        // The call that `f"…"` is.
        if self.word(from) != Some("string_format")
            || self.partner.get(from + 1).copied().flatten() != Some(until - 1)
            || !quiet_text(from + 2)
        {
            return false;
        }
        let mut at = from + 3;
        while at < until - 1 {
            let end = (at + 1..until)
                .find(|index| *index == until - 1 || self.is(*index, &TokenKind::Comma))
                .unwrap_or(until - 1);
            if !self.is(at, &TokenKind::Comma) || !place(at + 1, end) {
                return false;
            }
            at = end;
        }
        true
    }

    /// Whether the function `name` gives an `Option` of a scalar.
    fn gives_scalar(&self, name: &str) -> bool {
        let mut callees = (self.functions.iter()).filter(|function| function.name == name);
        match (callees.next(), callees.next()) {
            (None, _) => matches!(name, "string_to_i64" | "string_to_f64"),
            (Some(function), None) => (function.outcome.as_ref())
                .is_some_and(|outcome| outcome.scalar && outcome.error.is_none()),
            _ => false,
        }
    }

    /// Whether the nearest `name: T` or `let name = call(…);` before `at` shows
    /// an `Option` of a scalar.
    fn names_scalar(&self, name: &str, at: usize) -> bool {
        let Some(introduced) = (1..at).rev().find(|index| {
            self.word(*index) == Some(name)
                && (self.is(index + 1, &TokenKind::Colon)
                    || (self.is(index + 1, &TokenKind::Eq)
                        && matches!(self.word(index - 1), Some("let" | "mut"))))
        }) else {
            return false;
        };
        let after = introduced + 2;
        if self.is(introduced + 1, &TokenKind::Eq) {
            return self.is(after + 1, &TokenKind::LParen)
                && self.word(after).is_some_and(|name| self.gives_scalar(name))
                && self.partner[after + 1]
                    .is_some_and(|close| self.is(close + 1, &TokenKind::Semicolon));
        }
        self.word(after) == Some("Option")
            && self.is(after + 1, &TokenKind::Lt)
            && (self.word(after + 2)).is_some_and(|word| scalar_word(word).is_some())
            && self.is(after + 3, &TokenKind::Gt)
    }

    /// Whether `name` is declared as a map with a scalar in each entry.
    fn maps_scalar(&self, name: &str, at: usize) -> bool {
        let Some(introduced) = (1..at)
            .rev()
            .find(|index| self.word(*index) == Some(name) && self.is(index + 1, &TokenKind::Colon))
        else {
            return false;
        };
        let mut map = introduced + 2;
        if matches!(self.word(map), Some("borrow" | "own")) {
            map += 1;
        }
        self.word(map) == Some("Map")
            && self.is(map + 1, &TokenKind::Lt)
            && self.is(map + 3, &TokenKind::Comma)
            && (self.word(map + 4)).is_some_and(|word| scalar_word(word).is_some())
            && self.is(map + 5, &TokenKind::Gt)
    }

    /// The first token of the option that ends before the `.` at `dot`.
    fn option(&self, dot: usize) -> Option<usize> {
        let last = dot.checked_sub(1)?;
        if let Some(name) = self.word(last) {
            let alone = !self.is(last.checked_sub(1)?, &TokenKind::Dot);
            return (alone && self.names_scalar(name, last)).then_some(last);
        }
        let open = self.partner[last].filter(|_| self.is(last, &TokenKind::RParen))?;
        let callee = open.checked_sub(1)?;
        let name = self.word(callee)?;
        if !self.is(callee.checked_sub(1)?, &TokenKind::Dot) {
            return self.gives_scalar(name).then_some(callee);
        }
        // `v.pop()` and `m.get(key)` of a name.
        let owner = callee.checked_sub(2)?;
        let owner_name = self
            .word(owner)
            .filter(|_| !(owner > 0 && self.is(owner - 1, &TokenKind::Dot)))?;
        match name {
            "pop" => open + 1 == last,
            "get" => self.maps_scalar(owner_name, owner),
            _ => false,
        }
        .then_some(owner)
    }

    fn ok_or(&self, dot: usize) -> Option<Form> {
        if !self.is(dot, &TokenKind::Dot)
            || self.word(dot + 1) != Some("ok_or")
            || !self.is(dot + 2, &TokenKind::LParen)
        {
            return None;
        }
        let close = self.partner[dot + 2]?;
        let question = close + 1;
        if !self.is(question, &TokenKind::Question)
            || !self.is(question + 1, &TokenKind::Semicolon)
            || !self.plain_error(dot + 3, close)
        {
            return None;
        }
        let option = self.option(dot)?;
        let block = self.enclosing[option].filter(|block| self.is(*block, &TokenKind::LBrace))?;
        let start = self.start(block, option)?;
        if start == option || !self.is(option - 1, &TokenKind::Eq) {
            return None;
        }
        let binds = self.word(start) == Some("let")
            || (option - start <= 5
                && !(start..option).any(|index| {
                    matches!(
                        self.tokens[index].kind,
                        TokenKind::LParen | TokenKind::LBrace | TokenKind::LBracket
                    )
                }));
        let (function, _) = self.around(block)?;
        let open = (function.at..block + 1).find(|index| self.is(*index, &TokenKind::LParen))?;
        let result = self.partner[open]? + 2;
        (binds && self.word(result) == Some("Result")).then_some(Form {
            option,
            dot,
            question,
        })
    }
}

/// Whether every hole of an `f"…"` text is a name or a field.
fn holes_only_read(text: &str) -> bool {
    let text = text.replace("{{", "").replace("}}", "");
    text.split('{').skip(1).all(|part| {
        part.split_once('}').is_some_and(|(hole, _)| {
            hole.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | ':'))
        })
    })
}

pub(in crate::parser) fn normalize(tokens: Vec<Token>) -> Vec<Token> {
    if !(0..tokens.len()).any(|index| word(&tokens, index) == Some("ok_or"))
        || own_names(&tokens).contains(&true)
    {
        return tokens;
    }
    let forms: Vec<Form> = Source::new(&tokens)
        // A file may name a function `return` or `ok_or`.
        .filter(|source| (source.functions.iter()).all(|f| !matches!(f.name, "return" | "ok_or")))
        .map(|source| {
            (0..tokens.len())
                .filter_map(|index| source.ok_or(index))
                .collect()
        })
        .unwrap_or_default();
    if forms.is_empty() {
        return tokens;
    }
    let ident = |text: &str| TokenKind::Ident(text.to_owned());
    let value = fresh(&tokens, "value");
    let mut output = Vec::with_capacity(tokens.len() + forms.len() * 24);
    let mut at = 0;
    for form in forms {
        output.extend_from_slice(&tokens[at..form.option]);
        let span = tokens[form.option].span;
        output.push(Token {
            kind: ident("match"),
            span,
        });
        output.extend_from_slice(&tokens[form.option..form.dot]);
        let span = tokens[form.dot + 1].span;
        let put = |output: &mut Vec<Token>, kinds: Vec<TokenKind>| {
            output.extend(kinds.into_iter().map(|kind| Token { kind, span }));
        };
        put(
            &mut output,
            vec![
                TokenKind::LBrace,
                ident("Some"),
                TokenKind::LParen,
                value.clone(),
                TokenKind::RParen,
                TokenKind::FatArrow,
                value.clone(),
                TokenKind::Comma,
                ident("None"),
                TokenKind::FatArrow,
                TokenKind::LBrace,
                ident("return"),
                ident("Err"),
            ],
        );
        // `(error)` as it is written.
        output.extend_from_slice(&tokens[form.dot + 2..form.question]);
        put(
            &mut output,
            vec![
                TokenKind::Semicolon,
                TokenKind::RBrace,
                TokenKind::Comma,
                TokenKind::RBrace,
            ],
        );
        at = form.question + 1;
    }
    output.extend_from_slice(&tokens[at..]);
    debug_assert!(is(&output, output.len() - 1, &TokenKind::Eof));
    output
}
