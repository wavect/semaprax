//! `Map<K, Row>`: a map whose values are records, cases or lists
//! (`docs/MAP-SYNTAX-V1.md`, maps of records and lists), rewritten in the token
//! stream before parsing.
//!
//! ```text
//! let mut m: Map<string, Team> = {};   let mut m_at: Map<string, i64> = {};
//!                                      let mut m_keys: Vec<string> = [];
//!                                      let mut m_rows: Vec<Team> = [];
//! m["a"].points += 2;                  let m_spot = m_at["a"] as usize;
//!                                      let mut m_row: Team = m_rows[m_spot];
//!                                      m_row.points += 2;
//!                                      m_rows[m_spot] = m_row;
//! ```
//!
//! No engine stores an owner that has fields in a map. So the map holds the
//! place of each row, and the rows and a second copy of the keys stand beside it
//! in lists. Order, failures and cleanup are those of the plain map and lists.
//! Three names, not a record, because a loop neither lends a record nor uses
//! whole one that it changes. A parameter and a field become three as well; a
//! generated record joins them only where a function returns the map.
//!
//! `m.remove(k)` puts the last row in the place of the removed one, so no other
//! place changes, and the lists have no holes. A row that is a list of texts or
//! of records stands in a generated record, as a list of such lists has no form.
//!
//! A file that names no such type keeps its tokens. In one that does, a use
//! without a form here is refused with the form to write: every such file was
//! refused before.

use std::collections::{BTreeMap, BTreeSet};

use super::assertions::{is, word};
use super::let_exit::{before, Layout};
use crate::ast::Span;
use crate::diagnostic::Diagnostic;
use crate::lexer::{Token, TokenKind};

mod blocks;
mod declarations;
mod nested;
mod uses;

/// The three parts of a map, as names end and as the generated record has them.
const PARTS: [&str; 3] = ["at", "keys", "rows"];
const FORMS: &str = "a map of rows has `m[k] = v;`, a change behind `m[k]`, `m[k]`, \
                     `m.len()`, `m.contains_key(k)`, `m.remove(k);`, `match m.get(k) { Some(v) => \
                     …, None => … }`, `for (k, v) in m`, and it is an argument, a field, the value \
                     of a `let` and the result of a function";

/// The type of one map: the words of its key and of its row, `Team` or
/// `Vec < Team >`.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct Rows {
    key: String,
    row: Vec<String>,
}

impl Rows {
    /// A row that no list holds as it is: a list of texts or of records.
    fn wrapped(&self) -> bool {
        self.row.len() > 1 && !self.nested() && !scalar(&self.row[2])
    }
}

/// The types of the parameters, `None` for one that is no map of rows, and of
/// the result.
#[derive(Clone)]
struct Signature {
    params: Vec<Option<Rows>>,
    result: Option<Rows>,
}

/// A name in scope, or the start of a block, which has an empty name.
struct Binding {
    name: String,
    rows: Option<Rows>,
    /// Whether the map changes under this name. A field leaves that to the
    /// record that has it.
    mutable: bool,
}

/// A map written at some token: `m` or `shop.stock`.
#[derive(Clone)]
struct Place {
    base: Vec<Token>,
    name: String,
    rows: Rows,
    mutable: bool,
    /// The token behind it.
    end: usize,
}

/// A record that the rewrite adds to the file.
struct Added {
    name: String,
    fields: Vec<(&'static str, Vec<Token>)>,
}

struct Rewrite<'a> {
    tokens: &'a [Token],
    layout: Layout,
    path: &'a str,
    records: BTreeSet<String>,
    variants: BTreeSet<String>,
    /// `None` for a function name that the file declares more than once.
    functions: BTreeMap<String, Option<Signature>>,
    /// The fields of map type by name; `None` where two records of the file
    /// give one name different types.
    fields: BTreeMap<String, Option<Rows>>,
    taken: BTreeSet<String>,
    /// The names of the three parts, by the name of the map.
    parts: BTreeMap<String, [String; 3]>,
    joined: BTreeMap<Rows, String>,
    wrappers: BTreeMap<Vec<String>, String>,
    added: Vec<Added>,
    /// The functions over the entries of nested maps, by the inner value type.
    grouped: BTreeMap<String, [String; 5]>,
    scope: Vec<Binding>,
    /// Source paths and scope depths of maps whose fallback is being read, or
    /// one of whose groups a loop visits.
    fallback_maps: Vec<(uses::Range, usize)>,
    /// The result of the function that is read.
    result: Option<Rows>,
    output: Vec<Token>,
    /// Where the generated tokens stand.
    anchor: Span,
}

