//! What the other files of a Project declare about their records.
//!
//! The parser reads one file. A Project admits only the text that
//! `semaprax fmt` prints, and that command has every source, so it lends the
//! fields of the records that a file imports with `use type`. They decide
//! which explicit form a spelling such as `rows[i].name` prints; the printed
//! form needs no other file (`docs/LIST-SYNTAX-V1.md`). In the same way a file
//! knows which parameters of an imported function are a `str` (`views`), which
//! tuple it returns (`shared_tuples`), and which scalar or record (`results`).

use std::collections::{BTreeMap, BTreeSet};

use crate::ast::Type;
use crate::lexer::{Token, TokenKind};

/// A type that one word spells, with the identity of the record it names.
#[derive(Clone, Debug)]
struct Named {
    word: String,
    id: Option<String>,
}

/// The type of a field, as far as a spelling uses it.
#[derive(Clone, Debug)]
enum FieldType {
    /// Such as `string`.
    One(Named),
    /// Such as `Vec<Sale>`.
    List(Named),
}

/// The records of all sources of a Project by their persistent identity.
#[derive(Clone, Debug, Default)]
pub struct ProjectRecords(
    BTreeMap<String, Vec<(String, FieldType)>>,
    /// The declared types that own data.
    BTreeSet<String>,
    /// The functions that take a text by view.
    views::Views,
    /// The tuples that functions of one file show another.
    shared_tuples::SharedTuples,
    /// The functions whose result one word types.
    results::Results,
);

/// The records of other files that one file imports, by their name there.
#[derive(Clone, Default)]
pub(super) struct Imported {
    words: BTreeMap<String, Vec<(String, String)>>,
    lists: BTreeMap<String, Vec<(String, Type)>>,
    owning: BTreeSet<String>,
    views: views::Views,
    tuples: BTreeMap<String, String>,
    results: BTreeMap<String, String>,
}

impl Imported {
    pub(super) fn has_type_information(&self) -> bool {
        !self.results.is_empty() || self.words.values().any(|fields| !fields.is_empty())
    }

    /// The word that types the result of the imported function `name`: a
    /// scalar, a text, or a record by the name this file gives it.
    pub(super) fn result(&self, name: &str) -> Option<&str> {
        self.results.get(name).map(String::as_str)
    }

    /// Whether a value of the imported type `name` owns data.
    pub(super) fn owns(&self, name: &str) -> bool {
        let text = |(_, word): &(&str, &str)| *word == "string";
        self.owning.contains(name) || super::tuples::words(name).iter().any(text)
    }

    /// For each parameter of the imported function `name` whether it is a
    /// `str`. Empty where none is.
    pub(super) fn views(&self, name: &str) -> &[bool] {
        self.views.get(name).map(Vec::as_slice).unwrap_or_default()
    }

    /// The tuple record that the imported function `name` returns.
    pub(super) fn tuple(&self, name: &str) -> Option<&str> {
        self.tuples.get(name).map(String::as_str)
    }

    /// The fields of `record` that one word types.
    pub(super) fn words(&self, record: &str) -> impl Iterator<Item = (&str, &str)> {
        let fields = self.words.get(record).into_iter().flatten();
        fields.map(|(field, word)| (field.as_str(), word.as_str()))
    }

    /// The type of the `Vec` in `field` of `record`.
    pub(super) fn list(&self, record: &str, field: &str) -> Option<&Type> {
        let fields = self.lists.get(record)?;
        fields
            .iter()
            .find(|(name, _)| name == field)
            .map(|(_, ty)| ty)
    }

    /// Whether a field of `record` is a `Vec`.
    pub(super) fn holds_list(&self, record: &str) -> bool {
        self.lists
            .get(record)
            .is_some_and(|lists| !lists.is_empty())
    }
}

fn word(tokens: &[Token], index: usize) -> Option<&str> {
    match tokens.get(index).map(|token| &token.kind) {
        Some(TokenKind::Ident(word)) => Some(word),
        _ => None,
    }
}

