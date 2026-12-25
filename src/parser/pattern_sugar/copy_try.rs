//! `let v = f(n)?;` in a loop or in a statement `if`, in a function whose
//! result owns data, rewritten in the token stream to the `let` that
//! `let_exit` reads:
//!
//! ```text
//! let v = f(n)?;
//! let v = match f(n) { Ok(value) => value, Err(error) => { return Err(error); }, };
//! ```
//!
//! The same for `v = f(n)?;`, `v += f(n)?;` and `f(n)?;`, and for an `Option`.
//! The `?` takes a scalar out of a function of this file that has the error of
//! the function around it. Where the block ends the function instead, the parser
//! rewrites the `?` with fewer conditions (`owned_arms::copy_try`). Every other
//! form keeps its tokens and its refusal.

use super::super::assertions::{is, word};
use super::super::casts::scalar_word;
use super::super::prelude_constructor::own_names;
use crate::lexer::{Token, TokenKind};

/// The result of a function, `None` where it is no `Option` or `Result`.
pub(super) struct Outcome<'a> {
    /// The first word of the payload type.
    payload: &'a str,
    pub(super) scalar: bool,
    pub(super) error: Option<&'a str>,
}

pub(super) struct Function<'a> {
    pub(super) name: &'a str,
    pub(super) at: usize,
    pub(super) outcome: Option<Outcome<'a>>,
}

/// One accepted `?`: the first token of the call, and the `?`.
struct Form {
    call: usize,
    question: usize,
    /// Whether the call is the whole statement.
    bare: bool,
    fails: bool,
}

pub(super) struct Source<'a> {
    pub(super) tokens: &'a [Token],
    pub(super) partner: Vec<Option<usize>>,
    pub(super) enclosing: Vec<Option<usize>>,
    pub(super) functions: Vec<Function<'a>>,
}

impl<'a> Source<'a> {
    pub(super) fn new(tokens: &'a [Token]) -> Option<Self> {
        let mut partner = vec![None; tokens.len()];
        let mut enclosing = vec![None; tokens.len()];
        let mut open: Vec<usize> = Vec::new();
        for (index, token) in tokens.iter().enumerate() {
            match token.kind {
                TokenKind::LParen | TokenKind::LBrace | TokenKind::LBracket => {
                    enclosing[index] = open.last().copied();
                    open.push(index);
                }
                TokenKind::RParen | TokenKind::RBrace | TokenKind::RBracket => {
                    let start = open.pop()?;
                    partner[start] = Some(index);
                    partner[index] = Some(start);
                    enclosing[index] = open.last().copied();
                }
                _ => enclosing[index] = open.last().copied(),
            }
        }
        let mut source = Self {
            tokens,
            partner,
            enclosing,
            functions: Vec::new(),
        };
        source.functions = (1..tokens.len())
            .filter(|index| word(tokens, index - 1) == Some("fn"))
            .filter_map(|at| {
                Some(Function {
                    name: word(tokens, at)?,
                    at,
                    outcome: source.outcome(at),
                })
            })
            .collect();
        Some(source)
    }

    pub(super) fn is(&self, index: usize, kind: &TokenKind) -> bool {
        is(self.tokens, index, kind)
    }

