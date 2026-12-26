//! `let v = match c { … => { return 5; }, … };` and the same with `if`,
//! rewritten in the token stream before parsing.
//!
//! ```text
//! let v = match f(c) { Some(n) => n, None => { return 5; }, };
//! v + 1
//!
//! match f(c) { Some(v) => { v + 1 }, None => { return 5; }, }
//! ```
//!
//! An assignment `v = match c { … };`, `v += …;` or `p.v = …;` is the same with
//! the assignment in the arm that goes on.
//!
//! Exactly one arm goes on with a value; every other arm is a block that ends in
//! `return`, `break` or `continue`. The code after the `let` moves into the arm
//! that goes on, once, so the exits stand where the grammar takes them. Any other
//! form keeps its tokens, and with them the refusal the parser gives.
//!
//! The arm's own names would now reach the moved code. A name used there is
//! replaced by a name the file does not hold, so nothing is captured. An arm that
//! yields its only name binds the name of the `let` instead.

use std::collections::{BTreeMap, BTreeSet};

use super::assertions::{is, type_arguments, word};
use super::lookahead::{generic_closes, GenericClose};
use crate::ast::Span;
use crate::lexer::{Token, TokenKind};

const EXITS: [&str; 3] = ["return", "break", "continue"];
/// Words that stand in a pattern without binding a value.
const PATTERN_WORDS: [&str; 5] = ["_", "own", "borrow", "true", "false"];
const STATEMENTS: [&str; 5] = ["let", "while", "for", "if", "match"];
/// Each rewrite nests the rest of its block by two delimiters.
const MAX_CHAIN: usize = super::depth::MAX_SOURCE_NESTING / 2 - 4;

/// The tokens, and whether any left its source order.
pub(super) fn normalize(tokens: Vec<Token>) -> (Vec<Token>, bool) {
    let candidate = (1..tokens.len()).any(|index| {
        is(&tokens, index - 1, &TokenKind::Eq)
            && matches!(word(&tokens, index), Some("match" | "if"))
    });
    let exit = |index: usize| word(&tokens, index).is_some_and(|word| EXITS.contains(&word));
    if !candidate || !(0..tokens.len()).any(exit) {
        return (tokens, false);
    }
    let Some(layout) = Layout::new(&tokens) else {
        return (tokens, false);
    };
    let (output, moved) = {
        let mut rewrite = Rewrite {
            closes: generic_closes(&tokens),
            names: (0..tokens.len())
                .filter_map(|index| word(&tokens, index))
                .collect(),
            fresh: BTreeSet::new(),
            renamed: BTreeMap::new(),
            output: Vec::with_capacity(tokens.len() + 64),
            tokens: &tokens,
            layout,
            moved: false,
            deep: false,
        };
        rewrite.copy(0, tokens.len(), 0);
        (rewrite.output, rewrite.moved)
    };
    if moved {
        (output, true)
    } else {
        (tokens, false)
    }
}

/// Which delimiter each delimiter matches, and which one encloses each token.
pub(super) struct Layout {
    pub(super) partner: Vec<Option<usize>>,
    pub(super) enclosing: Vec<Option<usize>>,
}

impl Layout {
    /// `None` for unpaired or too deep delimiters, which the parser refuses, and
    /// for a file with an ordinary name that is spelled like an exit.
    pub(super) fn new(tokens: &[Token]) -> Option<Self> {
        let mut partner = vec![None; tokens.len()];
        let mut enclosing = vec![None; tokens.len()];
        let mut open: Vec<usize> = Vec::new();
        for (index, token) in tokens.iter().enumerate() {
            match &token.kind {
                TokenKind::LParen | TokenKind::LBrace | TokenKind::LBracket => {
                    enclosing[index] = open.last().copied();
                    open.push(index);
                    if open.len() > super::depth::MAX_SOURCE_NESTING {
                        return None;
                    }
                }
                TokenKind::RParen | TokenKind::RBrace | TokenKind::RBracket => {
                    let start = open.pop()?;
                    let paired = matches!(
                        (&tokens[start].kind, &token.kind),
                        (TokenKind::LParen, TokenKind::RParen)
                            | (TokenKind::LBrace, TokenKind::RBrace)
                            | (TokenKind::LBracket, TokenKind::RBracket)
                    );
                    if !paired {
                        return None;
                    }
                    partner[start] = Some(index);
                    partner[index] = Some(start);
                    enclosing[index] = open.last().copied();
                }
                kind => {
                    if matches!(kind, TokenKind::Ident(name) if EXITS.contains(&name.as_str())) {
                        let before = index.checked_sub(1).and_then(|before| word(tokens, before));
                        if matches!(before, Some("fn" | "let" | "mut" | "as"))
                            || is(tokens, index + 1, &TokenKind::Colon)
                        {
                            return None;
                        }
                    }
                    enclosing[index] = open.last().copied();
                }
            }
        }
        open.is_empty().then_some(Self { partner, enclosing })
    }
}

