//! `xs.map(|x| x * x).filter(|y| y > 4)`, the stages of a list as the loop they
//! stand for (`docs/LIST-SYNTAX-V1.md`):
//!
//! ```text
//! let ys = xs.map(|x| x * x).filter(|y| y > 4);
//!     let mut ys = [];
//!     for x in xs { let y = x * x; if y > 4 { ys.push(y); } }
//! let t = xs.fold(0, |a, x| a + x);
//!     let mut t = 0; for x in xs { t = t + x; }
//! if xs.any(|x| x > 3) { … }
//!     let mut any_1 = false;
//!     for x in xs { if !any_1 && (x > 3) { any_1 = true; } } if any_1 { … }
//! ```
//!
//! Rewritten in the token stream before parsing. The loop stands before the
//! statement where the chain is the first thing that the statement evaluates,
//! and otherwise in a block in the place of the chain. The stages of a chain
//! share one loop. A parameter takes the name of the value that it stands for,
//! and another name where its own is taken. A body with `return` or `?`, and a
//! parameter that is no name and no tuple of names, keep their refusal.

use std::collections::{BTreeMap, BTreeSet};

use super::assertions::{is, word};
use super::tuple_match::patterns::closing;
use crate::ast::Span;
use crate::lexer::{Token, TokenKind};

const STAGES: [&str; 5] = ["map", "filter", "fold", "any", "all"];
/// What reads a list as the list.
const VIEWS: [&str; 5] = ["iter", "into_iter", "copied", "cloned", "collect"];
/// What reads a list and gives a scalar or a text.
const READS: [&str; 8] = [
    "sum", "max", "min", "contains", "index_of", "join", "len", "is_empty",
];
const KEYWORDS: [&str; 13] = [
    "let", "mut", "if", "else", "match", "while", "for", "in", "loop", "return", "own", "borrow",
    "const",
];

/// The names of a closure parameter, and its type.
struct Param {
    names: Vec<String>,
    pattern: Vec<Token>,
    ty: Vec<Token>,
}

enum Step {
    Map(Param, Vec<Token>),
    Filter(Param, Vec<Token>),
}

enum End {
    List,
    /// The length of the list.
    Count,
    Any(Param, Vec<Token>),
    All(Param, Vec<Token>),
    Fold {
        first: Vec<Token>,
        total: String,
        item: Param,
        body: Vec<Token>,
    },
}

struct Chain {
    /// The tokens of the chain, and those of the header of the loop.
    start: usize,
    end: usize,
    header: (usize, usize),
    steps: Vec<Step>,
    last: End,
    /// The name of the first stage.
    stage: usize,
}

fn keyword(tokens: &[Token], index: usize) -> bool {
    word(tokens, index).is_some_and(|word| KEYWORDS.contains(&word))
}

fn name(tokens: &[Token], index: usize) -> bool {
    word(tokens, index).is_some() && !keyword(tokens, index)
}

/// The bracket that opens the one that closes at `close`.
fn opening(tokens: &[Token], close: usize) -> Option<usize> {
    let mut depth = 0usize;
    for index in (0..=close).rev() {
        match tokens[index].kind {
            TokenKind::RParen | TokenKind::RBracket | TokenKind::RBrace => depth += 1,
            TokenKind::LParen | TokenKind::LBracket | TokenKind::LBrace => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(index);
                }
            }
            _ => {}
        }
    }
    None
}

/// The first token of the value that ends before `end`.
pub(super) fn value_start(tokens: &[Token], end: usize) -> Option<usize> {
    let mut last = end.checked_sub(1)?;
    loop {
        let start = match tokens[last].kind {
            TokenKind::RParen | TokenKind::RBracket => {
                let open = opening(tokens, last)?;
                let Some(before) = open.checked_sub(1) else {
                    return Some(open);
                };
                let follows = name(tokens, before)
                    || matches!(tokens[before].kind, TokenKind::RParen | TokenKind::RBracket);
                if follows {
                    last = before;
                    continue;
                }
                // `f<i64>(x)` is left to the parser.
                if tokens[before].kind == TokenKind::Gt {
                    return None;
                }
                open
            }
            TokenKind::Ident(_) if name(tokens, last) => last,
            TokenKind::String(_) => last,
            _ => return None,
        };
        let path = start >= 2
            && matches!(
                tokens[start - 1].kind,
                TokenKind::Dot | TokenKind::ColonColon
            )
            && tokens[start - 2].kind != TokenKind::Dot;
        if !path {
            return Some(start);
        }
        last = start - 2;
    }
}

