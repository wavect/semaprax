//! A record that owns data, changed where it stands: `shop.items.push(x);`,
//! `shop.items[i].qty -= 1;`, `shop.counts["a"] = 1;`, `shop.name += "!";` and
//! `shop = grown(shop);` (`docs/LIST-SYNTAX-V1.md`, a record that changes),
//! rewritten in the token stream before parsing.
//!
//! ```text
//! let mut shop = made();       let shop_1 = made();
//! shop.items.push(x);          let shop_name: string = shop_1.name;
//!                              let mut shop_items: Vec<Item> = shop_1.items;
//!                              shop_items.push(x);
//! print(shop);                 let shop_2 = Shop { name: shop_name, items: shop_items };
//!                              print(shop_2);
//! ```
//!
//! A record that owns data is assigned neither whole nor in a field, while a
//! name of a text, a vector or a map is. So the fields move to names of their
//! own before the first change, and the record is built from them again before
//! the next use of it as a whole. Each of these is a move: no list is copied. A
//! field that is read meanwhile is read under its name.
//!
//! Nothing keeps the name `shop`: a use that this does not see is one of an
//! unknown name, or of a parameter that was moved, and never the old value.
//!
//! A loop, or a branch that goes on, leaves the record in the form it had
//! before, so it cannot both change a field and use the record whole. That is
//! refused here, with the form to write. A name of another type, or of one that
//! the source does not show, keeps its tokens. Every program that this rewrites
//! was refused before.

use std::collections::{BTreeMap, BTreeSet};

use super::assertions::{is, word};
use super::let_exit::{before, Layout};
use crate::diagnostic::Diagnostic;
use crate::lexer::{Token, TokenKind};

pub(super) mod methods;
pub(super) mod parts;
mod uses;
mod walk;

/// One round rewrites names whose blocks do not overlap. A record in a field
/// takes the round after the one of its owner.
const ROUNDS: usize = 256;
/// The most records inside each other that are searched for data.
const OWNERS: usize = 8;
/// The most tokens between a name and the binding that shows its type.
const REACH: usize = 8_192;

struct Field<'a> {
    name: &'a str,
    ty: &'a [Token],
}

/// What the tokens of one file declare.
struct File<'a> {
    tokens: &'a [Token],
    layout: Layout,
    records: BTreeMap<&'a str, Vec<Field<'a>>>,
    /// The result type of each function that the file declares once.
    results: BTreeMap<&'a str, Option<&'a [Token]>>,
    /// The result type of each method, by its class; only for `methods`.
    methods: BTreeMap<(&'a str, &'a str), Option<&'a [Token]>>,
}

/// A name that owns a record whose fields may move.
struct Binding<'a> {
    name: &'a str,
    record: &'a str,
    /// The name in its `let`; `None` for a parameter.
    at: Option<usize>,
    /// The type of a parameter without a mode, which is `own` where the body
    /// changes a field (#3052).
    plain: Option<usize>,
    /// The `mut` of its `let`.
    mutable: Option<usize>,
    /// Whether the name may change: `let mut`, or an `own` parameter.
    changes: bool,
    /// The tokens that see the name.
    from: usize,
    until: usize,
}

/// The tokens, and whether any was rewritten.
pub(super) fn normalize(
    mut tokens: Vec<Token>,
    path: &str,
) -> Result<(Vec<Token>, bool), Diagnostic> {
    let mut changed = false;
    for _ in 0..ROUNDS {
        let Some(next) = round(&tokens, path)? else {
            break;
        };
        tokens = next;
        changed = true;
    }
    Ok((tokens, changed))
}

