//! The statements that see a record, with its fields under names of their own
//! where it changes, and the record built again where it is used.

use std::collections::{BTreeMap, BTreeSet};

use super::uses::Use;
use super::{before, word, Binding, Field, File};
use crate::ast::Span;
use crate::diagnostic::Diagnostic;
use crate::lexer::{Token, TokenKind};
use crate::parser::casts::scalar_word;

/// How the statements that follow hold the record.
#[derive(Clone)]
enum State {
    /// Under this name.
    Whole(String),
    /// Each field under its name, in the order of the declaration.
    Parts(Vec<String>),
}

struct Walk<'f, 'a> {
    file: &'f File<'a>,
    path: &'f str,
    name: &'a str,
    record: &'a str,
    fields: &'f [Field<'a>],
    uses: BTreeMap<usize, Use>,
    /// The fields that some statement changes.
    changed: BTreeSet<usize>,
    taken: &'f mut BTreeSet<String>,
    output: Vec<Token>,
}

/// The name that the record has at first, and the statements.
pub(super) fn rewrite(
    file: &File<'_>,
    binding: &Binding<'_>,
    uses: BTreeMap<usize, Use>,
    taken: &mut BTreeSet<String>,
    path: &str,
) -> Result<(String, Vec<Token>), Diagnostic> {
    let changed = uses.values().filter_map(|found| match found {
        Use::Change(field, _) => Some(*field),
        _ => None,
    });
    let mut walk = Walk {
        file,
        path,
        name: binding.name,
        record: binding.record,
        fields: &file.records[binding.record],
        changed: changed.collect(),
        uses,
        taken,
        output: Vec::new(),
    };
    // The old value has a name of its own, so that no use of it is missed.
    let owner = walk.fresh(&format!("{}_1", binding.name));
    if binding.at.is_none() {
        let span = before(file.tokens[binding.from].span);
        walk.bind(&owner, false, &[], span);
        walk.ident(binding.name, span);
        walk.push(TokenKind::Semicolon, span);
    }
    let state = State::Whole(owner.clone());
    walk.block(binding.from, binding.until, state)?;
    Ok((owner, walk.output))
}

impl Walk<'_, '_> {
    fn push(&mut self, kind: TokenKind, span: Span) {
        self.output.push(Token { kind, span });
    }

    fn ident(&mut self, name: &str, span: Span) {
        self.push(TokenKind::Ident(name.to_owned()), span);
    }

    fn copy(&mut self, start: usize, end: usize) {
        self.output.extend_from_slice(&self.file.tokens[start..end]);
    }

    /// `base`, or `base_2` and so on where the file has that name.
    fn fresh(&mut self, base: &str) -> String {
        let mut name = base.to_owned();
        let mut number = 2usize;
        while !self.taken.insert(name.clone()) {
            name = format!("{base}_{number}");
            number += 1;
        }
        name
    }

    /// `let name: ty =` at `span`.
    fn bind(&mut self, name: &str, mutable: bool, ty: &[Token], span: Span) {
        self.ident("let", span);
        if mutable {
            self.ident("mut", span);
        }
        self.ident(name, span);
        if !ty.is_empty() {
            self.push(TokenKind::Colon, span);
            for token in ty {
                self.push(token.kind.clone(), span);
            }
        }
        self.push(TokenKind::Eq, span);
    }

    /// The fields in the order of their names. Native code releases what a
    /// function owns in one order at every exit, the last made first, and a
    /// change makes its field again: of the fields that own data, those that
    /// change stand behind the others, the last one changed at the end.
    fn order(&self) -> Vec<usize> {
        let owns = |index: &usize| {
            let ty = self.fields[*index].ty;
            ty.len() != 1 || word(ty, 0).and_then(scalar_word).is_none()
        };
        let last = |index: &usize| {
            self.uses
                .iter()
                .filter(|(_, found)| matches!(found, Use::Change(field, _) if field == index))
                .map(|(at, _)| *at)
                .next_back()
        };
        let mut owners: Vec<usize> = (0..self.fields.len()).filter(owns).collect();
        owners.sort_by_key(last);
        let mut owners = owners.into_iter();
        (0..self.fields.len())
            .map(|index| match owns(&index) {
                true => owners.next().unwrap_or(index),
                false => index,
            })
            .collect()
    }