fn param(tokens: &[Token]) -> Option<Param> {
    let mut tokens = tokens;
    while let Some((
        Token {
            kind: TokenKind::Amp | TokenKind::AndAnd,
            ..
        },
        rest,
    )) = tokens.split_first()
    {
        tokens = rest;
    }
    let end = if is(tokens, 0, &TokenKind::LParen) {
        closing(tokens, 0)? + 1
    } else {
        1
    };
    if tokens.len() < end {
        return None;
    }
    let (pattern, rest) = tokens.split_at(end);
    let ty = match rest.split_first() {
        None => Vec::new(),
        Some((colon, ty)) if colon.kind == TokenKind::Colon && !ty.is_empty() => ty.to_vec(),
        Some(_) => return None,
    };
    let mut names = Vec::new();
    let inner = if end == 1 {
        pattern
    } else {
        &pattern[1..end - 1]
    };
    for (index, token) in inner.iter().enumerate() {
        match &token.kind {
            TokenKind::Ident(_) if index % 2 == 0 && name(inner, index) => {
                names.push(word(inner, index)?.to_owned());
            }
            TokenKind::Comma if index % 2 == 1 => {}
            _ => return None,
        }
    }
    (!names.is_empty()).then(|| Param {
        names,
        pattern: pattern.to_vec(),
        ty,
    })
}

/// The parts of `|a, x| body` between `bar` and `close`: the parameters and
/// the body.
fn closure(tokens: &[Token], bar: usize, close: usize) -> Option<(Vec<Param>, Vec<Token>)> {
    if !is(tokens, bar, &TokenKind::Pipe) {
        return None;
    }
    let mut params = Vec::new();
    let mut from = bar + 1;
    let mut index = from;
    loop {
        match tokens.get(index)?.kind {
            TokenKind::LParen => index = closing(tokens, index)?,
            TokenKind::Comma | TokenKind::Pipe => {
                params.push(param(&tokens[from..index])?);
                from = index + 1;
                if tokens[index].kind == TokenKind::Pipe {
                    break;
                }
            }
            _ if index >= close => return None,
            _ => {}
        }
        index += 1;
    }
    let mut end = close;
    if is(tokens, end - 1, &TokenKind::Comma) {
        end -= 1;
    }
    let body = tokens.get(from..end)?;
    let leaves = body.iter().any(|token| {
        token.kind == TokenKind::Question
            || matches!(&token.kind, TokenKind::Ident(word) if word == "return")
    });
    if body.is_empty() || leaves || body[0].kind == TokenKind::Arrow {
        return None;
    }
    // `{ x + 1 }` is `x + 1`.
    let inner = (body[0].kind == TokenKind::LBrace && closing(body, 0) == Some(body.len() - 1))
        .then(|| &body[1..body.len() - 1])
        .filter(|inner| {
            !inner.is_empty()
                && !inner
                    .iter()
                    .any(|token| matches!(token.kind, TokenKind::Semicolon | TokenKind::RBrace))
        });
    Some((params, inner.unwrap_or(body).to_vec()))
}

fn one(params: Vec<Param>) -> Option<Param> {
    let mut params = params.into_iter();
    params.next().filter(|_| params.next().is_none())
}

/// The token after `.iter()` or `.collect::<Vec<_>>()` at `dot`.
pub(super) fn view_end(tokens: &[Token], dot: usize) -> Option<usize> {
    if !is(tokens, dot, &TokenKind::Dot) || !VIEWS.contains(&word(tokens, dot + 1)?) {
        return None;
    }
    let mut open = dot + 2;
    if is(tokens, open, &TokenKind::ColonColon) {
        open = (open..tokens.len().min(open + 16))
            .find(|index| is(tokens, *index, &TokenKind::LParen))?;
    }
    (is(tokens, open, &TokenKind::LParen) && is(tokens, open + 1, &TokenKind::RParen))
        .then_some(open + 2)
}

