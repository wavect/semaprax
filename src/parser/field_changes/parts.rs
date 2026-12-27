//! A part of a list, `v[a..b]`, `v[..n]` and `v[n..]`, and `v.remove(i)`
//! (`docs/LIST-SYNTAX-V1.md`, a part of a list), rewritten in the token stream
//! before parsing.
//!
//! ```text
//! let w = v[1..n];         let w = (1..n).map(|i| v[i]);
//! let x = v.remove(k);     let x: T = {
//!                              let v_at = (k) as usize;
//!                              let v_taken: T = v[v_at];
//!                              for i in v_at..v.len() - 1 { v[i] = v[i + 1]; }
//!                              v.pop();
//!                              v_taken
//!                          };
//! ```
//!
//! A part is a new list with copies, and each element is read as `v[i]` is, so
//! an end behind the last element fails there. `v.remove(i)` reads `v[i]` first
//! and fails as it does. A text has no parts by index, and a map has a `remove`
//! of its own: `remove` is read only where the source shows a list. Every
//! program that this rewrites was refused before.

use std::collections::BTreeSet;

use super::{argument, word, File};
use crate::ast::Span;
use crate::diagnostic::Diagnostic;
use crate::lexer::{self, Token, TokenKind};
use crate::parser::casts::scalar_word;
use crate::parser::list_chains::value_start;

/// The most names between a list and the value that shows its type.
const DEPTH: usize = 8;
/// Words in front of a `[` that opens a list or a pattern.
const NO_VALUES: [&str; 10] = [
    "let", "mut", "in", "match", "return", "if", "else", "while", "for", "as",
];
/// Methods of a text that give a list of texts.
const TEXTS: [&str; 3] = ["split", "lines", "split_whitespace"];

/// What a value is, as far as the source shows it.
enum Shown {
    Text,
    /// A list of numbers, characters or truth values.
    Scalars,
    /// A list of this type.
    List(Vec<Token>),
}

/// The tokens, and whether any was rewritten.
pub(in crate::parser) fn normalize(
    mut tokens: Vec<Token>,
    path: &str,
) -> Result<(Vec<Token>, bool), Diagnostic> {
    let mut changed = false;
    // From the end, so that what stands in an index is written first.
    let mut limit = tokens.len();
    while let Some(at) = (0..limit).rev().find(|at| sought(&tokens, *at)) {
        limit = at;
        if let Some(next) = rewritten(&tokens, at, path)? {
            tokens = next;
            changed = true;
        }
    }
    Ok((tokens, changed))
}

fn rewritten(tokens: &[Token], at: usize, path: &str) -> Result<Option<Vec<Token>>, Diagnostic> {
    let Some(file) = File::of(tokens) else {
        return Ok(None);
    };
    match file.word(at + 1) {
        Some("remove") => file.removed(at, path),
        _ => Ok(file.part(at)),
    }
}

/// Whether `[` with a range or `.remove(` may stand at `at`.
fn sought(tokens: &[Token], at: usize) -> bool {
    let is = |at: usize, kind: &TokenKind| super::is(tokens, at, kind);
    if is(at, &TokenKind::Dot) {
        return word(tokens, at + 1) == Some("remove") && is(at + 2, &TokenKind::LParen);
    }
    let value = at > 0
        && (matches!(tokens[at - 1].kind, TokenKind::RBracket | TokenKind::RParen)
            || word(tokens, at - 1).is_some_and(|word| !NO_VALUES.contains(&word)));
    if !is(at, &TokenKind::LBracket) || !value {
        return false;
    }
    let mut depth = 0usize;
    for (index, token) in tokens.iter().enumerate().skip(at) {
        match token.kind {
            TokenKind::LBracket | TokenKind::LParen | TokenKind::LBrace => depth += 1,
            TokenKind::RBracket | TokenKind::RParen | TokenKind::RBrace => {
                depth -= 1;
                if depth == 0 {
                    return false;
                }
            }
            TokenKind::Dot if depth == 1 && is(index + 1, &TokenKind::Dot) => return true,
            _ => {}
        }
    }
    false
}

/// The tokens of `template`, each at `span`, with the given tokens for the words
/// that name them.
fn code(template: &str, given: &[(&str, &[Token])], span: Span) -> Vec<Token> {
    let mut output = Vec::new();
    for mut token in lexer::lex(template, "").unwrap_or_default() {
        if token.kind == TokenKind::Eof {
            break;
        }
        let named = match &token.kind {
            TokenKind::Ident(word) => given.iter().find(|(name, _)| *name == word.as_str()),
            _ => None,
        };
        match named {
            Some((_, tokens)) => output.extend_from_slice(tokens),
            None => {
                token.span = span;
                output.push(token);
            }
        }
    }
    output
}

