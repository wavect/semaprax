//! `f(n)?` where the `Option` or the `Result` holds a record or a variant of
//! scalars, `Result<i64, BankError>`, rewritten in the token stream to the `let`
//! that `let_exit` reads:
//!
//! ```text
//! let left = withdraw(have)?;
//! let left = match withdraw(have) { Ok(value) => value, Err(error) => { return Err(error); }, };
//!
//! Ok(half(a)? + half(b)?)
//! let part_1 = match half(a) { … }; let part_2 = match half(b) { … }; Ok(part_1 + part_2)
//! ```
//!
//! Such a type is stored as a flat variant (`inferred::record_outcomes`), which
//! has no `?` of its own. The call moves in front of its statement only where
//! names, literals and open calls stand before it, so evaluation keeps its
//! order. Every other `?` keeps its tokens and its refusal.

use super::super::assertions::{is, word};
use super::super::casts::scalar_word;
use super::super::prelude_constructor::own_names;
use super::copy_try::{fresh, Function, Source};
use crate::lexer::{Token, TokenKind};

/// A function result whose payload and error are one word each.
struct Plain<'a> {
    error: Option<&'a str>,
    /// Whether one of them is a record or a variant.
    flat: bool,
}

/// One accepted `?`.
struct Form {
    /// The first token of its statement.
    start: usize,
    call: usize,
    question: usize,
    fails: bool,
    place: Place,
}

enum Place {
    /// `let v = f(n)?;` or `v += f(n)?;`.
    Bound,
    /// `f(n)?;`.
    Bare,
    /// Anywhere else in the statement, which reads this name.
    Part(TokenKind),
}

/// Words that start a statement whose parts are evaluated more than once, or
/// not at once.
const REPEATED: [&str; 3] = ["while", "loop", "else"];

impl<'a> Source<'a> {
    /// Whether `name` is a record or a variant of this file with scalars only.
    fn flat_type(&self, name: &str) -> bool {
        let Some(at) = (1..self.tokens.len()).find(|index| {
            self.word(*index) == Some(name)
                && matches!(self.word(index - 1), Some("record" | "variant"))
        }) else {
            return false;
        };
        let Some(close) = self
            .is(at + 1, &TokenKind::LBrace)
            .then(|| self.partner[at + 1])
            .flatten()
        else {
            return false;
        };
        (at + 1..close)
            .filter(|index| self.is(*index, &TokenKind::Colon))
            .all(|colon| {
                self.word(colon + 1)
                    .is_some_and(|word| scalar_word(word).is_some())
                    && matches!(
                        self.tokens[colon + 2].kind,
                        TokenKind::Comma | TokenKind::RBrace
                    )
            })
    }