fn chain(tokens: &[Token], dot: usize, own: &BTreeSet<&str>) -> Option<Chain> {
    let stage = |at: usize| {
        word(tokens, at + 1).filter(|name| {
            is(tokens, at, &TokenKind::Dot)
                && is(tokens, at + 2, &TokenKind::LParen)
                && STAGES.contains(name)
                && !own.contains(name)
        })
    };
    stage(dot)?;
    let mut end = dot;
    while let Some(view) = end
        .checked_sub(4)
        .filter(|view| *view > 0 && view_end(tokens, *view) == Some(end))
    {
        end = view;
    }
    let start = value_start(tokens, end)?;
    let range = is(tokens, start, &TokenKind::LParen)
        && closing(tokens, start) == Some(end - 1)
        && (start + 1..end - 1)
            .any(|at| is(tokens, at, &TokenKind::Dot) && is(tokens, at + 1, &TokenKind::Dot));
    let header = if range {
        (start + 1, end - 1)
    } else {
        (start, end)
    };
    let mut steps = Vec::new();
    let mut last = End::List;
    let mut at = dot;
    loop {
        if !steps.is_empty() {
            if let Some(after) = view_end(tokens, at) {
                at = after;
                continue;
            }
            let count = is(tokens, at, &TokenKind::Dot)
                && word(tokens, at + 1) == Some("count")
                && is(tokens, at + 2, &TokenKind::LParen)
                && is(tokens, at + 3, &TokenKind::RParen);
            if count {
                last = End::Count;
                at += 4;
                break;
            }
        }
        let Some(name) = stage(at) else { break };
        let open = at + 2;
        let close = closing(tokens, open)?;
        let read = if name == "fold" {
            fold(tokens, open, close).map(|end| last = end)
        } else {
            closure(tokens, open + 1, close).and_then(|(params, body)| {
                let param = one(params)?;
                match name {
                    "map" => steps.push(Step::Map(param, body)),
                    "filter" => steps.push(Step::Filter(param, body)),
                    "any" => last = End::Any(param, body),
                    _ => last = End::All(param, body),
                }
                Some(())
            })
        };
        // The stages before one that is refused stand without it.
        if read.is_none() {
            break;
        }
        at = close + 1;
        if !matches!(last, End::List) {
            break;
        }
    }
    (at > dot).then_some(Chain {
        start,
        end: at,
        header,
        steps,
        last,
        stage: dot + 1,
    })
}

/// `(0, |a, x| a + x)`.
fn fold(tokens: &[Token], open: usize, close: usize) -> Option<End> {
    let mut comma = open + 1;
    while !is(tokens, comma, &TokenKind::Comma) {
        comma = match tokens.get(comma)?.kind {
            TokenKind::LParen | TokenKind::LBracket | TokenKind::LBrace => {
                closing(tokens, comma)? + 1
            }
            _ if comma >= close => return None,
            _ => comma + 1,
        };
    }
    let (params, body) = closure(tokens, comma + 1, close)?;
    let mut params = params.into_iter();
    let (total, item) = (params.next()?, params.next()?);
    let plain = total.names.len() == 1 && total.pattern.len() == 1;
    (plain && params.next().is_none()).then(|| End::Fold {
        first: tokens[open + 1..comma].to_vec(),
        total: total.names[0].clone(),
        item,
        body,
    })
}

/// The names that a new name before `at` could hide.
fn visible(tokens: &[Token], at: usize) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    let mut index = at;
    // Behind the header of a loop that is over.
    let mut over = false;
    while index > 0 {
        index -= 1;
        match &tokens[index].kind {
            TokenKind::RBrace => {
                let Some(open) = opening(tokens, index) else {
                    break;
                };
                index = open;
                over = true;
            }
            TokenKind::LBrace | TokenKind::Semicolon => over = false,
            TokenKind::RParen if over => {
                if let Some(open) = opening(tokens, index) {
                    if open > 0 && word(tokens, open - 1) == Some("for") {
                        index = open;
                    }
                }
            }
            TokenKind::Ident(name) if name == "fn" => break,
            TokenKind::Ident(name) => {
                let header = over && index > 0 && word(tokens, index - 1) == Some("for");
                if !header && !field(tokens, index) {
                    found.insert(name.clone());
                }
            }
            _ => {}
        }
    }
    found
}

