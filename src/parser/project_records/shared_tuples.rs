//! One record for a tuple that a function hands to another file of a Project.
//!
//! Each file declares the records of its own tuples, so `(i64, string)` of a
//! function and `(i64, string)` of a caller in another file would be two types.
//! Where a file imports a function whose signature shows a tuple, `semaprax
//! fmt` lets one of the files declare the record and the others import it:
//! `use type @id("a.tuple_i64_string") from a as TupleI64String;`. The one that
//! declares it imports none of the others, so no import closes a circle.
//!
//! A record that a person named or gave another identity stays as it is, and so
//! does a tuple that holds a variant of its file.

use std::collections::{BTreeMap, BTreeSet};

use crate::ast::{ModuleUse, ModuleUseKind, Program, Span};
use crate::lexer::{Token, TokenKind};

use super::super::tuples::{is_name, record_id, shared_name};
use super::{at, identity, word};

/// `use function` or another `use` of one file.
struct Use {
    function: bool,
    id: String,
    module: String,
    alias: String,
}

/// A function that another file can import.
struct Shown {
    /// The tuple records in its signature.
    names: BTreeSet<String>,
    /// The tuple record that it returns.
    result: Option<String>,
}

/// What one file says about tuples.
struct File {
    module: String,
    uses: Vec<Use>,
    functions: BTreeMap<String, Shown>,
    /// The tuple names that a declaration of a person has here.
    named: BTreeSet<String>,
}

/// A record that a file imports in place of its own.
#[derive(Clone, Debug)]
struct Share {
    name: String,
    /// The identity of the one declaration, and its module.
    id: String,
    module: String,
    /// The identities of the declarations that it replaces.
    replaced: BTreeSet<String>,
}

#[derive(Clone, Debug, Default)]
pub(super) struct SharedTuples {
    /// What each module imports.
    shares: BTreeMap<String, Vec<Share>>,
    /// The tuple record that a function returns, by the function's identity.
    results: BTreeMap<String, String>,
}

/// The files of a Project, read one after the other.
#[derive(Default)]
pub(super) struct Files(Vec<File>);

impl Files {
    pub(super) fn add(&mut self, tokens: &[Token]) {
        // From here a tuple type is the name of its record.
        let (tokens, _) = super::super::tuples::normalize(tokens.to_vec());
        let Some(module) = module_of(&tokens) else {
            return;
        };
        self.0.push(File {
            named: named(&tokens, &module),
            uses: uses(&tokens),
            functions: functions(&tokens),
            module,
        });
    }

    pub(super) fn shared(self) -> SharedTuples {
        let results = self
            .0
            .iter()
            .flat_map(|file| &file.functions)
            .filter_map(|(id, shown)| Some((id.clone(), shown.result.clone()?)))
            .collect();
        SharedTuples {
            shares: shares(&self.0),
            results,
        }
    }
}

impl SharedTuples {
    /// The tuple record that the function `id` returns.
    pub(super) fn result(&self, id: &str) -> Option<&String> {
        self.results.get(id)
    }

    /// Import the records that `program` shares instead of declaring them.
    pub(super) fn apply(&self, program: &mut Program) {
        for share in self.shares.get(&program.module).into_iter().flatten() {
            let own = record_id(&program.module, &share.name);
            program
                .types
                .retain(|item| item.name != share.name || item.stable_id != own);
            let existing = program.module_uses.iter_mut().find(|import| {
                import.kind == ModuleUseKind::Type
                    && (import.persistent_id == share.id
                        || share.replaced.contains(&import.persistent_id))
            });
            if let Some(import) = existing {
                import.persistent_id.clone_from(&share.id);
                import.target_module.clone_from(&share.module);
                continue;
            }
            // An empty span: it has no source text, so comments never attach
            // to it. No other item starts inside of an import.
            let span = program.module_uses.last().map_or(
                Span {
                    start: 0,
                    end: 0,
                    line: 1,
                    column: 1,
                },
                |last| Span {
                    start: last.span.start + 1,
                    end: last.span.start + 1,
                    ..last.span
                },
            );
            program.module_uses.push(ModuleUse {
                kind: ModuleUseKind::Type,
                persistent_id: share.id.clone(),
                target_module: share.module.clone(),
                alias: share.name.clone(),
                span,
            });
        }
    }
}