impl File<'_> {
    /// A name that the file does not have.
    fn unused(&self, base: &str) -> String {
        let words: BTreeSet<&str> = (0..self.tokens.len())
            .filter_map(|at| self.word(at))
            .collect();
        let mut name = base.to_owned();
        let mut number = 2usize;
        while words.contains(name.as_str()) {
            name = format!("{base}_{number}");
            number += 1;
        }
        name
    }

    /// What the value `start..end` is.
    fn shown(&self, start: usize, end: usize, depth: usize) -> Option<Shown> {
        let depth = depth.checked_sub(1)?;
        if matches!(self.tokens[start].kind, TokenKind::String(_)) && end == start + 1 {
            return Some(Shown::Text);
        }
        if let Some(ty) = self.typed(start, end, DEPTH) {
            if ty.len() == 1 && matches!(word(ty, 0), Some("string" | "str")) {
                return Some(Shown::Text);
            }
            let element = argument(ty, &["Vec"])?;
            let scalar = element.len() == 1 && word(element, 0).and_then(scalar_word).is_some();
            return Some(match scalar {
                true => Shown::Scalars,
                false => Shown::List(element.to_vec()),
            });
        }
        if end == start + 1 {
            let (from, to) = self.bound(start)?;
            return self.shown(from, to, depth);
        }
        // `[first, …]`
        if self.is(start, &TokenKind::LBracket) && self.next(start) == end {
            let mut stop = start + 1;
            while stop + 1 < end
                && !self.is(stop, &TokenKind::Comma)
                && !self.is(stop, &TokenKind::Semicolon)
            {
                stop = self.next(stop);
            }
            let named = |name: &str| {
                let kind = TokenKind::Ident(name.to_owned());
                let span = self.tokens[start].span;
                Some(Shown::List(vec![Token { kind, span }]))
            };
            // `-1` is a number as `1` is.
            let first = start + 1 + usize::from(self.is(start + 1, &TokenKind::Minus));
            return match &self.tokens[first].kind {
                TokenKind::Ident(word) if word == "true" || word == "false" => Some(Shown::Scalars),
                TokenKind::Int(_)
                | TokenKind::Usize(_)
                | TokenKind::Float(_)
                | TokenKind::Char(_)
                    if stop == first + 1 =>
                {
                    Some(Shown::Scalars)
                }
                TokenKind::String(_) if stop == first + 1 => named("string"),
                _ => {
                    let ty = self.value_type(first, stop, depth)?;
                    let scalar = ty.len() == 1 && word(ty, 0).and_then(scalar_word).is_some();
                    Some(match scalar {
                        true => Shown::Scalars,
                        false => Shown::List(ty.to_vec()),
                    })
                }
            };
        }
        // `v[a..b]` is a list as `v` is one.
        let last = self.layout.partner[end - 1]?;
        if self.is(last, &TokenKind::LBracket) && last > start && sought(self.tokens, last) {
            return self.shown(start, last, depth);
        }
        let method = last.checked_sub(1).and_then(|at| self.word(at));
        let texts = self.is(last, &TokenKind::LParen)
            && last > start + 2
            && self.is(last - 2, &TokenKind::Dot)
            && method.is_some_and(|method| TEXTS.contains(&method));
        texts.then(|| {
            Shown::List(vec![Token {
                kind: TokenKind::Ident("string".to_owned()),
                span: self.tokens[start].span,
            }])
        })
    }

    /// The value of the `let` without a type that binds the name at `at`.
    fn bound(&self, at: usize) -> Option<(usize, usize)> {
        let name = self.word(at)?;
        for found in (1..at).rev() {
            match self.word(found) {
                Some("fn") => return None,
                Some(word) if word == name => {}
                _ => continue,
            }
            if !matches!(self.word_before(found), Some("let" | "mut")) {
                continue;
            }
            let open = self.layout.enclosing[found]?;
            if self.layout.partner[open]? < at {
                continue;
            }
            return self
                .is(found + 1, &TokenKind::Eq)
                .then(|| Some((found + 2, self.semicolon(found)?)))
                .flatten();
        }
        None
    }

    /// The `:` of a type goes behind the name in `let name = value;`, where the
    /// value is `start..end` and the name has none yet.
    fn untyped(&self, start: usize, end: usize) -> bool {
        self.is(end, &TokenKind::Semicolon)
            && start > 3
            && self.is_before(start, &TokenKind::Eq)
            && matches!(self.word(start - 3), Some("let" | "mut"))
            && self.word(start - 2).is_some()
    }

    /// The tokens with `written` for `start..end`, and with `ty` for the name
    /// that a `let` gives the value.
    fn with(
        &self,
        (start, end): (usize, usize),
        ty: Option<&[Token]>,
        written: Vec<Token>,
    ) -> Vec<Token> {
        let mut output = Vec::with_capacity(self.tokens.len() + written.len() + 8);
        let typed = ty.filter(|_| self.untyped(start, end));
        let name = start - usize::from(typed.is_some());
        output.extend_from_slice(&self.tokens[..name]);
        if let Some(ty) = typed {
            let span = super::before(self.tokens[name].span);
            output.push(Token {
                kind: TokenKind::Colon,
                span,
            });
            output.extend(ty.iter().map(|token| Token {
                kind: token.kind.clone(),
                span,
            }));
        }
        output.extend_from_slice(&self.tokens[name..start]);
        output.extend(written);
        output.extend_from_slice(&self.tokens[end..]);
        output
    }

    /// `v[a..b]` whose `[` is at `open`.
    fn part(&self, open: usize) -> Option<Vec<Token>> {
        let close = self.layout.partner[open]?;
        let start = value_start(self.tokens, open).filter(|start| self.place(*start, open))?;
        let shown = self.shown(start, open, DEPTH);
        if matches!(shown, Some(Shown::Text)) {
            return None;
        }
        let mut dots = open + 1;
        while !(self.is(dots, &TokenKind::Dot) && self.is(dots + 1, &TokenKind::Dot)) {
            dots = self.next(dots);
            if dots >= close {
                return None;
            }
        }
        let span = self.tokens[open].span;
        let list = &self.tokens[start..open];
        let first = match dots == open + 1 {
            true => code("0", &[], span),
            false => self.tokens[open + 1..dots].to_vec(),
        };
        let last = match dots + 2 == close {
            true => code("LIST.len()", &[("LIST", list)], span),
            false => self.tokens[dots + 2..close].to_vec(),
        };
        let item = self.unused("i");
        let written = code(
            &format!("(FIRST..LAST).map(|{item}| LIST[{item}])"),
            &[
                ("FIRST", first.as_slice()),
                ("LAST", last.as_slice()),
                ("LIST", list),
            ],
            span,
        );
        // A row of a list is known by the type that its list spells.
        let ty = match shown {
            Some(Shown::List(element)) if word(&element, 0) != Some("string") => Some(code(
                "Vec<ELEMENT>",
                &[("ELEMENT", element.as_slice())],
                span,
            )),
            _ => None,
        };
        Some(self.with((start, close + 1), ty.as_deref(), written))
    }

    /// `v.remove(i)` whose `.` is at `dot`.
    fn removed(&self, dot: usize, path: &str) -> Result<Option<Vec<Token>>, Diagnostic> {
        let Some(close) = self.layout.partner[dot + 2] else {
            return Ok(None);
        };
        let start = value_start(self.tokens, dot).filter(|start| self.place(*start, dot));
        let Some(start) = start else {
            return Ok(None);
        };
        let element = match self.shown(start, dot, DEPTH) {
            Some(Shown::Scalars) => None,
            Some(Shown::List(element)) => Some(element),
            Some(Shown::Text) | None => return Ok(None),
        };
        let mut at = dot + 3;
        while at < close && !self.is(at, &TokenKind::Comma) {
            at = self.next(at);
        }
        if at < close || close == dot + 3 {
            return Ok(None);
        }
        let end = close + 1;
        let goes_on = [TokenKind::Dot, TokenKind::LBracket, TokenKind::Question]
            .iter()
            .any(|kind| self.is(end, kind))
            || self.word(end) == Some("as");
        if goes_on {
            let list = self.word_before(dot).unwrap_or("list");
            return Err(Diagnostic::error(
                "SPX-P106",
                "`remove` changes a list in the middle of a value",
                self.tokens[dot + 1].span,
            )
            .at_path(path)
            .with_help(format!(
                "give the element a name first: `let taken = {list}.remove(…);`"
            )));
        }
        let base = self.word_before(dot).unwrap_or("list");
        let position = self.unused(&format!("{base}_at"));
        let taken = self.unused(&format!("{base}_taken"));
        let item = self.unused("i");
        let span = self.tokens[dot + 1].span;
        let list = &self.tokens[start..dot];
        let index = &self.tokens[dot + 3..close];
        let ty = match element {
            Some(_) => ": ELEMENT",
            None => "",
        };
        let element = element.unwrap_or_default();
        let mut written = code(
            &format!(
                "{{ let {position} = (INDEX) as usize; let {taken}{ty} = LIST[{position}]; \
                 for {item} in {position}..LIST.len() - 1 {{ LIST[{item}] = LIST[{item} + 1]; }} \
                 LIST.pop(); {taken} }}"
            ),
            &[
                ("INDEX", index),
                ("LIST", list),
                ("ELEMENT", element.as_slice()),
            ],
            span,
        );
        if self.starts(start) && self.is(end, &TokenKind::Semicolon) {
            let name = self.unused(&format!("_{base}"));
            let mut statement = code(&format!("let {name} ="), &[], span);
            statement.append(&mut written);
            written = statement;
        }
        let ty = (!element.is_empty()).then_some(element.as_slice());
        Ok(Some(self.with((start, end), ty, written)))
    }
}