    pub(super) fn word(&self, index: usize) -> Option<&'a str> {
        word(self.tokens, index)
    }

    /// `Option<T>` or `Result<T, E>` behind the `->` of the function at `at`.
    fn outcome(&self, at: usize) -> Option<Outcome<'a>> {
        let open = (at..self.tokens.len()).find(|index| self.is(*index, &TokenKind::LParen))?;
        let arrow = self.partner[open]? + 1;
        let owner = self.word(arrow + 1)?;
        if !self.is(arrow, &TokenKind::Arrow) || !self.is(arrow + 2, &TokenKind::Lt) {
            return None;
        }
        let first = arrow + 3;
        let (mut depth, mut comma, mut end) = (0usize, None, first);
        loop {
            match self.tokens.get(end)?.kind {
                TokenKind::Lt => depth += 1,
                TokenKind::Gt if depth == 0 => break,
                TokenKind::Gt => depth -= 1,
                TokenKind::Comma if depth == 0 => comma = Some(end),
                TokenKind::LBrace | TokenKind::RBrace | TokenKind::Semicolon => return None,
                _ => {}
            }
            end += 1;
        }
        let payload = self.word(first)?;
        let error = match (owner, comma) {
            ("Option", None) => None,
            ("Result", Some(comma)) => Some(
                self.word(comma + 1)
                    .filter(|error| comma + 2 == end && scalar_word(error).is_some())?,
            ),
            _ => return None,
        };
        let scalar = comma.unwrap_or(end) == first + 1 && scalar_word(payload).is_some();
        Some(Outcome {
            payload,
            scalar,
            error,
        })
    }

    /// The first token of the statement of the block `open` that holds `index`,
    /// a token at the level of that block.
    pub(super) fn start(&self, open: usize, index: usize) -> Option<usize> {
        let mut at = index;
        while at > open + 1 {
            let before = at - 1;
            match self.tokens[before].kind {
                TokenKind::Semicolon => break,
                TokenKind::RBrace if self.word(at) != Some("else") => break,
                TokenKind::RBrace | TokenKind::RParen | TokenKind::RBracket => {
                    at = self.partner[before]?;
                }
                _ => at = before,
            }
        }
        Some(at)
    }

    /// The function that `around` finds, where such a statement stands between.
    fn left(&self, block: usize) -> Option<&Function<'a>> {
        self.around(block)
            .and_then(|(function, passes)| passes.then_some(function))
    }

    /// The function whose body holds the `{` at `block`, when only `if`, `match`
    /// and loop statements stand between them, and whether one of them is a loop
    /// or is followed by more code.
    pub(super) fn around(&self, mut block: usize) -> Option<(&Function<'a>, bool)> {
        let mut passes = false;
        loop {
            let around = self.enclosing[block];
            let function = self
                .functions
                .iter()
                .rev()
                .find(|function| function.at < block && self.enclosing[function.at] == around);
            if let Some(function) = function {
                return Some((function, passes));
            }
            let mut around = around.filter(|open| self.is(*open, &TokenKind::LBrace))?;
            if self.is(block.checked_sub(1)?, &TokenKind::FatArrow) {
                // A block arm: go on from the braces of its `match`.
                block = around;
                around = self.enclosing[block].filter(|open| self.is(*open, &TokenKind::LBrace))?;
                if self.word(self.start(around, block)?) != Some("match") {
                    return None;
                }
            }
            let mut end = self.partner[block]? + 1;
            match self.word(self.start(around, block)?)? {
                "while" | "for" | "loop" => passes = true,
                "match" => {}
                "if" => {
                    while self.word(end) == Some("else") {
                        while !self.is(end, &TokenKind::LBrace) {
                            end = self.next(end + usize::from(self.word(end).is_some()))?;
                        }
                        end = self.partner[end]? + 1;
                    }
                }
                _ => return None,
            }
            passes |= !self.is(end, &TokenKind::RBrace);
            block = around;
        }
    }

    /// `index`, or the token after the group of parentheses that it opens.
    fn next(&self, index: usize) -> Option<usize> {
        match self.tokens.get(index)?.kind {
            TokenKind::LParen | TokenKind::LBracket => Some(self.partner[index]? + 1),
            TokenKind::LBrace => Some(index),
            _ if self.word(index).is_some() => Some(index),
            _ => Some(index + 1),
        }
    }

    fn form(&self, question: usize) -> Option<Form> {
        if !self.is(question, &TokenKind::Question)
            || !self.is(question + 1, &TokenKind::Semicolon)
            || !self.is(question.checked_sub(1)?, &TokenKind::RParen)
        {
            return None;
        }
        let open = self.partner[question - 1]?;
        let call = open.checked_sub(1)?;
        let block = self.enclosing[call].filter(|block| self.is(*block, &TokenKind::LBrace))?;
        let start = self.start(block, call)?;
        let mut callees = self
            .functions
            .iter()
            .filter(|function| Some(function.name) == self.word(call));
        let callee = callees.next()?.outcome.as_ref()?;
        if callees.next().is_some()
            || !callee.scalar
            || (open..question).any(|index| self.is(index, &TokenKind::Question))
        {
            return None;
        }
        let bare = start == call;
        if !bare && !self.is(call - 1, &TokenKind::Eq) {
            return None;
        }
        // The targets that `let_exit` reads: `v =`, `v +=`, `p.v =`, `p.v +=`.
        let binds = bare
            || self.word(start) == Some("let")
            || (call - start <= 5
                && !(start..call).any(|index| {
                    matches!(
                        self.tokens[index].kind,
                        TokenKind::LParen | TokenKind::LBrace | TokenKind::LBracket
                    )
                }));
        let around = self.left(block)?.outcome.as_ref()?;
        let owns = matches!(around.payload, "string" | "Bytes" | "Vec" | "Map");
        (binds && owns && around.error == callee.error).then_some(Form {
            call,
            question,
            bare,
            fails: callee.error.is_some(),
        })
    }
}