fn at(tokens: &[Token], index: usize, kind: &TokenKind) -> bool {
    tokens.get(index).is_some_and(|token| token.kind == *kind)
}

/// The text of `@id("…")` that starts at `index`; it takes five tokens.
fn identity(tokens: &[Token], index: usize) -> Option<&str> {
    let opens = at(tokens, index, &TokenKind::At)
        && word(tokens, index + 1) == Some("id")
        && at(tokens, index + 2, &TokenKind::LParen)
        && at(tokens, index + 4, &TokenKind::RParen);
    match tokens.get(index + 3).map(|token| &token.kind) {
        Some(TokenKind::String(id)) if opens => Some(id),
        _ => None,
    }
}

/// The name and identity of each `use type @id("…") from module as Name;`, or
/// of each `use function`.
fn imports<'a>(
    tokens: &'a [Token],
    kind: &'static str,
) -> impl Iterator<Item = (&'a str, &'a str)> {
    let mut found = Vec::new();
    for index in 0..tokens.len() {
        if word(tokens, index) != Some("use") || word(tokens, index + 1) != Some(kind) {
            continue;
        }
        if let Some(id) = identity(tokens, index + 2) {
            if let Some(end) =
                (index + 7..tokens.len()).find(|i| at(tokens, *i, &TokenKind::Semicolon))
            {
                if word(tokens, end - 2) == Some("as") {
                    if let Some(alias) = word(tokens, end - 1) {
                        found.push((alias, id));
                    }
                }
            }
        } else if word(tokens, index + 2) == Some("from") {
            let Some(open) = (index + 3..tokens.len()).find(|i| {
                at(tokens, *i, &TokenKind::LBrace) || at(tokens, *i, &TokenKind::Semicolon)
            }) else {
                continue;
            };
            if !at(tokens, open, &TokenKind::LBrace) {
                continue;
            }
            let mut item = open + 1;
            while let Some(TokenKind::String(id)) = tokens.get(item).map(|token| &token.kind) {
                if word(tokens, item + 1) != Some("as") {
                    break;
                }
                let Some(alias) = word(tokens, item + 2) else {
                    break;
                };
                found.push((alias, id.as_str()));
                item += 3;
                if !at(tokens, item, &TokenKind::Comma) {
                    break;
                }
                item += 1;
            }
        }
    }
    found.into_iter()
}

/// The name, identity and opening brace of each record without type parameters.
fn declared(tokens: &[Token]) -> impl Iterator<Item = (&str, &str, usize)> {
    (7..tokens.len()).filter_map(move |open| {
        let opens =
            at(tokens, open, &TokenKind::LBrace) && word(tokens, open - 2) == Some("record");
        let name = word(tokens, open - 1).filter(|_| opens)?;
        Some((name, identity(tokens, open - 7)?, open))
    })
}