    /// The result of `function` when each part is one word that names a scalar
    /// or such a type.
    fn plain(&self, function: &Function<'a>) -> Option<Plain<'a>> {
        let open =
            (function.at..self.tokens.len()).find(|index| self.is(*index, &TokenKind::LParen))?;
        let owner = self.partner[open]? + 2;
        if !self.is(owner - 1, &TokenKind::Arrow) || !self.is(owner + 1, &TokenKind::Lt) {
            return None;
        }
        let payload = self.word(owner + 2)?;
        let (error, end) = match self.word(owner)? {
            "Option" => (None, owner + 3),
            "Result" if self.is(owner + 3, &TokenKind::Comma) => {
                (Some(self.word(owner + 4)?), owner + 5)
            }
            _ => return None,
        };
        if !self.is(end, &TokenKind::Gt) {
            return None;
        }
        let mut flat = false;
        for name in std::iter::once(payload).chain(error) {
            if scalar_word(name).is_none() {
                if !self.flat_type(name) {
                    return None;
                }
                flat = true;
            }
        }
        Some(Plain { error, flat })
    }

    /// Whether the tokens of a statement before `call` only read, `earlier`
    /// being the calls that move in front of it as well.
    fn only_read(&self, start: usize, call: usize, earlier: &[Form]) -> bool {
        let mut index = start;
        while index < call {
            if let Some(form) = earlier.iter().find(|form| form.call == index) {
                index = form.question + 1;
                continue;
            }
            let last = index + 1 == call;
            let reads = match &self.tokens[index].kind {
                TokenKind::Ident(word) => !REPEATED.contains(&word.as_str()),
                TokenKind::Int(_)
                | TokenKind::Int32(_)
                | TokenKind::Uint32(_)
                | TokenKind::Float(_)
                | TokenKind::Char(_)
                | TokenKind::Uint8(_)
                | TokenKind::Usize(_)
                | TokenKind::String(_)
                | TokenKind::LParen
                | TokenKind::Comma
                | TokenKind::Colon
                | TokenKind::ColonColon
                | TokenKind::Dot
                | TokenKind::Eq => true,
                // `total += f(n)? * 2`, or the operator that takes this value.
                TokenKind::Plus | TokenKind::Minus | TokenKind::Star => {
                    last || self.is(index + 1, &TokenKind::Eq)
                }
                TokenKind::Slash
                | TokenKind::Percent
                | TokenKind::Lt
                | TokenKind::Le
                | TokenKind::Gt
                | TokenKind::Ge
                | TokenKind::EqEq
                | TokenKind::BangEq
                | TokenKind::Bang => last,
                _ => false,
            };
            if !reads {
                return false;
            }
            index += 1;
        }
        true
    }

    fn flat_form(&self, question: usize, earlier: &[Form]) -> Option<Form> {
        if !self.is(question, &TokenKind::Question)
            || !self.is(question.checked_sub(1)?, &TokenKind::RParen)
        {
            return None;
        }
        let open = self.partner[question - 1]?;
        let call = open.checked_sub(1)?;
        let name = self.word(call)?;
        if call
            .checked_sub(1)
            .is_some_and(|before| matches!(self.tokens[before].kind, TokenKind::Dot | TokenKind::ColonColon))
            // `0..f(n)?`
            && !(call > 1 && self.is(call - 2, &TokenKind::Dot))
        {
            return None;
        }
        let mut callees = self.functions.iter().filter(|other| other.name == name);
        let callee = self.plain(callees.next()?)?;
        if callees.next().is_some() {
            return None;
        }
        // Another `?` in the arguments moves first, or keeps this one.
        let asked = (open..question)
            .filter(|index| self.is(*index, &TokenKind::Question))
            .count();
        if asked
            != earlier
                .iter()
                .filter(|form| form.question > open && form.question < question)
                .count()
        {
            return None;
        }
        let mut inside = call;
        let block = loop {
            let around = self.enclosing[inside]?;
            match self.tokens[around].kind {
                TokenKind::LParen => inside = around,
                TokenKind::LBrace => break around,
                _ => return None,
            }
        };
        let start = self.start(block, inside)?;
        let (function, _) = self.around(block)?;
        let around = self.plain(function)?;
        if around.error != callee.error || !(around.flat || callee.flat) {
            return None;
        }
        let ends = self.is(question + 1, &TokenKind::Semicolon);
        let place = if ends && start == call {
            Place::Bare
        } else if ends && inside == call && self.is(call - 1, &TokenKind::Eq) {
            Place::Bound
        } else {
            Place::Part(TokenKind::Eof)
        };
        let named = matches!(place, Place::Bound) && self.word(start) == Some("let");
        (named || self.only_read(start, call, earlier)).then_some(Form {
            start,
            call,
            question,
            fails: callee.error.is_some(),
            place,
        })
    }
}

struct Writer<'a> {
    tokens: &'a [Token],
    forms: Vec<Form>,
    value: TokenKind,
    error: TokenKind,
    output: Vec<Token>,
}