    /// Move the fields to names of their own.
    fn part(&mut self, state: &mut State, span: Span) {
        let State::Whole(owner) = state else {
            return;
        };
        let owner = std::mem::take(owner);
        let fields = self.fields;
        let names: Vec<String> = fields
            .iter()
            .map(|field| self.fresh(&format!("{}_{}", self.name, field.name)))
            .collect();
        for index in self.order() {
            let (field, name) = (&fields[index], &names[index]);
            self.bind(name, self.changed.contains(&index), field.ty, span);
            self.ident(&owner, span);
            self.push(TokenKind::Dot, span);
            self.ident(field.name, span);
            self.push(TokenKind::Semicolon, span);
        }
        *state = State::Parts(names);
    }

    /// Build the record from its fields again.
    fn join(&mut self, state: &mut State, span: Span) {
        let State::Parts(names) = state else {
            return;
        };
        let names = std::mem::take(names);
        let owner = self.fresh(self.name);
        self.bind(&owner, false, &[], span);
        self.ident(self.record, span);
        self.push(TokenKind::LBrace, span);
        let fields = self.fields;
        for (field, name) in fields.iter().zip(&names) {
            self.ident(field.name, span);
            self.push(TokenKind::Colon, span);
            self.ident(name, span);
            self.push(TokenKind::Comma, span);
        }
        self.push(TokenKind::RBrace, span);
        self.push(TokenKind::Semicolon, span);
        *state = State::Whole(owner);
    }

    fn refusal(&self, at: usize) -> Diagnostic {
        let name = self.name;
        if self.uses.get(&at) == Some(&Use::Assign) {
            return Diagnostic::error(
                "SPX-P106",
                format!("`{name}` is assigned whole in a loop or a branch that goes on"),
                self.file.tokens[at].span,
            )
            .at_path(self.path)
            .with_help(format!(
                "a record that owns data is assigned there field by field: `{name}.{} = …;`; \
                 `{name} = …;` stands in the block that declares `{name}`, or in a branch that \
                 ends in `return`",
                self.fields[0].name
            ));
        }
        let field = (self.changed.iter().next()).map_or("field", |at| self.fields[*at].name);
        Diagnostic::error(
            "SPX-P106",
            format!(
                "`{name}` is used whole in a loop, a branch or a statement that changes it or \
                 visits a map of it"
            ),
            self.file.tokens[at].span,
        )
        .at_path(self.path)
        .with_help(format!(
            "`{name}` is held by its fields there: pass the field that is read, \
             `f({name}.{field})`, or use `{name}` before it or behind it; a value that a change \
             needs gets a name first, `let value = f({name});`"
        ))
    }

    /// The statements `start..close`; behind them nothing uses the record.
    fn block(&mut self, start: usize, close: usize, mut state: State) -> Result<(), Diagnostic> {
        let mut at = start;
        while at < close {
            let end = self.file.statement(at, close);
            let last = self.uses.range(end..close).next().is_none();
            self.statement(at, end, &mut state, last)?;
            at = end;
        }
        Ok(())
    }

    fn statement(
        &mut self,
        start: usize,
        end: usize,
        state: &mut State,
        last: bool,
    ) -> Result<(), Diagnostic> {
        if self.uses.range(start..end).next().is_none() {
            self.copy(start, end);
            return Ok(());
        }
        let span = before(self.file.tokens[start].span);
        if self.uses.get(&start) == Some(&Use::Assign) {
            // The value takes the record that is there; the name is a new one.
            let (change, whole) = self.exposed(start + 2, end, true);
            if let Some(at) = change {
                return Err(self.refusal(at));
            }
            if whole.is_some() {
                self.join(state, span);
            }
            let owner = self.fresh(self.name);
            let record = [Token {
                kind: TokenKind::Ident(self.record.to_owned()),
                span,
            }];
            self.bind(&owner, false, &record, span);
            self.tree(start + 2, end, state, true)?;
            *state = State::Whole(owner);
            return Ok(());
        }
        match self.exposed(start, end, last) {
            (Some(_), Some(at)) => {
                return if self.staged(start, end, state, span)? {
                    Ok(())
                } else {
                    Err(self.refusal(at))
                };
            }
            (Some(_), None) => self.part(state, span),
            (None, Some(_)) => self.join(state, span),
            (None, None) => {}
        }
        self.tree(start, end, state, last)
    }