fn round(tokens: &[Token], path: &str) -> Result<Option<Vec<Token>>, Diagnostic> {
    if !(0..tokens.len()).any(|at| word(tokens, at) == Some("record")) {
        return Ok(None);
    }
    let Some(file) = File::new(tokens) else {
        return Ok(None);
    };
    let bindings = file.bindings();
    if bindings.is_empty() {
        return Ok(None);
    }
    let mut taken: Option<BTreeSet<String>> = None;
    let mut output = Vec::new();
    let mut copied = 0usize;
    for binding in bindings {
        let start = binding.mutable.or(binding.at).unwrap_or(binding.from);
        if start < copied {
            continue;
        }
        let Some(found) = uses::find(&file, &binding) else {
            continue;
        };
        let taken = taken.get_or_insert_with(|| {
            (0..tokens.len())
                .filter_map(|at| word(tokens, at).map(str::to_owned))
                .collect()
        });
        // The verifier has words of its own for an assignment that has no form.
        let changes = found
            .values()
            .any(|found| matches!(found, uses::Use::Change(..)));
        let (owner, body) = match walk::rewrite(&file, &binding, found, taken, path) {
            Ok(rewritten) => rewritten,
            Err(error) if changes => return Err(error),
            Err(_) => continue,
        };
        if let Some(at) = binding.plain {
            output.extend_from_slice(&tokens[copied..at]);
            output.push(Token {
                kind: TokenKind::Ident("own".to_owned()),
                span: before(tokens[at].span),
            });
            copied = at;
        }
        output.extend_from_slice(&tokens[copied..start]);
        if let Some(at) = binding.at {
            output.push(Token {
                kind: TokenKind::Ident(owner),
                span: tokens[at].span,
            });
            output.extend_from_slice(&tokens[at + 1..binding.from]);
        }
        output.extend(body);
        copied = binding.until;
    }
    if copied == 0 {
        return Ok(None);
    }
    output.extend_from_slice(&tokens[copied..]);
    Ok(Some(output))
}

fn collection(ty: &[Token]) -> bool {
    matches!(word(ty, 0), Some("Vec" | "Map" | "Set" | "StringMap"))
}

fn map(ty: &[Token]) -> bool {
    matches!(word(ty, 0), Some("Map" | "StringMap"))
}

/// The first type argument of `Vec<T>`, `Option<T>` or `Result<T, E>`.
fn argument<'a>(ty: &'a [Token], names: &[&str]) -> Option<&'a [Token]> {
    if !word(ty, 0).is_some_and(|name| names.contains(&name)) || !is(ty, 1, &TokenKind::Lt) {
        return None;
    }
    let mut depth = 0usize;
    for at in 2..ty.len() {
        match ty[at].kind {
            TokenKind::Lt => depth += 1,
            TokenKind::Comma | TokenKind::Gt if depth == 0 => return Some(&ty[2..at]),
            TokenKind::Gt => depth -= 1,
            _ => {}
        }
    }
    None
}

impl<'a> File<'a> {
    /// `None` where no record owns data.
    fn new(tokens: &'a [Token]) -> Option<Self> {
        Self::of(tokens).filter(|file| file.records.keys().any(|name| file.owns(name)))
    }

    fn of(tokens: &'a [Token]) -> Option<Self> {
        let mut file = Self {
            tokens,
            layout: Layout::new(tokens)?,
            records: BTreeMap::new(),
            results: BTreeMap::new(),
            methods: BTreeMap::new(),
        };
        for at in 2..tokens.len() {
            if file.word(at - 2) == Some("record") && file.is(at, &TokenKind::LBrace) {
                if let (Some(name), Some(fields)) = (file.word_before(at), file.fields(at)) {
                    file.records.insert(name, fields);
                }
            }
        }
        for at in 1..tokens.len() {
            if file.word_before(at) != Some("fn") {
                continue;
            }
            if let Some(name) = file.word(at) {
                let result = file.result(at);
                file.results
                    .entry(name)
                    .and_modify(|known| *known = None)
                    .or_insert(result);
            }
        }
        Some(file)
    }

    fn is(&self, at: usize, kind: &TokenKind) -> bool {
        is(self.tokens, at, kind)
    }