/// A name that no token of the file spells.
pub(in crate::parser) fn fresh(tokens: &[Token], name: &str) -> TokenKind {
    let taken = |name: &str| (0..tokens.len()).any(|index| word(tokens, index) == Some(name));
    let mut fresh = name.to_owned();
    let mut number = 0usize;
    while taken(&fresh) {
        number += 1;
        fresh = format!("{name}_{number}");
    }
    TokenKind::Ident(fresh)
}

pub(in crate::parser) fn normalize(tokens: Vec<Token>) -> Vec<Token> {
    let candidate = (1..tokens.len()).any(|index| {
        is(&tokens, index - 1, &TokenKind::Question) && is(&tokens, index, &TokenKind::Semicolon)
    });
    if !candidate || own_names(&tokens).contains(&true) {
        return tokens;
    }
    let forms: Vec<Form> = Source::new(&tokens)
        // A file may name a function `return`.
        .filter(|source| source.functions.iter().all(|f| f.name != "return"))
        .map(|source| {
            (0..tokens.len())
                .filter_map(|index| source.form(index))
                .collect()
        })
        .unwrap_or_default();
    if forms.is_empty() {
        return tokens;
    }
    let ident = |text: &str| TokenKind::Ident(text.to_owned());
    let (value, error) = (fresh(&tokens, "value"), fresh(&tokens, "error"));
    let mut output = Vec::with_capacity(tokens.len() + forms.len() * 32);
    let mut forms = forms.into_iter().peekable();
    for (index, token) in tokens.iter().enumerate() {
        let span = token.span;
        let mut put = |kinds: Vec<TokenKind>| {
            output.extend(kinds.into_iter().map(|kind| Token { kind, span }));
        };
        if let Some(form) = forms.peek().filter(|form| form.call == index) {
            if form.bare {
                put(vec![ident("let"), ident("_"), TokenKind::Eq]);
            }
            put(vec![ident("match")]);
        }
        let Some(form) = forms.next_if(|form| form.question == index) else {
            put(vec![token.kind.clone()]);
            continue;
        };
        let payload = |case: &str, name: &TokenKind| {
            vec![
                ident(case),
                TokenKind::LParen,
                name.clone(),
                TokenKind::RParen,
            ]
        };
        let (held, failed) = if form.fails {
            (payload("Ok", &value), payload("Err", &error))
        } else {
            (payload("Some", &value), vec![ident("None")])
        };
        put(vec![TokenKind::LBrace]);
        put(held);
        put(vec![TokenKind::FatArrow, value.clone(), TokenKind::Comma]);
        put(failed.clone());
        put(vec![
            TokenKind::FatArrow,
            TokenKind::LBrace,
            ident("return"),
        ]);
        put(failed);
        put(vec![
            TokenKind::Semicolon,
            TokenKind::RBrace,
            TokenKind::Comma,
            TokenKind::RBrace,
        ]);
    }
    output
}