type Read<T> = Result<T, Diagnostic>;

fn scalar(name: &str) -> bool {
    matches!(
        name,
        "i64" | "i32" | "u8" | "usize" | "char" | "f32" | "f64" | "bool"
    )
}

/// The tokens, and whether any of them changed.
pub(super) fn normalize(tokens: Vec<Token>, path: &str) -> Read<(Vec<Token>, bool)> {
    Ok(match rewritten(&tokens, path)? {
        Some(tokens) => (tokens, true),
        None => (tokens, false),
    })
}

fn rewritten(tokens: &[Token], path: &str) -> Read<Option<Vec<Token>>> {
    let names_map = (0..tokens.len())
        .any(|at| word(tokens, at) == Some("Map") && is(tokens, at + 1, &TokenKind::Lt));
    if !names_map {
        return Ok(None);
    }
    let Some(layout) = Layout::new(tokens) else {
        return Ok(None);
    };
    let mut rewrite = Rewrite {
        tokens,
        layout,
        path,
        records: BTreeSet::new(),
        variants: BTreeSet::new(),
        functions: BTreeMap::new(),
        fields: BTreeMap::new(),
        taken: BTreeSet::new(),
        parts: BTreeMap::new(),
        joined: BTreeMap::new(),
        wrappers: BTreeMap::new(),
        added: Vec::new(),
        grouped: BTreeMap::new(),
        scope: Vec::new(),
        fallback_maps: Vec::new(),
        result: None,
        output: Vec::new(),
        anchor: Span::default(),
    };
    rewrite.declarations();
    if !(0..tokens.len()).any(|at| rewrite.rows_at(at).is_some()) {
        return Ok(None);
    }
    rewrite.signatures();
    rewrite.tokens(0, tokens.len() - 1)?;
    let mut output = rewrite.finish();
    output.push(tokens[tokens.len() - 1].clone());
    Ok(Some(output))
}

fn kind(text: &str) -> TokenKind {
    match text {
        "(" => TokenKind::LParen,
        ")" => TokenKind::RParen,
        "{" => TokenKind::LBrace,
        "}" => TokenKind::RBrace,
        "[" => TokenKind::LBracket,
        "]" => TokenKind::RBracket,
        ":" => TokenKind::Colon,
        "." => TokenKind::Dot,
        "," => TokenKind::Comma,
        ";" => TokenKind::Semicolon,
        "+" => TokenKind::Plus,
        "-" => TokenKind::Minus,
        "!" => TokenKind::Bang,
        "=" => TokenKind::Eq,
        "<" => TokenKind::Lt,
        ">" => TokenKind::Gt,
        ">=" => TokenKind::Ge,
        "==" => TokenKind::EqEq,
        "->" => TokenKind::Arrow,
        "*" => TokenKind::Star,
        "/" => TokenKind::Slash,
        "@" => TokenKind::At,
        "\"\"" => TokenKind::String(String::new()),
        name => {
            if let Ok(number) = name.parse() {
                TokenKind::Int(number)
            } else if let Some(Ok(number)) = name.strip_suffix("usize").map(str::parse) {
                TokenKind::Usize(number)
            } else {
                TokenKind::Ident(name.to_owned())
            }
        }
    }
}

/// The same tokens as a second copy: they have a place in the file, no text.
fn copy(tokens: &[Token]) -> Vec<Token> {
    let place = |token: &Token| Token {
        kind: token.kind.clone(),
        span: before(token.span),
    };
    tokens.iter().map(place).collect()
}

impl<'a> Rewrite<'a> {
    fn is(&self, at: usize, kind: &TokenKind) -> bool {
        is(self.tokens, at, kind)
    }