    fn word(&self, at: usize) -> Option<&'a str> {
        word(self.tokens, at)
    }

    /// Whether `kind` stands in front of `at`; nothing does at the first token.
    fn is_before(&self, at: usize, kind: &TokenKind) -> bool {
        at.checked_sub(1).is_some_and(|at| self.is(at, kind))
    }

    fn word_before(&self, at: usize) -> Option<&'a str> {
        self.word(at.checked_sub(1)?)
    }

    /// The token behind `at`, past the whole group that `at` opens.
    fn next(&self, at: usize) -> usize {
        match self.tokens[at].kind {
            TokenKind::LParen | TokenKind::LBrace | TokenKind::LBracket => {
                self.layout.partner[at].map_or(at + 1, |close| close + 1)
            }
            _ => at + 1,
        }
    }

    /// The fields between `open` and its `}`, where each is `name: type` with
    /// or without an identity. A record that states a rule is checked at each
    /// change, so its fields have no names of their own.
    fn fields(&self, open: usize) -> Option<Vec<Field<'a>>> {
        let close = self.layout.partner[open]?;
        if self.word(close + 1) == Some("requires") {
            return None;
        }
        let mut fields = Vec::new();
        let mut at = open + 1;
        while at < close {
            if self.is(at, &TokenKind::At) {
                // `@id("…")`
                at = self.next(at + 2);
                continue;
            }
            let name = self.word(at)?;
            if !self.is(at + 1, &TokenKind::Colon) {
                return None;
            }
            let end = self.type_end(at + 2)?;
            if end != close && !self.is(end, &TokenKind::Comma) {
                return None;
            }
            fields.push(Field {
                name,
                ty: &self.tokens[at + 2..end],
            });
            at = end + 1;
        }
        (!fields.is_empty()).then_some(fields)
    }

    /// The token behind the type at `at`, a name with or without arguments.
    fn type_end(&self, at: usize) -> Option<usize> {
        self.word(at)?;
        if !self.is(at + 1, &TokenKind::Lt) {
            return Some(at + 1);
        }
        let mut depth = 0usize;
        let mut end = at + 1;
        while end < self.tokens.len() {
            match self.tokens[end].kind {
                TokenKind::Lt => depth += 1,
                TokenKind::Gt => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(end + 1);
                    }
                }
                TokenKind::Semicolon | TokenKind::LBrace | TokenKind::RBrace | TokenKind::Eof => {
                    return None
                }
                _ => {}
            }
            end = self.next(end);
        }
        None
    }

    /// Whether the record `name` owns a text or a collection, itself or in a
    /// record that it holds. One that owns bytes has a renewal of its own
    /// (`docs/STRING-REPLACEMENT-V1.md`) and keeps it.
    fn owns(&self, name: &str) -> bool {
        self.holds(name, 0, &|ty| {
            collection(ty) || ty.len() == 1 && word(ty, 0) == Some("string")
        }) && !self.holds(name, 0, &|ty| word(ty, 0) == Some("Bytes"))
    }

    fn holds(&self, name: &str, depth: usize, sought: &dyn Fn(&[Token]) -> bool) -> bool {
        depth < OWNERS
            && self.records.get(name).is_some_and(|fields| {
                fields.iter().any(|field| {
                    let inner = word(field.ty, 0).filter(|_| field.ty.len() == 1);
                    sought(field.ty)
                        || inner.is_some_and(|name| self.holds(name, depth + 1, sought))
                })
            })
    }

    /// The `(` of the parameters of the function whose name is at `at`.
    fn parameters(&self, at: usize) -> Option<usize> {
        let open = if self.is(at + 1, &TokenKind::Lt) {
            self.type_end(at)?
        } else {
            at + 1
        };
        self.is(open, &TokenKind::LParen).then_some(open)
    }

    fn result(&self, at: usize) -> Option<&'a [Token]> {
        let arrow = self.layout.partner[self.parameters(at)?]? + 1;
        if !self.is(arrow, &TokenKind::Arrow) {
            return None;
        }
        let end = self.type_end(arrow + 1)?;
        Some(&self.tokens[arrow + 1..end])
    }

    /// The record that `ty` names, where it owns data.
    fn owning(&self, ty: &[Token]) -> Option<&'a str> {
        let (name, _) = self.records.get_key_value(word(ty, 0)?)?;
        (ty.len() == 1 && self.owns(name)).then_some(*name)
    }

    /// The type of a value of one of these forms: a record, a call, a name, a
    /// field, a row, or an update with `with`.
    fn value_type(&self, start: usize, end: usize, depth: usize) -> Option<&'a [Token]> {
        let name = self.word(start)?;
        let depth = depth.checked_sub(1)?;
        if !self.methods.is_empty() {
            if let Some(ty) = self.typed(start, end, depth) {
                return Some(ty);
            }
        }
        let named = || self.name_type(name, start, depth);
        if end == start + 1 {
            return named();
        }
        match self.tokens[start + 1].kind {
            TokenKind::LBrace if self.records.contains_key(name) => {
                (self.next(start + 1) == end).then(|| &self.tokens[start..start + 1])
            }
            TokenKind::LParen => {
                let result = (*self.results.get(name)?)?;
                let after = self.next(start + 1);
                if after == end {
                    return Some(result);
                }
                (after + 1 == end && self.is(after, &TokenKind::Question))
                    .then(|| argument(result, &["Option", "Result"]))
                    .flatten()
            }
            TokenKind::LBracket if self.next(start + 1) == end => argument(named()?, &["Vec"]),
            TokenKind::Dot if end == start + 3 => self.field(named()?, self.word(start + 2)?),
            TokenKind::Ident(ref with) if with == "with" => named(),
            _ => None,
        }
    }

    /// The type of `field` in the record that `ty` names.
    fn field(&self, ty: &[Token], field: &str) -> Option<&'a [Token]> {
        let fields = self.records.get(word(ty, 0)?).filter(|_| ty.len() == 1)?;
        let field = fields.iter().find(|known| known.name == field)?;
        Some(field.ty)
    }

    /// The type of `name` at `at`, by the nearest binding in the function.
    fn name_type(&self, name: &str, at: usize, depth: usize) -> Option<&'a [Token]> {
        for found in (at.saturating_sub(REACH).max(1)..at).rev() {
            let word = self.word(found);
            if word == Some("fn") {
                return None;
            }
            if word != Some(name) {
                continue;
            }
            let row = !self.methods.is_empty() && self.word_before(found) == Some("for");
            if row && self.word(found + 1) == Some("in") {
                match self.row_type(found, at, depth) {
                    Some(ty) => return Some(ty),
                    None => continue,
                }
            }
            let typed = self.is(found + 1, &TokenKind::Colon);
            if matches!(self.word_before(found), Some("let" | "mut")) {
                let open = self.layout.enclosing[found]?;
                if self.layout.partner[open]? < at {
                    continue;
                }
                return if typed {
                    let end = self.type_end(found + 2)?;
                    Some(&self.tokens[found + 2..end])
                } else {
                    let end = self.semicolon(found)?;
                    self.is(found + 1, &TokenKind::Eq)
                        .then(|| self.value_type(found + 2, end, depth))
                        .flatten()
                };
            }
            let listed = [TokenKind::LParen, TokenKind::Comma];
            if typed && listed.iter().any(|kind| self.is_before(found, kind)) {
                let mode = matches!(self.word(found + 2), Some("own" | "borrow" | "shared"));
                let start = found + 2 + usize::from(mode);
                let end = self.type_end(start)?;
                return Some(&self.tokens[start..end]);
            }
        }
        None
    }

    /// The `;` that ends the statement around `at`.
    fn semicolon(&self, mut at: usize) -> Option<usize> {
        while at < self.tokens.len() {
            match self.tokens[at].kind {
                TokenKind::Semicolon => return Some(at),
                TokenKind::RParen | TokenKind::RBrace | TokenKind::RBracket | TokenKind::Eof => {
                    return None
                }
                _ => at = self.next(at),
            }
        }
        None
    }

    /// Every name of a function that owns such a record, in source order.
    fn bindings(&self) -> Vec<Binding<'a>> {
        let mut found = Vec::new();
        for at in 0..self.tokens.len() {
            match self.word(at) {
                Some("let") => found.extend(self.local(at)),
                Some("fn") => self.owned_parameters(at + 1, &mut found),
                _ => {}
            }
        }
        found
    }

    /// `let name = …;` or `let mut name: T = …;` at `at`.
    fn local(&self, at: usize) -> Option<Binding<'a>> {
        let mutable = (self.word(at + 1) == Some("mut")).then_some(at + 1);
        let name = at + 1 + usize::from(mutable.is_some());
        let word = self.word(name)?;
        let open = self.layout.enclosing[at].filter(|open| self.is(*open, &TokenKind::LBrace))?;
        let ty = match self.tokens.get(name + 1)?.kind {
            TokenKind::Colon => &self.tokens[name + 2..self.type_end(name + 2)?],
            TokenKind::Eq => self.value_type(name + 2, self.semicolon(name)?, 8)?,
            _ => return None,
        };
        Some(Binding {
            name: word,
            record: self.owning(ty)?,
            at: Some(name),
            plain: None,
            mutable,
            changes: mutable.is_some(),
            from: self.semicolon(name)? + 1,
            until: self.layout.partner[open]?,
        })
    }

    /// The `{` of the function whose parameters end at `close`.
    fn body(&self, close: usize) -> Option<usize> {
        let mut body = close + 1;
        while !self.is(body, &TokenKind::LBrace) || self.word_before(body) == Some("uses") {
            if body + 1 >= self.tokens.len()
                || self.word(body) == Some("fn")
                || [TokenKind::Semicolon, TokenKind::RBrace]
                    .iter()
                    .any(|kind| self.is(body, kind))
            {
                return None;
            }
            body = self.next(body);
        }
        Some(body)
    }

    /// Each `name: own T` and `name: T` of the function whose name is at `at`.
    fn owned_parameters(&self, at: usize, found: &mut Vec<Binding<'a>>) {
        let Some(open) = self.parameters(at) else {
            return;
        };
        let Some(close) = self.layout.partner[open] else {
            return;
        };
        let Some(body) = self.body(close) else {
            return;
        };
        let Some(until) = self.layout.partner[body] else {
            return;
        };
        for at in open + 1..close {
            let Some(name) = self.word(at).filter(|_| self.is(at + 1, &TokenKind::Colon)) else {
                continue;
            };
            let start = at + 2 + usize::from(self.word(at + 2) == Some("own"));
            let ty = self.type_end(start).map(|end| &self.tokens[start..end]);
            if let Some(record) = ty.and_then(|ty| self.owning(ty)) {
                found.push(Binding {
                    name,
                    record,
                    at: None,
                    plain: (start == at + 2).then_some(start),
                    mutable: None,
                    changes: true,
                    from: body + 1,
                    until,
                });
            }
        }
    }

    /// Whether the `{` at `open` holds statements, not the fields of a record
    /// or the arms of a `match`.
    fn block(&self, open: usize) -> bool {
        let Some(close) = self.layout.partner[open] else {
            return false;
        };
        let typed = open.checked_sub(1).is_some_and(|before| {
            self.is(before, &TokenKind::Gt)
                || self
                    .word(before)
                    .is_some_and(|word| word.starts_with(|first: char| first.is_uppercase()))
        });
        let labels = [TokenKind::Colon, TokenKind::Comma, TokenKind::RBrace];
        let fields = open + 1 == close
            || self.word(open + 1).is_some() && labels.iter().any(|kind| self.is(open + 2, kind));
        !(typed && fields) && !self.arms(open, close)
    }

    fn arms(&self, open: usize, close: usize) -> bool {
        let mut at = open + 1;
        while at < close {
            match self.tokens[at].kind {
                TokenKind::FatArrow => return true,
                TokenKind::Semicolon => return false,
                _ => at = self.next(at),
            }
        }
        false
    }

    /// The token behind the statement at `at` in a block that ends at `close`.
    fn statement(&self, at: usize, close: usize) -> usize {
        let choice = self.is(at, &TokenKind::LBrace)
            || matches!(
                self.word(at),
                Some("if" | "while" | "for" | "match" | "loop")
            );
        let goes_on = [
            TokenKind::LBrace,
            TokenKind::Dot,
            TokenKind::Question,
            TokenKind::EqEq,
            TokenKind::BangEq,
            TokenKind::AndAnd,
            TokenKind::OrOr,
        ];
        let mut index = at;
        while index < close {
            if self.is(index, &TokenKind::Semicolon) {
                return index + 1;
            }
            let after = self.next(index);
            if choice
                && self.is(index, &TokenKind::LBrace)
                && self.word(after) != Some("else")
                && !goes_on.iter().any(|kind| self.is(after, kind))
            {
                return after + usize::from(self.is(after, &TokenKind::Semicolon));
            }
            index = after;
        }
        close
    }

    /// Whether the block between `open` and `close` ends in `return`.
    fn leaves(&self, open: usize, close: usize) -> bool {
        let mut at = open + 1;
        let mut leaves = false;
        while at < close {
            leaves = self.word(at) == Some("return");
            at = self.statement(at, close);
        }
        leaves
    }

    /// Whether a statement or the value of an arm starts at `at`.
    fn starts(&self, at: usize) -> bool {
        let kinds = [
            TokenKind::LBrace,
            TokenKind::RBrace,
            TokenKind::Semicolon,
            TokenKind::FatArrow,
        ];
        at.checked_sub(1)
            .is_some_and(|before| kinds.iter().any(|kind| self.is(before, kind)))
    }

    /// The token behind the `=` of `=`, `+=` or another operator at `at`.
    fn assigns(&self, at: usize) -> Option<usize> {
        const OPERATORS: [TokenKind; 8] = [
            TokenKind::Plus,
            TokenKind::Minus,
            TokenKind::Star,
            TokenKind::Slash,
            TokenKind::Percent,
            TokenKind::Amp,
            TokenKind::Pipe,
            TokenKind::Caret,
        ];
        let equals = at + usize::from(OPERATORS.iter().any(|kind| self.is(at, kind)));
        self.is(equals, &TokenKind::Eq).then_some(equals + 1)
    }
}