/// Whether the word at `index` is behind the dot of a field or a method, not
/// behind the two of a range, `0..count`.
pub(super) fn field(tokens: &[Token], index: usize) -> bool {
    index > 0
        && is(tokens, index - 1, &TokenKind::Dot)
        && !(index > 1 && is(tokens, index - 2, &TokenKind::Dot))
}

/// `body` with other names.
fn renamed(body: &[Token], names: &BTreeMap<String, String>) -> Vec<Token> {
    let mut output = Vec::with_capacity(body.len());
    // Whether each open bracket is that of a record.
    let mut records = Vec::new();
    for (index, token) in body.iter().enumerate() {
        match &token.kind {
            TokenKind::LParen | TokenKind::LBracket => records.push(false),
            TokenKind::LBrace => records.push(
                index > 0
                    && word(body, index - 1)
                        .is_some_and(|word| word.starts_with(char::is_uppercase)),
            ),
            TokenKind::RParen | TokenKind::RBracket | TokenKind::RBrace => {
                records.pop();
            }
            _ => {}
        }
        let new = match &token.kind {
            TokenKind::Ident(word) if !field(body, index) => {
                names.get(word).filter(|new| *new != word)
            }
            _ => None,
        };
        let Some(new) = new else {
            output.push(token.clone());
            continue;
        };
        let begins = index > 0
            && records.last() == Some(&true)
            && matches!(body[index - 1].kind, TokenKind::LBrace | TokenKind::Comma);
        if begins {
            output.push(token.clone());
            if is(body, index + 1, &TokenKind::Colon) {
                continue;
            }
            output.push(Token {
                kind: TokenKind::Colon,
                span: token.span,
            });
        }
        output.push(Token {
            kind: TokenKind::Ident(new.clone()),
            span: token.span,
        });
    }
    output
}

/// The value that a stage reads.
enum Item {
    Name(String),
    Value(Vec<Token>),
}

struct Loop {
    output: Vec<Token>,
    /// Every word of the file, and those that a new name may not be.
    words: BTreeSet<String>,
    taken: BTreeSet<String>,
    span: Span,
}

impl Loop {
    fn word(&mut self, text: &str) {
        self.output.push(ident(text, self.span));
    }

    fn put(&mut self, kinds: &[TokenKind]) {
        let span = self.span;
        self.output.extend(kinds.iter().map(|kind| Token {
            kind: kind.clone(),
            span,
        }));
    }

    fn fresh(&mut self, base: &str) -> String {
        let mut number = 1usize;
        loop {
            let name = format!("{base}_{number}");
            if self.words.insert(name.clone()) {
                return name;
            }
            number += 1;
        }
    }

    /// The pattern of `param` with names that are free, and what they replace.
    fn binders(&mut self, param: &Param) -> (Vec<Token>, BTreeMap<String, String>) {
        let mut names = BTreeMap::new();
        for name in &param.names {
            let new = if name == "_" && param.names.len() == 1 {
                self.fresh("item")
            } else if name != "_" && self.taken.contains(name) {
                self.fresh(name)
            } else {
                name.clone()
            };
            self.taken.insert(new.clone());
            if new != *name {
                names.insert(name.clone(), new);
            }
        }
        (renamed(&param.pattern, &names), names)
    }

    fn bind(&mut self, pattern: Vec<Token>, ty: &[Token], value: Vec<Token>) {
        self.word("let");
        self.output.extend(pattern);
        if !ty.is_empty() {
            self.put(&[TokenKind::Colon]);
            self.output.extend_from_slice(ty);
        }
        self.put(&[TokenKind::Eq]);
        self.output.extend(value);
        self.put(&[TokenKind::Semicolon]);
    }