    fn word(&self, at: usize) -> Option<&'a str> {
        word(self.tokens, at)
    }

    /// Whether the token in front of `at` is `kind`.
    fn behind(&self, at: usize, kind: &TokenKind) -> bool {
        at > 0 && self.is(at - 1, kind)
    }

    /// Whether `at` is a member behind a `.`, not the end of a range `0..m[k].n`.
    fn member(&self, at: usize) -> bool {
        self.behind(at, &TokenKind::Dot) && !self.behind(at - 1, &TokenKind::Dot)
    }

    fn close(&self, at: usize) -> usize {
        self.layout.partner[at].unwrap_or(at)
    }

    /// The token behind `at`, past the whole group that `at` opens.
    fn next(&self, at: usize) -> usize {
        match self.tokens[at].kind {
            TokenKind::LParen | TokenKind::LBrace | TokenKind::LBracket => self.close(at) + 1,
            _ => at + 1,
        }
    }

    /// The first `,` in `from..end` outside groups, or `end`.
    fn comma(&self, from: usize, end: usize) -> usize {
        let mut at = from;
        while at < end && !self.is(at, &TokenKind::Comma) {
            at = self.next(at);
        }
        at.min(end)
    }

    /// As [`Self::comma`] between declarations, where `<` opens arguments.
    fn declared(&self, from: usize, end: usize) -> usize {
        let mut depth = 0usize;
        let mut at = from;
        while at < end {
            match self.tokens[at].kind {
                TokenKind::Lt => depth += 1,
                TokenKind::Gt => depth = depth.saturating_sub(1),
                TokenKind::Comma if depth == 0 => return at,
                _ => {}
            }
            at = self.next(at);
        }
        end
    }

    /// The `;` that ends the statement at `from`.
    fn semicolon(&self, from: usize) -> Option<usize> {
        let mut at = from;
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

    /// The map of rows whose type stands at `at`, and the token behind it.
    fn rows_at(&self, at: usize) -> Option<(Rows, usize)> {
        if self.word(at) != Some("Map")
            || !self.is(at + 1, &TokenKind::Lt)
            || !self.is(at + 3, &TokenKind::Comma)
        {
            return None;
        }
        let key = self.word(at + 2)?;
        if !matches!(key, "string" | "i64" | "bool") {
            return None;
        }
        let row = self.word(at + 4)?;
        let (row, end) = if self.records.contains(row) || self.variants.contains(row) {
            (vec![row.to_owned()], at + 5)
        } else if let Some(inner) = self.inner_map(at + 4) {
            inner
        } else {
            let element = self.word(at + 6)?;
            let list = row == "Vec"
                && self.is(at + 5, &TokenKind::Lt)
                && self.is(at + 7, &TokenKind::Gt)
                && (scalar(element) || element == "string" || self.records.contains(element));
            if !list {
                return None;
            }
            let words = ["Vec", "<", element, ">"];
            (words.map(str::to_owned).to_vec(), at + 8)
        };
        let key = key.to_owned();
        self.is(end, &TokenKind::Gt)
            .then_some((Rows { key, row }, end + 1))
    }

    fn refuse<T>(&self, at: usize, what: &str, help: &str) -> Read<T> {
        Err(
            Diagnostic::error("SPX-T274", what.to_owned(), self.tokens[at].span)
                .at_path(self.path)
                .with_help(help.to_owned()),
        )
    }

    fn fresh(&mut self, base: &str) -> String {
        let mut name = base.to_owned();
        let mut count = 2usize;
        while !self.taken.insert(name.clone()) {
            name = format!("{base}_{count}");
            count += 1;
        }
        name
    }

    /// Generated tokens at the anchor. The words of `template` stand for
    /// themselves, `$0` for the first of `given`.
    fn code(&self, template: &str, given: &[&[Token]]) -> Vec<Token> {
        let mut tokens = Vec::new();
        for text in template.split_whitespace() {
            let index = text.strip_prefix('$');
            match index.and_then(|index| index.parse::<usize>().ok()) {
                Some(index) => tokens.extend_from_slice(given[index]),
                None => tokens.push(Token {
                    kind: kind(text),
                    span: before(self.anchor),
                }),
            }
        }
        tokens
    }

    fn put(&mut self, template: &str, given: &[&[Token]]) {
        let tokens = self.code(template, given);
        self.output.extend(tokens);
    }

    fn name(&self, name: &str) -> Vec<Token> {
        self.code(name, &[])
    }

    fn source(&mut self, from: usize, end: usize) {
        self.output.extend_from_slice(&self.tokens[from..end]);
    }

    /// The rewritten tokens of the value in `from..end`.
    fn value(&mut self, from: usize, end: usize) -> Read<Vec<Token>> {
        let outer = std::mem::take(&mut self.output);
        let read = self.tokens(from, end);
        let value = std::mem::replace(&mut self.output, outer);
        read.map(|()| value)
    }

    fn part_names(&mut self, name: &str) -> [String; 3] {
        if let Some(parts) = self.parts.get(name) {
            return parts.clone();
        }
        let parts = PARTS.map(|part| self.fresh(&format!("{name}_{part}")));
        self.parts.insert(name.to_owned(), parts.clone());
        parts
    }

    /// The three values that `place` stands for.
    fn three(&mut self, place: &Place) -> [Vec<Token>; 3] {
        self.part_names(&place.name).map(|part| {
            let mut tokens = copy(&place.base);
            tokens.extend(self.name(&part));
            tokens
        })
    }

    /// The type of the rows in their list.
    fn row_type(&mut self, rows: &Rows) -> Vec<Token> {
        if !rows.wrapped() {
            return self.name(&rows.row.join(" "));
        }
        if let Some(name) = self.wrappers.get(&rows.row).cloned() {
            return self.name(&name);
        }
        let name = self.fresh(&format!("ItemsOf{}", capital(&rows.row[2])));
        self.wrappers.insert(rows.row.clone(), name.clone());
        self.added.push(Added {
            name: name.clone(),
            fields: vec![("items", self.name(&rows.row.join(" ")))],
        });
        self.name(&name)
    }

    fn part_types(&mut self, rows: &Rows) -> [Vec<Token>; 3] {
        let key = self.name(&rows.key);
        let row = self.row_type(rows);
        let held = if rows.nested() { "$0" } else { "Vec < $0 >" };
        [
            self.code("Map < $0 , i64 >", &[&key]),
            self.code("Vec < $0 >", &[&key]),
            self.code(held, &[&row]),
        ]
    }

    /// The name of the record that joins the three parts in a result.
    fn joined(&mut self, rows: &Rows) -> Vec<Token> {
        if let Some(name) = self.joined.get(rows).cloned() {
            return self.name(&name);
        }
        let words = rows
            .row
            .iter()
            .filter(|word| !matches!(word.as_str(), "<" | "," | ">"));
        let row: String = words.map(|word| capital(word)).collect();
        let name = self.fresh(&format!("MapOf{}To{row}", capital(&rows.key)));
        self.joined.insert(rows.clone(), name.clone());
        let types = self.part_types(rows);
        self.added.push(Added {
            name: name.clone(),
            fields: PARTS.into_iter().zip(types).collect(),
        });
        self.name(&name)
    }

    fn bind(&mut self, name: &str, rows: Option<Rows>, mutable: bool) {
        self.scope.push(Binding {
            name: name.to_owned(),
            rows,
            mutable,
        });
    }

    fn enter(&mut self) {
        self.bind("", None, false);
    }

    fn leave(&mut self) {
        while self.scope.pop().is_some_and(|inner| !inner.name.is_empty()) {}
    }

    /// The map that is written at `at`, a name or a path that ends in a field.
    fn place(&self, at: usize) -> Read<Option<Place>> {
        let Some(name) = self.word(at).filter(|_| !self.member(at)) else {
            return Ok(None);
        };
        let bound = self.scope.iter().rev().find(|bound| bound.name == name);
        if let Some(bound) = bound {
            if let Some(rows) = &bound.rows {
                return Ok(Some(Place {
                    base: Vec::new(),
                    name: name.to_owned(),
                    rows: rows.clone(),
                    mutable: bound.mutable,
                    end: at + 1,
                }));
            }
        }
        let mut field = at;
        while self.is(field + 1, &TokenKind::Dot) {
            field += 2;
            let Some(name) = self.word(field) else {
                break;
            };
            if self.is(field + 1, &TokenKind::LParen) {
                continue;
            }
            match self.fields.get(name) {
                None => {}
                Some(None) => {
                    return self.refuse(
                        field,
                        &format!(
                            "`{name}` is a map of rows in one record and another type in another"
                        ),
                        "give the two fields different names",
                    )
                }
                Some(Some(rows)) => {
                    return Ok(Some(Place {
                        base: self.tokens[at..field].to_vec(),
                        name: name.to_owned(),
                        rows: rows.clone(),
                        mutable: true,
                        end: field + 1,
                    }))
                }
            }
        }
        Ok(None)
    }

    /// Whether `from..end` is an empty map.
    fn empty(&self, from: usize, end: usize) -> bool {
        let named = |words: &[&str]| words.contains(&self.word(from).unwrap_or(""));
        let call = |at: usize, arguments: bool| {
            self.is(at, &TokenKind::LParen)
                && self.close(at) + 1 == end
                && (arguments || at + 2 == end)
        };
        self.is(from, &TokenKind::LBrace) && from + 2 == end
            || named(&["map_new"]) && call(from + 1, true)
            || named(&["Map", "HashMap", "BTreeMap"])
                && self.is(from + 1, &TokenKind::ColonColon)
                && self.word(from + 2) == Some("new")
                && call(from + 3, false)
    }

    /// The parts of the empty map in `from..end`. The capacity of a nested map
    /// bounds its groups, and all of its entries together.
    fn empty_parts(&self, rows: &Rows, from: usize, end: usize) -> Read<[Vec<Token>; 3]> {
        // `{ }` itself is read before this pass (`case_values`).
        if !rows.nested() {
            return Ok(["map_new ( )", "[ ]", "[ ]"].map(|empty| self.code(empty, &[])));
        }
        let given = if self.word(from) == Some("map_new") {
            &self.tokens[from + 2..end - 1]
        } else {
            &[]
        };
        if given.len() > 1 {
            return self.refuse(
                from,
                "the capacity of a nested map is computed where it is read twice",
                "give it a name first: `let room = …;`, then `map_new(room)`",
            );
        }
        let map = self.code("map_new ( $0 )", &[&copy(given)]);
        Ok([map.clone(), self.code("[ ]", &[]), map])
    }

    /// Rewrite the tokens in `from..end`.
    fn tokens(&mut self, from: usize, end: usize) -> Read<()> {
        let mut at = from;
        while at < end {
            self.anchor = self.tokens[at].span;
            at = self.step(at)?;
        }
        Ok(())
    }

    /// Rewrite what starts at `at`; the token behind it.
    fn step(&mut self, at: usize) -> Read<usize> {
        let tokens = self.tokens;
        match &tokens[at].kind {
            TokenKind::LBrace => self.enter(),
            TokenKind::RBrace => self.leave(),
            TokenKind::Ident(name) => {
                if let Some(next) = self.named(at, name)? {
                    return Ok(next);
                }
            }
            _ => {}
        }
        self.source(at, at + 1);
        Ok(at + 1)
    }

    fn named(&mut self, at: usize, name: &'a str) -> Read<Option<usize>> {
        // A module path can end in a record field name. Copy it verbatim
        // before looking for a map access, also in a workspace use (#3088).
        if (at == 0 && name == "module") || (name == "from" && self.layout.enclosing[at].is_none())
        {
            let mut end = at + 1;
            if self.word(end).is_some() {
                end += 1;
                while self.is(end, &TokenKind::Dot) && self.word(end + 1).is_some() {
                    end += 2;
                }
            }
            self.source(at, end);
            return Ok(Some(end));
        }
        let done = match name {
            "record" if self.is(at + 2, &TokenKind::LBrace) => Some(self.record(at)),
            "fn" if self.is(at + 2, &TokenKind::LParen) => Some(self.function(at)),
            "let" if !matches!(self.word(at.wrapping_sub(1)), Some("if" | "while")) => {
                self.binding(at)?
            }
            "for" => self.visit(at)?,
            "match" => self.choice(at)?,
            "if" => self.if_let(at)?,
            _ => None,
        };
        if done.is_some() {
            return Ok(done);
        }
        if self.rows_at(at).is_some() {
            return self.refuse(
                at,
                "a map of records, cases or lists has no form in this type",
                "it is the type of a `let`, of a parameter or a result of a function, and of a \
                 field of a record",
            );
        }
        // `Org { teams: teams }`: the first is the name of a field.
        let label = self.is(at + 1, &TokenKind::Colon)
            && (self.behind(at, &TokenKind::LBrace) || self.behind(at, &TokenKind::Comma));
        if !label {
            if !self.fallback_maps.is_empty() && self.starts(at) {
                let mut end = at + 1;
                while self.is(end, &TokenKind::Dot) && self.word(end + 1).is_some() {
                    end += 2;
                }
                if self.is(end, &TokenKind::Eq) {
                    self.check_fallback_write(at, end)?;
                }
            }
            if let Some(place) = self.place(at)? {
                return self.used(at, &place).map(Some);
            }
        }
        if let Some(next) = self.field(at, name)? {
            return Ok(Some(next));
        }
        if self.returned(name).is_some() && self.is(at + 1, &TokenKind::LParen) {
            let end = self.close(at + 1) + 1;
            if !self.member(at) && !(self.returned(name) == self.result && self.result_at(at, end))
            {
                return self.refuse(
                    at,
                    &format!("the map that `{name}` returns has no name"),
                    &format!("bind it first: `let found = {name}(…);`, then use `found`"),
                );
            }
        }
        Ok(None)
    }

    /// The map of rows that the function `name` of this file returns.
    fn returned(&self, name: &str) -> Option<Rows> {
        self.functions.get(name)?.as_ref()?.result.clone()
    }

    /// Whether `at` starts a statement.
    fn starts(&self, at: usize) -> bool {
        at > 0
            && matches!(
                self.tokens[at - 1].kind,
                TokenKind::LBrace | TokenKind::RBrace | TokenKind::Semicolon
            )
    }

    /// Whether the value in `at..end` is the result of the function: behind a
    /// `return`, or the last of a block.
    fn result_at(&self, at: usize, end: usize) -> bool {
        self.word(at.wrapping_sub(1)) == Some("return") && self.is(end, &TokenKind::Semicolon)
            || self.starts(at) && self.is(end, &TokenKind::RBrace)
    }

    /// The generated records at the end of the file.
    fn finish(mut self) -> Vec<Token> {
        self.anchor = self.tokens[self.tokens.len() - 1].span;
        let module = self.writes_identities().then(|| self.module());
        for added in std::mem::take(&mut self.added) {
            let identity = |rewrite: &Self, part: &str| {
                let Some(module) = &module else {
                    return Vec::new();
                };
                let mut tokens = rewrite.code("@ id ( \"\" )", &[]);
                tokens[3].kind = TokenKind::String(format!("{module}.{}{part}", added.name));
                tokens
            };
            let (id, name) = (identity(&self, ""), self.name(&added.name));
            self.put("$0 record $1 {", &[&id, &name]);
            for (field, ty) in &added.fields {
                let (id, field) = (identity(&self, &format!(".{field}")), self.name(field));
                self.put("$0 $1 : $2 ,", &[&id, &field, ty]);
            }
            self.put("}", &[]);
        }
        self.finish_functions();
        self.output
    }

    /// The name in the header of the file.
    fn module(&self) -> String {
        let mut name = String::new();
        if self.word(0) == Some("module") {
            for token in &self.tokens[1..] {
                match &token.kind {
                    TokenKind::Ident(word) => name.push_str(word),
                    TokenKind::Dot => name.push('.'),
                    _ => break,
                }
            }
        }
        if name.is_empty() {
            "main".to_owned()
        } else {
            name
        }
    }

    /// Whether the file says itself which types have identities
    /// (`record_identities`).
    fn writes_identities(&self) -> bool {
        let type_word = |at: usize| matches!(self.word(at), Some("record" | "variant" | "class"));
        (0..self.tokens.len()).any(|at| {
            if !self.is(at, &TokenKind::At)
                || self.word(at + 1) != Some("id")
                || !self.is(at + 2, &TokenKind::LParen)
            {
                return false;
            }
            let next = self.close(at + 2) + 1;
            // On a type, or on a field or a case of one.
            type_word(next)
                || type_word(next + 1)
                || self.layout.enclosing[at].is_some_and(|open| {
                    open > 1 && type_word(open - 2) && !self.is(next + 1, &TokenKind::LParen)
                }) && self.word(next) != Some("fn")
        })
    }
}

fn capital(name: &str) -> String {
    let mut letters = name.chars();
    letters.next().map_or_else(String::new, |first| {
        first.to_ascii_uppercase().to_string() + letters.as_str()
    })
}