impl Writer<'_> {
    fn put(&mut self, at: usize, kinds: impl IntoIterator<Item = TokenKind>) {
        let span = self.tokens[at].span;
        self.output
            .extend(kinds.into_iter().map(|kind| Token { kind, span }));
    }

    /// `from..until`, with a name for each call that moved.
    fn copy(&mut self, from: usize, until: usize) {
        let mut index = from;
        while index < until {
            // The outermost call that starts here is the last one found.
            let form = self
                .forms
                .iter()
                .rposition(|form| form.call == index && form.question < until);
            let Some(form) = form else {
                self.output.push(self.tokens[index].clone());
                index += 1;
                continue;
            };
            match &self.forms[form].place {
                Place::Part(name) => {
                    let name = name.clone();
                    self.put(index, [name]);
                }
                _ => self.choice(form),
            }
            index = self.forms[form].question + 1;
        }
    }

    /// `match f(n) { Ok(value) => value, Err(error) => { return Err(error); }, }`
    fn choice(&mut self, form: usize) {
        let Form {
            call,
            question,
            fails,
            ..
        } = self.forms[form];
        let ident = |text: &str| TokenKind::Ident(text.to_owned());
        let case = |name: &str, payload: &TokenKind| {
            [
                ident(name),
                TokenKind::LParen,
                payload.clone(),
                TokenKind::RParen,
            ]
        };
        self.put(call, [ident("match")]);
        // The call itself is no form in its own arguments.
        self.output.push(self.tokens[call].clone());
        self.copy(call + 1, question);
        let (value, error) = (self.value.clone(), self.error.clone());
        self.put(question, [TokenKind::LBrace]);
        self.put(question, case(if fails { "Ok" } else { "Some" }, &value));
        self.put(question, [TokenKind::FatArrow, value, TokenKind::Comma]);
        let failed = if fails {
            case("Err", &error).to_vec()
        } else {
            vec![ident("None")]
        };
        self.put(question, failed.clone());
        self.put(
            question,
            [TokenKind::FatArrow, TokenKind::LBrace, ident("return")],
        );
        self.put(question, failed);
        self.put(
            question,
            [
                TokenKind::Semicolon,
                TokenKind::RBrace,
                TokenKind::Comma,
                TokenKind::RBrace,
            ],
        );
    }
}

pub(in crate::parser) fn normalize(tokens: Vec<Token>) -> Vec<Token> {
    let candidate = (0..tokens.len()).any(|index| is(&tokens, index, &TokenKind::Question))
        && (0..tokens.len())
            .any(|index| matches!(word(&tokens, index), Some("record" | "variant")));
    if !candidate || own_names(&tokens).contains(&true) {
        return tokens;
    }
    let mut forms: Vec<Form> = Vec::new();
    // A file may name a function `return`.
    let source =
        Source::new(&tokens).filter(|source| source.functions.iter().all(|f| f.name != "return"));
    if let Some(source) = source {
        for index in 0..tokens.len() {
            if let Some(mut form) = source.flat_form(index, &forms) {
                if let Place::Part(name) = &mut form.place {
                    *name = fresh(&tokens, &format!("part_{}", forms.len() + 1));
                }
                forms.push(form);
            }
        }
    }
    if forms.is_empty() {
        return tokens;
    }
    let mut starts: Vec<usize> = forms.iter().map(|form| form.start).collect();
    starts.sort_unstable();
    starts.dedup();
    let mut writer = Writer {
        value: fresh(&tokens, "value"),
        error: fresh(&tokens, "error"),
        output: Vec::with_capacity(tokens.len() + forms.len() * 32),
        tokens: &tokens,
        forms,
    };
    let ident = |text: &str| TokenKind::Ident(text.to_owned());
    let mut from = 0;
    for start in starts {
        writer.copy(from, start);
        for form in 0..writer.forms.len() {
            if writer.forms[form].start != start {
                continue;
            }
            match writer.forms[form].place.name() {
                Some(name) => {
                    writer.put(start, [ident("let"), name, TokenKind::Eq]);
                    writer.choice(form);
                    writer.put(start, [TokenKind::Semicolon]);
                }
                None if writer.forms[form].call == start => {
                    writer.put(start, [ident("let"), ident("_"), TokenKind::Eq]);
                }
                None => {}
            }
        }
        from = start;
    }
    writer.copy(from, tokens.len());
    writer.output
}

impl Place {
    fn name(&self) -> Option<TokenKind> {
        match self {
            Self::Part(name) => Some(name.clone()),
            _ => None,
        }
    }
}