    /// Whether the statement that ends at `end` uses the record behind the block
    /// at `open`, as `f(if c { shop.n += 1; 1 } else { 2 }, shop.n)` does. A use
    /// in another branch or another arm is not behind it.
    fn follows(&self, mut open: usize, end: usize) -> bool {
        let file = self.file;
        let used = |from: usize, to: usize| from < to && self.uses.range(from..to).next().is_some();
        while let Some(close) = file.layout.partner[open] {
            let mut at = close + 1;
            while at < end && file.word(at) == Some("else") {
                at += 1;
                while at < end && !(file.is(at, &TokenKind::LBrace) && file.block(at)) {
                    at = file.next(at);
                }
                if at < end {
                    at = file.next(at);
                }
            }
            let outer = file.layout.enclosing[open];
            let shut = outer.and_then(|outer| file.layout.partner[outer]);
            let (Some(outer), Some(shut)) = (outer, shut.filter(|shut| *shut < end)) else {
                return used(at, end);
            };
            let mut behind = shut;
            if file.is(outer, &TokenKind::LBrace) && file.arms(outer, shut) {
                // The arm ends with its block or at its `,`.
                behind = at;
                while !file.is(open - 1, &TokenKind::FatArrow)
                    && behind < shut
                    && !file.is(behind, &TokenKind::Comma)
                {
                    behind = file.next(behind);
                }
            }
            if used(at, behind) {
                return true;
            }
            open = outer;
        }
        false
    }

    /// The outermost blocks in `start..end` that nothing follows on their path:
    /// each holds the record in a form of its own.
    fn apart(&self, start: usize, end: usize, last: bool) -> Vec<(usize, usize)> {
        let file = self.file;
        let mut found = Vec::new();
        let mut looped = false;
        let mut at = start;
        while at < end {
            looped |= matches!(file.word(at), Some("while" | "for" | "loop"));
            let close = file.layout.partner[at].filter(|_| file.is(at, &TokenKind::LBrace));
            if let Some(close) = close.filter(|_| file.block(at)) {
                let closure = [TokenKind::Pipe, TokenKind::OrOr]
                    .iter()
                    .any(|kind| file.is_before(at, kind));
                if std::mem::take(&mut looped) || closure {
                    at = close + 1;
                    continue;
                }
                if last && !self.follows(at, end) || file.leaves(at, close) {
                    found.push((at, close));
                    at = close + 1;
                    continue;
                }
            }
            at += 1;
        }
        found
    }

    /// The first change and the first use of the whole record that are not in
    /// one of those blocks.
    fn exposed(&self, start: usize, end: usize, last: bool) -> (Option<usize>, Option<usize>) {
        let apart = self.apart(start, end, last);
        let outside = |at: &usize| !apart.iter().any(|(open, close)| open < at && at < close);
        let (mut change, mut whole) = (None, None);
        for (at, found) in self.uses.range(start..end) {
            if !outside(at) {
                continue;
            }
            match found {
                Use::Change(..) => change = change.or(Some(*at)),
                Use::Whole | Use::Assign => whole = whole.or(Some(*at)),
                Use::Read(_) => {}
            }
        }
        (change, whole)
    }

    /// The tokens `start..end` in the form that `state` gives them.
    fn tree(
        &mut self,
        start: usize,
        end: usize,
        state: &State,
        last: bool,
    ) -> Result<(), Diagnostic> {
        let mut at = start;
        for (open, close) in self.apart(start, end, last) {
            self.plain(at, open + 1, state)?;
            self.block(open + 1, close, state.clone())?;
            at = close;
        }
        self.plain(at, end, state)
    }

    fn plain(&mut self, start: usize, end: usize, state: &State) -> Result<(), Diagnostic> {
        let mut at = start;
        while at < end {
            let Some(found) = self.uses.get(&at).copied() else {
                self.copy(at, at + 1);
                at += 1;
                continue;
            };
            let span = self.file.tokens[at].span;
            match (found, state) {
                (Use::Read(field) | Use::Change(field, _), State::Parts(names)) => {
                    let span = span.merge(self.file.tokens[at + 2].span);
                    self.ident(&names[field], span);
                    at += 3;
                    continue;
                }
                (Use::Whole | Use::Read(_), State::Whole(owner)) => {
                    if found == Use::Whole && self.shorthand(at) {
                        self.ident(self.name, before(span));
                        self.push(TokenKind::Colon, before(span));
                    }
                    self.ident(owner, span);
                }
                _ => return Err(self.refusal(at)),
            }
            at += 1;
        }
        Ok(())
    }