impl ProjectRecords {
    /// The records that `sources` declare. A source that does not lex has none;
    /// formatting it reports why.
    pub fn of<'a>(sources: impl IntoIterator<Item = &'a str>) -> Self {
        let mut records = BTreeMap::new();
        let mut mentions = BTreeMap::new();
        let mut texts = views::Views::new();
        let mut wanted = BTreeSet::new();
        let mut files = shared_tuples::Files::default();
        let mut results = results::Results::new();
        for source in sources {
            let Ok(tokens) = crate::lexer::lex(source, "") else {
                continue;
            };
            let tokens = super::int_alias::normalize(tokens);
            files.add(&tokens);
            views::declared(&tokens, &mut texts);
            views::wanted(&tokens, &mut wanted);
            let mut names: BTreeMap<&str, &str> = imports(&tokens, "type").collect();
            names.extend(declared(&tokens).map(|(name, id, _)| (name, id)));
            names.extend(owners::declared(&tokens).map(|(name, id, _)| (name, id)));
            for (name, id, open) in owners::declared(&tokens) {
                mentions.insert(id.to_owned(), owners::mentions(&tokens, open, name, &names));
            }
            for (_, id, open) in declared(&tokens) {
                records.insert(id.to_owned(), fields(&tokens, open, &names));
            }
            results::declared(&tokens, &names, &mut results);
        }
        views::bundled(&wanted, &mut texts, &mut results);
        let owning = owners::owning(&mentions);
        Self(records, owning, texts, files.shared(), results)
    }

    /// Lets `program` import the tuple records that another file declares.
    pub(crate) fn share_tuples(&self, program: &mut crate::ast::Program) {
        self.3.apply(program);
    }

    /// Those that the file of `tokens` imports. A field of a record type is
    /// known where the file has a name of its own for that record.
    pub(super) fn imported(&self, tokens: &[Token]) -> Imported {
        let names: Vec<(&str, &str)> = imports(tokens, "type").collect();
        let here = |ty: &Named| match &ty.id {
            Some(id) => names
                .iter()
                .find(|(_, known)| known == id)
                .map(|(name, _)| (*name).to_owned()),
            None => Some(ty.word.clone()),
        };
        let mut imported = Imported::default();
        for (name, id) in &names {
            let (mut words, mut lists) = (Vec::new(), Vec::new());
            for (field, ty) in self.0.get(*id).into_iter().flatten() {
                match ty {
                    FieldType::One(ty) => words.extend(here(ty).map(|word| (field.clone(), word))),
                    FieldType::List(element) => lists.extend(here(element).map(|word| {
                        let ty = Type::Named {
                            name: "Vec".to_owned(),
                            arguments: vec![super::string_plus::word_type(&word)],
                        };
                        (field.clone(), ty)
                    })),
                }
            }
            if self.1.contains(*id) {
                imported.owning.insert((*name).to_owned());
            }
            imported.words.insert((*name).to_owned(), words);
            imported.lists.insert((*name).to_owned(), lists);
        }
        for (name, id) in imports(tokens, "function") {
            if let Some(views) = self.2.get(id) {
                imported.views.insert(name.to_owned(), views.clone());
            }
            if let Some(tuple) = self.3.result(id) {
                imported.tuples.insert(name.to_owned(), tuple.clone());
            }
            if let Some(result) = self.4.get(id).and_then(here) {
                imported.results.insert(name.to_owned(), result);
            }
        }
        imported
    }
}

/// The type `word` spells. One that names neither a scalar, a text nor a known
/// record says nothing.
fn named(word: &str, names: &BTreeMap<&str, &str>) -> Option<Named> {
    let id = names.get(word).map(|id| (*id).to_owned());
    let known = id.is_some()
        || matches!(word, "string" | "Bytes")
        || super::casts::scalar_word(word).is_some();
    known.then(|| Named {
        word: word.to_owned(),
        id,
    })
}

fn fields(tokens: &[Token], open: usize, names: &BTreeMap<&str, &str>) -> Vec<(String, FieldType)> {
    let named = |word: &str| named(word, names);
    let mut fields = Vec::new();
    let mut depth = 0usize;
    for index in open..tokens.len() {
        match tokens[index].kind {
            TokenKind::LBrace => depth += 1,
            TokenKind::RBrace => {
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
            TokenKind::Colon if depth == 1 => {
                let (Some(name), Some(ty)) = (word(tokens, index - 1), word(tokens, index + 1))
                else {
                    continue;
                };
                let ends = |index| {
                    at(tokens, index, &TokenKind::Comma) || at(tokens, index, &TokenKind::RBrace)
                };
                let list = ty == "Vec"
                    && at(tokens, index + 2, &TokenKind::Lt)
                    && at(tokens, index + 4, &TokenKind::Gt)
                    && ends(index + 5);
                let ty = match word(tokens, index + 3) {
                    Some(element) if list => named(element).map(FieldType::List),
                    _ if ends(index + 2) => named(ty).map(FieldType::One),
                    _ => continue,
                };
                fields.extend(ty.map(|ty| (name.to_owned(), ty)));
            }
            _ => {}
        }
    }
    fields
}

mod owners;
mod results;
mod shared_tuples;
mod views;

#[cfg(test)]
#[path = "project_records/tests.rs"]
mod tests;
