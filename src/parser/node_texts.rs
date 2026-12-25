//! Texts in the nodes of recursive variants (`docs/RECURSIVE-VARIANTS-V1.md`):
//!
//! ```text
//! variant Table { End, Entry { key: string, next: Table } }
//! Table::Entry { key, next } => if key == wanted { … }     key is a str
//! ```
//!
//! The node store owns such a text, so the field is a `str` in the tree, and so
//! is the name that an arm gives it. `fmt` prints the field as `string`.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use super::assertions::{is, word};
use super::Parser;
use crate::ast::{MatchPattern, Program, Type, TypeDeclarationKind};
use crate::lexer::{Token, TokenKind};

/// Variant, case and field of each text.
pub(super) type NodeTexts = BTreeSet<(String, String, String)>;

/// The fields that one word types, of the variant whose `{` is at `open`: the
/// case, the field and the type.
fn fields(tokens: &[Token], open: usize) -> Vec<[&str; 3]> {
    let mut found = Vec::new();
    let mut case = None;
    let mut depth = 0usize;
    for (index, token) in tokens.iter().enumerate().skip(open) {
        match token.kind {
            TokenKind::LBrace => {
                if depth == 1 {
                    case = word(tokens, index - 1);
                }
                depth += 1;
            }
            TokenKind::RBrace => {
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
            TokenKind::Colon if depth == 2 => {
                let one = is(tokens, index + 2, &TokenKind::Comma)
                    || is(tokens, index + 2, &TokenKind::RBrace);
                let names = (case, word(tokens, index - 1), word(tokens, index + 1));
                if let (true, (Some(case), Some(field), Some(ty))) = (one, names) {
                    found.push([case, field, ty]);
                }
            }
            _ => {}
        }
    }
    found
}

/// The texts in the recursive variants that `tokens` declare.
pub(super) fn inventory(tokens: &[Token]) -> NodeTexts {
    let mut variants = BTreeMap::new();
    for at in 0..tokens.len() {
        if word(tokens, at) != Some("variant") || !is(tokens, at + 2, &TokenKind::LBrace) {
            continue;
        }
        if let Some(name) = word(tokens, at + 1) {
            variants
                .entry(name)
                .or_insert_with(|| fields(tokens, at + 2));
        }
    }
    let mut texts = NodeTexts::new();
    for (name, own) in &variants {
        if !own.iter().any(|[_, _, ty]| *ty == "string") {
            continue;
        }
        let mut seen = BTreeSet::new();
        let mut pending = vec![*name];
        while let Some(next) = pending.pop() {
            for [_, _, ty] in variants.get(next).into_iter().flatten() {
                if seen.insert(*ty) {
                    pending.push(*ty);
                }
            }
        }
        if !seen.contains(name) {
            continue;
        }
        for [case, field, ty] in own {
            if *ty == "string" {
                texts.insert(((*name).to_owned(), (*case).to_owned(), (*field).to_owned()));
            }
        }
    }
    texts
}

/// Reads the `string` fields of recursive variants as `str`.
pub(super) fn declare(program: &mut Program) {
    let holds = |kind: &TypeDeclarationKind| {
        matches!(kind, TypeDeclarationKind::Variant { cases }
            if cases.iter().flat_map(|case| &case.fields).any(|field| field.ty == Type::String))
    };
    if !program.types.iter().any(|item| holds(&item.kind)) {
        return;
    }
    let recursive: BTreeSet<String> = {
        let mut known = HashMap::new();
        for item in &program.types {
            known.entry(item.name.as_str()).or_insert(item);
        }
        let candidates = program.types.iter().filter(|item| holds(&item.kind));
        candidates
            .filter(|item| {
                let ty = Type::Named {
                    name: item.name.clone(),
                    arguments: Vec::new(),
                };
                crate::recursive_variants::ast_is_recursive(|name| known.get(name).copied(), &ty)
            })
            .map(|item| item.name.clone())
            .collect()
    };
    for item in &mut program.types {
        if !recursive.contains(&item.name) {
            continue;
        }
        if let TypeDeclarationKind::Variant { cases } = &mut item.kind {
            for field in cases.iter_mut().flat_map(|case| &mut case.fields) {
                if field.ty == Type::String {
                    field.ty = Type::Str;
                }
            }
        }
    }
}

impl Parser {
    /// The names of `pattern` that are texts of a node.
    pub(super) fn node_texts(&self, pattern: &MatchPattern) -> Vec<String> {
        let MatchPattern::Variant {
            type_name,
            case_name,
            fields,
            ..
        } = pattern
        else {
            return Vec::new();
        };
        if self.strings.node_texts.is_empty() {
            return Vec::new();
        }
        fields
            .iter()
            .filter(|field| field.binding != "_")
            .filter(|field| {
                let key = (type_name.clone(), case_name.clone(), field.name.clone());
                self.strings.node_texts.contains(&key)
            })
            .map(|field| field.binding.clone())
            .collect()
    }
}