    /// Whether `at` is both the name and the value of a field: `Day { shop }`.
    fn shorthand(&self, at: usize) -> bool {
        let file = self.file;
        let near = |at: usize, kinds: [TokenKind; 2]| kinds.iter().any(|kind| file.is(at, kind));
        at > 0
            && near(at - 1, [TokenKind::LBrace, TokenKind::Comma])
            && near(at + 1, [TokenKind::RBrace, TokenKind::Comma])
            && file.layout.enclosing[at].is_some_and(|open| {
                file.is(open, &TokenKind::LBrace)
                    && !file.block(open)
                    && !file.arms(open, file.layout.partner[open].unwrap_or(open))
            })
    }

    /// A change whose value reads the record as a whole: the value gets a name
    /// first, as it runs first. So does the condition of an `if`. `false`
    /// leaves the statement.
    ///
    /// ```text
    /// shop.n = total(shop);     let shop_n_next: i64 = total(shop); …; shop_n = shop_n_next;
    /// ```
    fn staged(
        &mut self,
        start: usize,
        end: usize,
        state: &mut State,
        span: Span,
    ) -> Result<bool, Diagnostic> {
        let file = self.file;
        if file.word(start) == Some("if") && file.word(start + 1) != Some("let") {
            let mut open = start + 1;
            while open < end && !(file.is(open, &TokenKind::LBrace) && file.block(open)) {
                open = file.next(open);
            }
            let changes = (self.uses.range(start..open.min(end)))
                .any(|(_, found)| matches!(found, Use::Change(..)));
            if open >= end || changes || self.exposed(open, end, false).1.is_some() {
                return Ok(false);
            }
            self.join(state, span);
            let name = self.fresh(&format!("{}_if", self.name));
            self.bind(&name, false, &[], span);
            self.plain(start + 1, open, state)?;
            self.push(TokenKind::Semicolon, span);
            self.part(state, span);
            self.copy(start, start + 1);
            self.ident(&name, file.tokens[start + 1].span);
            self.tree(open, end, state, false)?;
            return Ok(true);
        }
        let Some(Use::Change(field, after)) = self.uses.get(&start).copied() else {
            return Ok(false);
        };
        // The index stays behind the value, so it must not run anything.
        let runs = (start + 1..after).any(|at| {
            file.is(at, &TokenKind::LParen) || self.uses.get(&at).is_some_and(|used| used.whole())
        });
        if runs || !file.is_before(end, &TokenKind::Semicolon) {
            return Ok(false);
        }
        let (head, close, method) = match file.assigns(after) {
            Some(value) => (value, end - 1, false),
            None => {
                let open = after + 2;
                match file.layout.partner[open].filter(|close| close + 2 == end) {
                    Some(close) => (open + 1, close, true),
                    None => return Ok(false),
                }
            }
        };
        let mut values = Vec::new();
        let (mut from, mut at) = (head, head);
        // The `,` between type arguments parts no values.
        let several = method && !(head..close).any(|at| file.is(at, &TokenKind::Lt));
        while at < close {
            if several && file.is(at, &TokenKind::Comma) {
                values.push((from, at));
                from = at + 1;
            }
            at = file.next(at);
        }
        if from < close {
            values.push((from, close));
        }
        if self
            .uses
            .range(head..close)
            .any(|(_, found)| matches!(found, Use::Change(..) | Use::Assign))
        {
            return Ok(false);
        }
        self.join(state, span);
        let direct = !method && after == start + 3 && file.is(after, &TokenKind::Eq);
        let ty = if direct { self.fields[field].ty } else { &[] };
        let base = format!("{}_{}_next", self.name, self.fields[field].name);
        let mut names = Vec::new();
        for (from, to) in &values {
            let single = from + 1 == *to && !self.uses.contains_key(from);
            names.push(if single {
                None
            } else {
                let name = self.fresh(&base);
                self.bind(&name, false, ty, span);
                self.plain(*from, *to, state)?;
                self.push(TokenKind::Semicolon, span);
                Some(name)
            });
        }
        self.part(state, span);
        self.plain(start, head, state)?;
        for (index, ((from, to), name)) in values.iter().zip(names).enumerate() {
            if index > 0 {
                self.copy(from - 1, *from);
            }
            match name {
                Some(name) => self.ident(&name, file.tokens[*from].span),
                None => self.copy(*from, *to),
            }
        }
        self.copy(close, end);
        Ok(true)
    }
}