/// The words of a dotted name.
fn path(tokens: &[Token]) -> String {
    let words: Vec<&str> = (0..tokens.len())
        .filter_map(|index| word(tokens, index))
        .collect();
    words.join(".")
}

fn module_of(tokens: &[Token]) -> Option<String> {
    if word(tokens, 0) != Some("module") {
        return None;
    }
    let end = tokens
        .iter()
        .position(|token| token.kind == TokenKind::Semicolon)?;
    Some(path(&tokens[1..end]))
}

/// Each `use kind @id("…") from module as Name;`.
fn uses(tokens: &[Token]) -> Vec<Use> {
    let mut found = Vec::new();
    for index in 0..tokens.len() {
        if word(tokens, index) != Some("use") || word(tokens, index + 7) != Some("from") {
            continue;
        }
        let Some(id) = identity(tokens, index + 2) else {
            continue;
        };
        let end = (index + 8..tokens.len()).find(|end| at(tokens, *end, &TokenKind::Semicolon));
        let Some(end) = end.filter(|end| *end >= index + 11) else {
            continue;
        };
        let Some(alias) = word(tokens, end - 1) else {
            continue;
        };
        found.push(Use {
            function: word(tokens, index + 1) == Some("function"),
            id: id.to_owned(),
            module: path(&tokens[index + 8..end - 2]),
            alias: alias.to_owned(),
        });
    }
    found
}

/// The tuple names that the file gives to a type which is not the record that
/// the compiler would declare.
fn named(tokens: &[Token], module: &str) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    for index in 0..tokens.len() {
        if !matches!(
            word(tokens, index),
            Some("record" | "variant" | "class" | "resource" | "protocol")
        ) {
            continue;
        }
        let Some(name) = word(tokens, index + 1).filter(|name| is_name(name)) else {
            continue;
        };
        let id = index
            .checked_sub(5)
            .and_then(|start| identity(tokens, start));
        if id != Some(record_id(module, name).as_str()) {
            found.insert(name.to_owned());
        }
    }
    found
}

/// The functions with an identity and a tuple in their signature.
fn functions(tokens: &[Token]) -> BTreeMap<String, Shown> {
    let mut found = BTreeMap::new();
    let mut id = None;
    for index in 0..tokens.len() {
        match &tokens[index].kind {
            TokenKind::At => id = identity(tokens, index).or(id),
            // The identity of a field or of another declaration.
            TokenKind::LBrace | TokenKind::RBrace | TokenKind::Semicolon | TokenKind::Comma => {
                id = None;
            }
            TokenKind::Ident(text) if text == "fn" => {
                let Some(id) = id.take() else { continue };
                let shown = signature(tokens, index);
                if !shown.names.is_empty() {
                    found.insert(id.to_owned(), shown);
                }
            }
            _ => {}
        }
    }
    found
}

/// The tuples in the signature of the function whose `fn` is at `start`.
fn signature(tokens: &[Token], start: usize) -> Shown {
    let mut shown = Shown {
        names: BTreeSet::new(),
        result: None,
    };
    let mut depth = 0usize;
    for index in start..tokens.len() {
        match &tokens[index].kind {
            TokenKind::LParen => depth += 1,
            TokenKind::RParen => depth = depth.saturating_sub(1),
            TokenKind::LBrace | TokenKind::Semicolon => break,
            TokenKind::Arrow if depth == 0 && shown.result.is_none() => {
                shown.result = word(tokens, index + 1)
                    .filter(|name| is_name(name))
                    .map(str::to_owned);
            }
            TokenKind::Ident(name) if is_name(name) => {
                shown.names.insert(name.clone());
            }
            _ => {}
        }
    }
    shown
}