    /// `body` over the value `item`, which has a name from here on.
    fn over(
        &mut self,
        item: &mut Item,
        param: &Param,
        body: &[Token],
        total: Option<(&str, &str)>,
    ) -> Vec<Token> {
        let mut names = BTreeMap::new();
        if param.pattern.len() == 1 {
            match item {
                Item::Name(known) => {
                    names.insert(param.names[0].clone(), known.clone());
                }
                Item::Value(value) => {
                    let value = std::mem::take(value);
                    let (pattern, new) = self.binders(param);
                    let known = new.get(&param.names[0]).unwrap_or(&param.names[0]).clone();
                    self.bind(pattern, &param.ty, value);
                    *item = Item::Name(known);
                    names = new;
                }
            }
        } else {
            let known = match item {
                Item::Name(known) => known.clone(),
                Item::Value(value) => {
                    let value = std::mem::take(value);
                    let known = self.fresh("item");
                    let pattern = vec![ident(&known, self.span)];
                    self.bind(pattern, &[], value);
                    *item = Item::Name(known.clone());
                    known
                }
            };
            let (pattern, new) = self.binders(param);
            let value = vec![ident(&known, self.span)];
            self.bind(pattern, &param.ty, value);
            names = new;
        }
        if let Some((written, name)) = total {
            names.insert(written.to_owned(), name.to_owned());
        }
        renamed(body, &names)
    }

    fn condition(&mut self, body: Vec<Token>) {
        self.put(&[TokenKind::LParen]);
        self.output.extend(body);
        self.put(&[TokenKind::RParen]);
    }
}

pub(super) fn ident(text: &str, span: Span) -> Token {
    Token {
        kind: TokenKind::Ident(text.to_owned()),
        span,
    }
}

/// The start of the statement that evaluates the value at `start` first.
fn statement(tokens: &[Token], start: usize) -> Option<usize> {
    let mut first = start;
    while !matches!(
        tokens[first.checked_sub(1)?].kind,
        TokenKind::LBrace | TokenKind::RBrace | TokenKind::Semicolon
    ) {
        first -= 1;
        if start - first > 64 {
            return None;
        }
    }
    let mut at = first;
    match word(tokens, at) {
        Some("let") => {
            at = (at..start).find(|at| is(tokens, *at, &TokenKind::Eq))? + 1;
        }
        Some("for") => {
            at = (at..start).find(|at| word(tokens, *at) == Some("in"))? + 1;
        }
        Some("return" | "if" | "match") => at += 1,
        Some(_) if is(tokens, at + 1, &TokenKind::Eq) => at += 2,
        _ => {}
    }
    while at < start {
        let opens = |index: usize| is(tokens, index, &TokenKind::LParen);
        at += match &tokens[at].kind {
            TokenKind::Bang | TokenKind::LParen => 1,
            TokenKind::String(_) if is(tokens, at + 1, &TokenKind::Comma) => 2,
            TokenKind::Ident(_) if name(tokens, at) => {
                let member = matches!(tokens[at + 1].kind, TokenKind::Dot | TokenKind::ColonColon);
                // A preceding argument can be a name that the loop changes.
                // Its value must be read before the loop starts.
                if opens(at + 1) {
                    2
                } else if member && word(tokens, at + 2).is_some() && opens(at + 3) {
                    4
                } else {
                    return None;
                }
            }
            _ => return None,
        };
    }
    (at == start).then_some(first)
}

/// The token after a terminal list read such as `.sum()`. Leave further
/// method chains, indexing and error propagation to their own rewrites.
fn read_end(tokens: &[Token], dot: usize) -> Option<usize> {
    if !is(tokens, dot, &TokenKind::Dot)
        || !READS.contains(&word(tokens, dot + 1)?)
        || !is(tokens, dot + 2, &TokenKind::LParen)
    {
        return None;
    }
    let next = closing(tokens, dot + 2)? + 1;
    let continues = [TokenKind::Dot, TokenKind::Question, TokenKind::LBracket]
        .iter()
        .any(|kind| is(tokens, next, kind));
    (!continues).then_some(next)
}