/// One arm: its pattern with an optional guard, and its value or block.
struct Arm {
    pattern: Option<(usize, usize)>,
    start: usize,
    end: usize,
    block: bool,
}

/// One accepted `let`.
struct Plan {
    /// `match` or `if`.
    choice: usize,
    /// The `;` that ends the `let`.
    end: usize,
    /// The `}` of the block around the `let`.
    close: usize,
    /// The arm that goes on, with its braces.
    arm: (usize, usize),
    /// Its value without braces around a single expression.
    value: (usize, usize),
    /// Whether the pattern binds the name of the `let` itself.
    binds: bool,
    renamed: Vec<(usize, Rename)>,
}

struct Rename {
    name: String,
    /// `{ value }` in a pattern, which becomes `{ value: name }`.
    shorthand: bool,
}

struct Rewrite<'a> {
    tokens: &'a [Token],
    layout: Layout,
    closes: Vec<GenericClose>,
    names: BTreeSet<&'a str>,
    fresh: BTreeSet<String>,
    renamed: BTreeMap<usize, Rename>,
    output: Vec<Token>,
    moved: bool,
    /// Whether a chain went beyond the bound.
    deep: bool,
}

impl Rewrite<'_> {
    fn is(&self, index: usize, kind: &TokenKind) -> bool {
        is(self.tokens, index, kind)
    }

    fn word(&self, index: usize) -> Option<&str> {
        word(self.tokens, index)
    }

    fn before(&self, index: usize, kinds: &[TokenKind]) -> bool {
        index
            .checked_sub(1)
            .is_some_and(|before| kinds.contains(&self.tokens[before].kind))
    }

    /// The token after `index`, past the whole group that `index` opens.
    fn next(&self, index: usize) -> usize {
        match self.tokens[index].kind {
            TokenKind::LParen | TokenKind::LBrace | TokenKind::LBracket => {
                self.layout.partner[index].map_or(index + 1, |close| close + 1)
            }
            _ => index + 1,
        }
    }

    /// Copy `start..end`, moving the rest of a block into the arm that goes on.
    /// The block of a chain beyond the bound keeps its form as a whole: `check`
    /// refuses it, and `fmt` must not write a nesting the parser refuses.
    fn copy(&mut self, start: usize, end: usize, depth: usize) {
        let mut index = start;
        while index < end && !self.deep {
            let plan = self.word(index).is_some().then(|| self.plan(index));
            let plan = plan.flatten();
            let Some(plan) = plan else {
                self.copy_token(index);
                index += 1;
                continue;
            };
            if depth == MAX_CHAIN {
                self.deep = true;
                return;
            }
            let (moved, length) = (self.moved, self.output.len());
            self.moved = true;
            let Plan {
                choice,
                end: semicolon,
                close,
                arm,
                value,
                binds,
                renamed,
            } = plan;
            self.renamed.extend(renamed);
            let head = before(self.tokens[arm.0].span);
            let tail = before(self.tokens[close].span);
            self.copy(choice, arm.0, depth + 1);
            self.push(TokenKind::LBrace, head);
            if !binds {
                self.output
                    .extend(self.tokens[index..choice].iter().cloned());
                self.copy(value.0, value.1, depth + 1);
                self.push(TokenKind::Semicolon, self.tokens[semicolon].span);
            }
            self.copy(semicolon + 1, close, depth + 1);
            self.push(TokenKind::RBrace, tail);
            if arm.1 < semicolon {
                // The choice now reaches the end of the block, and so do the
                // comments of the moved code.
                self.copy(arm.1, semicolon - 1, depth + 1);
                self.push(TokenKind::RBrace, tail);
            }
            if self.deep && depth == 0 {
                self.deep = false;
                self.moved = moved;
                self.output.truncate(length);
                self.renamed.clear();
                (index..close).for_each(|token| self.copy_token(token));
            }
            index = close;
        }
    }

    fn push(&mut self, kind: TokenKind, span: Span) {
        self.output.push(Token { kind, span });
    }

    fn copy_token(&mut self, index: usize) {
        let token = &self.tokens[index];
        let Some(rename) = self.renamed.get(&index) else {
            self.output.push(token.clone());
            return;
        };
        let name = Token {
            kind: TokenKind::Ident(rename.name.clone()),
            span: token.span,
        };
        if rename.shorthand {
            self.output.push(token.clone());
            self.output.push(Token {
                kind: TokenKind::Colon,
                span: token.span,
            });
        }
        self.output.push(name);
    }

    fn plan(&mut self, index: usize) -> Option<Plan> {
        let statement = [TokenKind::LBrace, TokenKind::Semicolon, TokenKind::RBrace];
        if !self.before(index, &statement) {
            return None;
        }
        let open = self.layout.enclosing[index]?;
        let close = self.layout.partner[open].filter(|_| self.is(open, &TokenKind::LBrace))?;
        let (name, choice, plain) = if self.word(index) == Some("let") {
            let mutable = self.word(index + 1) == Some("mut");
            let name = index + 1 + usize::from(mutable);
            self.word(name)?;
            let mut equals = name + 1;
            if self.is(equals, &TokenKind::Colon) {
                while !self.is(equals, &TokenKind::Eq) {
                    if equals >= close || self.is(equals, &TokenKind::Semicolon) {
                        return None;
                    }
                    equals = self.next(equals);
                }
            }
            if !self.is(equals, &TokenKind::Eq) {
                return None;
            }
            (name, equals + 1, !mutable && equals == name + 1)
        } else {
            (index, self.assigned(index)?, false)
        };
        let (arms, end) = match self.word(choice) {
            Some("match") => self.match_arms(choice)?,
            Some("if") => self.if_arms(choice)?,
            _ => return None,
        };
        if arms.len() < 2 || !self.is(end, &TokenKind::Semicolon) {
            return None;
        }
        let mut going_on = arms
            .iter()
            .filter(|arm| !(arm.block && self.leaves(arm.start, arm.end - 1)));
        let arm = going_on.next()?;
        if going_on.next().is_some() {
            return None;
        }
        let value = if arm.block && self.single_value(arm.start, arm.end - 1) {
            (arm.start + 1, arm.end - 1)
        } else {
            (arm.start, arm.end)
        };
        let (binds, renamed) = match arm.pattern {
            Some(pattern) => self.names(pattern, value, name, plain, (end, close))?,
            None => (false, Vec::new()),
        };
        Some(Plan {
            choice,
            end,
            close,
            arm: (arm.start, arm.end),
            value,
            binds,
            renamed,
        })
    }

    /// The value of the assignment that starts at `index`: `v =`, `v +=` or
    /// `p.v =`.
    fn assigned(&self, index: usize) -> Option<usize> {
        const OPERATORS: [TokenKind; 5] = [
            TokenKind::Plus,
            TokenKind::Minus,
            TokenKind::Star,
            TokenKind::Slash,
            TokenKind::Percent,
        ];
        let mut at = index + 1;
        if self.is(at, &TokenKind::Dot) {
            self.word(at + 1)?;
            at += 2;
        }
        if OPERATORS.iter().any(|kind| self.is(at, kind)) {
            at += 1;
        }
        self.is(at, &TokenKind::Eq).then_some(at + 1)
    }

    /// The `{` of the block after a condition or a matched value.
    fn block(&self, mut index: usize) -> Option<usize> {
        while index < self.tokens.len() {
            match self.tokens[index].kind {
                TokenKind::LBrace => {
                    let after = self.layout.partner[index]? + 1;
                    // The fields of a record or case inside the value.
                    let value = [
                        TokenKind::LBrace,
                        TokenKind::Dot,
                        TokenKind::Question,
                        TokenKind::EqEq,
                        TokenKind::BangEq,
                        TokenKind::AndAnd,
                        TokenKind::OrOr,
                    ];
                    if !value.iter().any(|kind| self.is(after, kind)) {
                        return Some(index);
                    }
                    index = after;
                }
                TokenKind::RParen
                | TokenKind::RBrace
                | TokenKind::RBracket
                | TokenKind::Semicolon => return None,
                _ => index = self.next(index),
            }
        }
        None
    }

    /// The arms of an `if` with a final `else`, and the token after it.
    fn if_arms(&self, mut index: usize) -> Option<(Vec<Arm>, usize)> {
        let mut arms = Vec::new();
        loop {
            let mut condition = index + 1;
            let mut pattern = None;
            if self.word(condition) == Some("let") {
                let start = condition + 1;
                condition = start;
                while !self.is(condition, &TokenKind::Eq) {
                    if condition >= self.tokens.len() || self.is(condition, &TokenKind::Semicolon) {
                        return None;
                    }
                    condition = self.next(condition);
                }
                pattern = Some((start, condition));
                condition += 1;
            }
            let start = self.block(condition)?;
            let end = self.next(start);
            arms.push(Arm {
                pattern,
                start,
                end,
                block: true,
            });
            if self.word(end) != Some("else") {
                return None;
            }
            if self.word(end + 1) == Some("if") {
                index = end + 1;
                continue;
            }
            if !self.is(end + 1, &TokenKind::LBrace) {
                return None;
            }
            let start = end + 1;
            let end = self.next(start);
            arms.push(Arm {
                pattern: None,
                start,
                end,
                block: true,
            });
            return Some((arms, end));
        }
    }

    /// The arms of a `match`, and the token after it.
    fn match_arms(&self, index: usize) -> Option<(Vec<Arm>, usize)> {
        let open = self.block(index + 1)?;
        let close = self.layout.partner[open]?;
        let mut arms = Vec::new();
        let mut at = open + 1;
        while at < close {
            let pattern = at;
            while !self.is(at, &TokenKind::FatArrow) {
                at = self.next(at);
                if at >= close {
                    return None;
                }
            }
            let arrow = at;
            let start = arrow + 1;
            let mut block = false;
            if self.is(start, &TokenKind::LBrace) {
                at = self.next(start);
                block = at == close || self.is(at, &TokenKind::Comma);
            }
            if !block {
                at = start;
                let mut angles = 0usize;
                while at < close && !(angles == 0 && self.is(at, &TokenKind::Comma)) {
                    if self.is(at, &TokenKind::Lt) && type_arguments(self.tokens, &self.closes, at)
                    {
                        angles += 1;
                    } else if self.is(at, &TokenKind::Gt) {
                        angles = angles.saturating_sub(1);
                    }
                    at = self.next(at);
                }
            }
            if at == start {
                return None;
            }
            arms.push(Arm {
                pattern: Some((pattern, arrow)),
                start,
                end: at,
                block,
            });
            at += 1;
        }
        Some((arms, close + 1))
    }

    /// Whether the last statement of the block `open..=close` leaves it.
    fn leaves(&self, open: usize, close: usize) -> bool {
        let mut leaves = false;
        let mut index = open + 1;
        while index < close {
            let starts = [TokenKind::LBrace, TokenKind::Semicolon, TokenKind::RBrace];
            if self.word(index).is_some_and(|word| EXITS.contains(&word))
                && self.before(index, &starts)
            {
                leaves = true;
            } else if self.is(index, &TokenKind::Semicolon) && index + 1 != close {
                leaves = false;
            }
            index = self.next(index);
        }
        leaves
    }

    /// Whether the block `open..=close` is one expression without statements.
    fn single_value(&self, open: usize, close: usize) -> bool {
        if self
            .word(open + 1)
            .is_some_and(|word| STATEMENTS.contains(&word))
        {
            return false;
        }
        let mut index = open + 1;
        while index < close {
            if self.is(index, &TokenKind::Semicolon) {
                return false;
            }
            index = self.next(index);
        }
        close > open + 1
    }

    /// The names a pattern binds, each with whether it is a field shorthand.
    fn bindings(&self, (start, end): (usize, usize)) -> Vec<(usize, bool)> {
        let mut found = Vec::new();
        for index in start..end {
            let Some(name) = self.word(index) else {
                continue;
            };
            let inside = self.layout.enclosing[index].filter(|open| *open >= start);
            if name == "if" && inside.is_none() {
                break;
            }
            let labels = [
                TokenKind::ColonColon,
                TokenKind::LParen,
                TokenKind::LBrace,
                TokenKind::Colon,
            ];
            if PATTERN_WORDS.contains(&name)
                || name.starts_with(|first: char| first.is_uppercase())
                || self.before(index, &[TokenKind::ColonColon])
                || labels.iter().any(|kind| self.is(index + 1, kind))
            {
                continue;
            }
            let shorthand = inside.is_some_and(|open| self.is(open, &TokenKind::LBrace))
                && self.before(index, &[TokenKind::LBrace, TokenKind::Comma]);
            found.push((index, shorthand));
        }
        found
    }

    /// Whether the pattern binds the name of the `let`, and the names it must
    /// give up to the code in `rest`. `None` keeps the source as it is.
    #[allow(clippy::type_complexity)]
    fn names(
        &mut self,
        pattern: (usize, usize),
        value: (usize, usize),
        name: usize,
        plain: bool,
        rest: (usize, usize),
    ) -> Option<(bool, Vec<(usize, Rename)>)> {
        let bindings = self.bindings(pattern);
        let target = self.word(name)?.to_owned();
        let yielded = (plain && value.1 == value.0 + 1 && target != "_")
            .then(|| self.word(value.0))
            .flatten()
            .map(str::to_owned);
        let alternatives = (pattern.0..pattern.1).any(|index| self.is(index, &TokenKind::Pipe));
        let binds = !alternatives
            && yielded.as_deref().is_some_and(|yielded| {
                let same = |(index, _): &&(usize, bool)| self.word(*index) == Some(yielded);
                bindings.iter().filter(same).count() == 1
            });
        let mut used = (rest.0..rest.1)
            .filter_map(|index| self.word(index))
            .map(str::to_owned)
            .collect::<BTreeSet<_>>();
        used.insert(target.clone());
        let mut names = BTreeMap::new();
        let mut renamed = Vec::new();
        for (index, shorthand) in bindings {
            let old = self.word(index)?.to_owned();
            let new = if binds && yielded.as_ref() == Some(&old) {
                target.clone()
            } else if used.contains(&old) {
                match names.get(&old) {
                    Some(new) => String::clone(new),
                    None => self.fresh_name(&old),
                }
            } else {
                continue;
            };
            names.insert(old.clone(), new.clone());
            if new != old {
                let rename = Rename {
                    name: new,
                    shorthand,
                };
                renamed.push((index, rename));
            }
        }
        names.retain(|old, new| old != new);
        if names.is_empty() {
            return Some((binds, renamed));
        }
        let guard = (pattern.0..pattern.1)
            .find(|index| {
                self.word(*index) == Some("if")
                    && self.layout.enclosing[*index].is_none_or(|open| open < pattern.0)
            })
            .unwrap_or(pattern.1);
        for index in (guard..pattern.1).chain(value.0..value.1) {
            // `captured` has already turned recognized named fields into
            // explicit operands. Rename those tokens below. Leave a possible
            // hidden reference in an unrecognized template untouched.
            if matches!(&self.tokens[index].kind, TokenKind::String(text)
                if text.contains('{') && !super::format_fields::positional_only(text))
            {
                return None;
            }
            let Some(new) = self.word(index).and_then(|word| names.get(word)) else {
                continue;
            };
            // What keeps its name must be no use of the binding: one that is
            // missed would read an outer value of the same name.
            let labels = [TokenKind::ColonColon, TokenKind::LParen];
            if super::list_chains::field(self.tokens, index)
                || self.before(index, &[TokenKind::ColonColon])
                || labels.iter().any(|kind| self.is(index + 1, kind))
            {
                continue;
            }
            if self.is(index + 1, &TokenKind::Colon) {
                if self.label(index) {
                    continue;
                }
                return None;
            }
            // `{ value }` may be a block or a record that names a field.
            let listed = self.before(index, &[TokenKind::LBrace, TokenKind::Comma])
                && [TokenKind::Comma, TokenKind::RBrace]
                    .iter()
                    .any(|kind| self.is(index + 1, kind));
            let record = self.layout.enclosing[index]
                .filter(|open| *open >= pattern.0 && self.is(*open, &TokenKind::LBrace))
                .and_then(|open| open.checked_sub(1))
                .is_some_and(|before| {
                    self.is(before, &TokenKind::Gt)
                        || self.word(before).is_some_and(|word| word != "else")
                });
            if listed && record {
                return None;
            }
            let rename = Rename {
                name: new.clone(),
                shorthand: false,
            };
            renamed.push((index, rename));
        }
        Some((binds, renamed))
    }

    /// Whether the word at `index` names a field of a value, `Point { x: 1 }`.
    fn label(&self, index: usize) -> bool {
        let before = self.layout.enclosing[index]
            .filter(|open| self.is(*open, &TokenKind::LBrace))
            .and_then(|open| open.checked_sub(1));
        self.before(index, &[TokenKind::LBrace, TokenKind::Comma])
            && before.is_some_and(|before| {
                self.is(before, &TokenKind::Gt)
                    || self.word(before).is_some_and(|word| {
                        word == "with" || word.starts_with(|first: char| first.is_uppercase())
                    })
            })
    }

    fn fresh_name(&mut self, name: &str) -> String {
        let mut number = 1usize;
        loop {
            let fresh = format!("{name}_{number}");
            if !self.names.contains(fresh.as_str()) && self.fresh.insert(fresh.clone()) {
                return fresh;
            }
            number += 1;
        }
    }
}

/// The empty span in front of `span`.
pub(super) fn before(span: Span) -> Span {
    Span {
        end: span.start,
        ..span
    }
}