/// The files in an order in which each stands behind those that it imports, or
/// `None` where imports form a circle.
fn ordered(files: &[File], indices: &BTreeMap<&str, usize>) -> Option<Vec<usize>> {
    let providers: Vec<BTreeSet<usize>> = files
        .iter()
        .map(|file| {
            file.uses
                .iter()
                .filter_map(|import| indices.get(import.module.as_str()).copied())
                .collect()
        })
        .collect();
    let mut order = Vec::with_capacity(files.len());
    let mut settled = BTreeSet::new();
    while order.len() < files.len() {
        let next = (0..files.len())
            .find(|index| !settled.contains(index) && providers[*index].is_subset(&settled))?;
        settled.insert(next);
        order.push(next);
    }
    Some(order)
}

/// For each module the records that it imports.
fn shares(files: &[File]) -> BTreeMap<String, Vec<Share>> {
    let mut found: BTreeMap<String, Vec<Share>> = BTreeMap::new();
    let names: BTreeSet<&String> = files
        .iter()
        .flat_map(|file| file.functions.values())
        .flat_map(|shown| &shown.names)
        .filter(|name| shared_name(name))
        .collect();
    let indices: BTreeMap<&str, usize> = files
        .iter()
        .enumerate()
        .map(|(index, file)| (file.module.as_str(), index))
        .collect();
    if names.is_empty() || indices.len() != files.len() {
        return found;
    }
    let Some(order) = ordered(files, &indices) else {
        return found;
    };
    for name in names {
        let links = links(files, &indices, name);
        let mut taken = BTreeSet::new();
        for first in &order {
            // The first file of a group in the order imports none of the
            // others, not even through one that stands between them.
            let mut group = BTreeSet::from([*first]);
            let mut pending = vec![*first];
            while let Some(index) = pending.pop() {
                for (left, right) in &links {
                    for (from, to) in [(left, right), (right, left)] {
                        if *from == index && group.insert(*to) {
                            pending.push(*to);
                        }
                    }
                }
            }
            if group.len() < 2 || !taken.is_disjoint(&group) {
                continue;
            }
            taken.extend(group.iter().copied());
            if group.iter().any(|index| own_meaning(&files[*index], name)) {
                continue;
            }
            let module = &files[*first].module;
            for index in group.iter().filter(|index| *index != first) {
                found
                    .entry(files[*index].module.clone())
                    .or_default()
                    .push(Share {
                        name: name.clone(),
                        id: record_id(module, name),
                        module: module.clone(),
                        replaced: group
                            .iter()
                            .map(|index| record_id(&files[*index].module, name))
                            .collect(),
                    });
            }
        }
    }
    found
}

/// The pairs of files of which one shows the other the tuple record `name`.
fn links(files: &[File], indices: &BTreeMap<&str, usize>, name: &str) -> Vec<(usize, usize)> {
    let mut found = Vec::new();
    for (index, file) in files.iter().enumerate() {
        for import in &file.uses {
            let Some(provider) = indices.get(import.module.as_str()).copied() else {
                continue;
            };
            let shows = if import.function {
                files[provider]
                    .functions
                    .get(&import.id)
                    .is_some_and(|shown| shown.names.contains(name))
            } else {
                import.id == record_id(&import.module, name)
            };
            if shows {
                found.push((provider, index));
            }
        }
    }
    found
}

/// Whether `name` means a type of its own in `file`, or the shared record has
/// another name there.
fn own_meaning(file: &File, name: &str) -> bool {
    file.named.contains(name)
        || file.uses.iter().any(|import| {
            !import.function
                && (import.alias == name) != (import.id == record_id(&import.module, name))
        })
}