/// `tokens` without the stages of `chain`.
fn lowered(tokens: &[Token], chain: Chain) -> Vec<Token> {
    let Chain {
        start,
        end,
        header,
        steps,
        last,
        stage,
    } = chain;
    let words: BTreeSet<String> = (0..tokens.len())
        .filter_map(|at| word(tokens, at))
        .map(str::to_owned)
        .collect();
    let mut taken = visible(tokens, start);
    taken.extend(
        (header.0..header.1)
            .filter(|at| !field(tokens, *at))
            .filter_map(|at| word(tokens, at))
            .map(str::to_owned),
    );
    let first = statement(tokens, start);
    // `let ys = chain;` is the declaration of the result itself.
    let declared = first.filter(|first| {
        let named = first + 1 + usize::from(word(tokens, first + 1) == Some("mut"));
        word(tokens, *first) == Some("let")
            && is(tokens, start - 1, &TokenKind::Eq)
            && is(tokens, end, &TokenKind::Semicolon)
            && !matches!(last, End::Count)
            && word(tokens, named).is_some_and(|name| {
                name != "_"
                    && (start..end).all(|at| word(tokens, at) != Some(name))
                    && !visible(tokens, *first).contains(name)
            })
    });
    let mut made = Loop {
        output: Vec::new(),
        words,
        taken,
        span: tokens[stage].span,
    };
    let base = match &last {
        End::List | End::Count => "list",
        End::Any(..) => "any",
        End::All(..) => "all",
        End::Fold { .. } => "total",
    };
    let result = match declared {
        Some(first) => {
            let named = first + 1 + usize::from(word(tokens, first + 1) == Some("mut"));
            made.output.push(tokens[first].clone());
            made.word("mut");
            made.output.extend_from_slice(&tokens[named..start]);
            word(tokens, named).unwrap_or(base).to_owned()
        }
        None => {
            let result = made.fresh(base);
            made.word("let");
            made.word("mut");
            made.word(&result);
            made.put(&[TokenKind::Eq]);
            result
        }
    };
    made.taken.insert(result.clone());
    match &last {
        End::List | End::Count => made.put(&[TokenKind::LBracket, TokenKind::RBracket]),
        End::Any(..) => made.word("false"),
        End::All(..) => made.word("true"),
        End::Fold { first, .. } => made.output.extend_from_slice(first),
    }
    made.put(&[TokenKind::Semicolon]);
    // The header of the loop names what the first stage reads.
    let head = match (steps.first(), &last) {
        (Some(Step::Map(param, _) | Step::Filter(param, _)), _) => param,
        (None, End::Any(param, _) | End::All(param, _)) => param,
        (None, End::Fold { item, .. }) => item,
        (None, End::List | End::Count) => unreachable!("a chain has a stage"),
    };
    made.span = tokens[start].span;
    let (pattern, new) = made.binders(head);
    made.word("for");
    made.output.extend(pattern.iter().cloned());
    made.word("in");
    made.output.extend_from_slice(&tokens[header.0..header.1]);
    made.span = tokens[stage + 1].span;
    made.put(&[TokenKind::LBrace]);
    let mut item = match pattern.as_slice() {
        [only] => match &only.kind {
            TokenKind::Ident(name) => Item::Name(name.clone()),
            _ => Item::Value(pattern.clone()),
        },
        _ => Item::Value(pattern.clone()),
    };
    // A tuple in the header is read by its names, not bound again.
    let mut headed = (head.pattern.len() > 1).then_some(new);
    let mut open = 1;
    for step in &steps {
        let (Step::Map(param, body) | Step::Filter(param, body)) = step;
        let body = match headed.take() {
            Some(names) => renamed(body, &names),
            None => made.over(&mut item, param, body, None),
        };
        if matches!(step, Step::Map(..)) {
            item = Item::Value(body);
        } else {
            made.word("if");
            made.condition(body);
            made.put(&[TokenKind::LBrace]);
            open += 1;
        }
    }
    made.span = tokens[end - 1].span;
    match &last {
        End::List | End::Count => {
            made.word(&result);
            made.put(&[TokenKind::Dot]);
            made.word("push");
            made.put(&[TokenKind::LParen]);
            match item {
                Item::Name(name) => made.word(&name),
                Item::Value(value) => made.output.extend(value),
            }
            made.put(&[TokenKind::RParen, TokenKind::Semicolon]);
        }
        End::Any(param, body) | End::All(param, body) => {
            let any = matches!(last, End::Any(..));
            let body = match headed.take() {
                Some(names) => renamed(body, &names),
                None => made.over(&mut item, param, body, None),
            };
            made.word("if");
            if any {
                made.put(&[TokenKind::Bang]);
            }
            made.word(&result);
            made.put(&[TokenKind::AndAnd]);
            if !any {
                made.put(&[TokenKind::Bang]);
            }
            made.condition(body);
            made.put(&[TokenKind::LBrace]);
            made.word(&result);
            made.put(&[TokenKind::Eq]);
            made.word(if any { "true" } else { "false" });
            made.put(&[TokenKind::Semicolon, TokenKind::RBrace]);
        }
        End::Fold {
            total,
            item: param,
            body,
            ..
        } => {
            let body = match headed.take() {
                Some(mut names) => {
                    names.insert(total.clone(), result.clone());
                    renamed(body, &names)
                }
                None => made.over(
                    &mut item,
                    param,
                    body,
                    Some((total.as_str(), result.as_str())),
                ),
            };
            made.word(&result);
            made.put(&[TokenKind::Eq]);
            made.output.extend(body);
            made.put(&[TokenKind::Semicolon]);
        }
    }
    made.put(&vec![TokenKind::RBrace; open]);
    let mut value = vec![ident(&result, made.span)];
    if matches!(last, End::Count) {
        let span = made.span;
        value.extend(
            [
                TokenKind::Dot,
                TokenKind::Ident("len".to_owned()),
                TokenKind::LParen,
                TokenKind::RParen,
            ]
            .map(|kind| Token { kind, span }),
        );
    }
    let mut output = Vec::with_capacity(tokens.len() + made.output.len());
    match (declared, first) {
        (Some(first), _) => {
            output.extend_from_slice(&tokens[..first]);
            output.append(&mut made.output);
            output.extend_from_slice(&tokens[end + 1..]);
        }
        (None, Some(first)) => {
            output.extend_from_slice(&tokens[..first]);
            output.append(&mut made.output);
            output.extend_from_slice(&tokens[first..start]);
            output.append(&mut value);
            output.extend_from_slice(&tokens[end..]);
        }
        (None, None) => {
            made.put(&[TokenKind::RBrace, TokenKind::RParen]);
            let close = made.output.split_off(made.output.len() - 2);
            let span = tokens[start].span;
            output.extend_from_slice(&tokens[..start]);
            output.extend([TokenKind::LParen, TokenKind::LBrace].map(|kind| Token { kind, span }));
            output.append(&mut made.output);
            output.append(&mut value);
            // `f(1, xs.filter(p).sum())` reads the list in the block that has it.
            let read = match last {
                End::List => read_end(tokens, end).unwrap_or(end),
                _ => end,
            };
            output.extend_from_slice(&tokens[end..read]);
            output.extend(close);
            output.extend_from_slice(&tokens[read..]);
        }
    }
    output
}

pub(super) fn normalize(mut tokens: Vec<Token>) -> Vec<Token> {
    let staged = |tokens: &[Token], dot: usize| {
        is(tokens, dot, &TokenKind::Dot)
            && word(tokens, dot + 1).is_some_and(|name| STAGES.contains(&name))
            && is(tokens, dot + 2, &TokenKind::LParen)
    };
    let mut dot = 0;
    while dot < tokens.len() {
        let found = staged(&tokens, dot)
            .then(|| {
                // A function or a method of the file with the name keeps it.
                let own: BTreeSet<&str> = (1..tokens.len())
                    .filter(|at| word(&tokens, at - 1) == Some("fn"))
                    .filter_map(|at| word(&tokens, at))
                    .collect();
                chain(&tokens, dot, &own)
            })
            .flatten();
        let Some(found) = found else {
            dot += 1;
            continue;
        };
        // A body may hold a chain of its own, which comes behind this place.
        dot = statement(&tokens, found.start).unwrap_or(found.start);
        tokens = lowered(&tokens, found);
    }
    tokens
}
