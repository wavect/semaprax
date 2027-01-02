//! Which parameters of the functions of a Project take a text by view, so that
//! a call in another file lends its text as a call in the same file does:
//! `replace_all("a-b", "-", "+")` prints `replace_all(str"a-b", str"-", str"+")`.

use std::collections::{BTreeMap, BTreeSet};

use crate::lexer::{Token, TokenKind};

use super::{at, imports, word};

/// For each parameter of a function whether it is a `str`.
pub(super) type Views = BTreeMap<String, Vec<bool>>;

/// The functions of `tokens` with a `str` parameter, by their identity.
pub(super) fn declared(tokens: &[Token], views: &mut Views) {
    let mut id = None;
    for index in 0..tokens.len() {
        match &tokens[index].kind {
            TokenKind::At if super::identity(tokens, index).is_some() => {
                id = super::identity(tokens, index);
            }
            // The identity of a field or of another declaration.
            TokenKind::LBrace | TokenKind::RBrace | TokenKind::Semicolon | TokenKind::Comma => {
                id = None;
            }
            TokenKind::Ident(text) if text == "fn" => {
                let Some(id) = id.take() else { continue };
                let views_here = parameters(tokens, index);
                if views_here.contains(&true) {
                    views.insert(id.to_owned(), views_here);
                }
            }
            _ => {}
        }
    }
}

/// The parameters of the function whose `fn` is at `start`.
fn parameters(tokens: &[Token], start: usize) -> Vec<bool> {
    let mut found = Vec::new();
    let (mut depth, mut angles) = (0usize, 0usize);
    for index in start..tokens.len() {
        match tokens[index].kind {
            TokenKind::LParen => depth += 1,
            TokenKind::RParen if depth <= 1 => break,
            TokenKind::RParen => depth -= 1,
            TokenKind::Lt => angles += 1,
            TokenKind::Gt => angles = angles.saturating_sub(1),
            TokenKind::Colon if depth == 1 && angles == 0 => {
                let ty = index + 1 + usize::from(word(tokens, index + 1) == Some("borrow"));
                let ends =
                    at(tokens, ty + 1, &TokenKind::Comma) || at(tokens, ty + 1, &TokenKind::RParen);
                found.push(ends && word(tokens, ty) == Some("str"));
            }
            TokenKind::LBrace | TokenKind::Semicolon => break,
            _ => {}
        }
    }
    found
}

/// Adds the `wanted` functions of `std.*`, with the scalars they return. Their
/// files are in the compiler, so no manifest lists them.
pub(super) fn bundled(
    wanted: &BTreeSet<String>,
    views: &mut Views,
    results: &mut super::results::Results,
) {
    if wanted.is_empty() {
        return;
    }
    for source in crate::project::standard_dependencies::bundled_sources() {
        if !wanted
            .iter()
            .any(|id| source.contains(&format!("@id(\"{id}\")")))
        {
            continue;
        }
        if let Ok(tokens) = crate::lexer::lex(source, "") {
            let mut found = Views::new();
            declared(&tokens, &mut found);
            found.retain(|id, _| wanted.contains(id));
            views.extend(found);
            let mut found = super::results::Results::new();
            super::results::declared(&tokens, &BTreeMap::new(), &mut found);
            found.retain(|id, _| wanted.contains(id));
            results.extend(found);
        }
    }
}

/// The identities of `std.*` functions that a file imports.
pub(super) fn wanted(tokens: &[Token], wanted: &mut BTreeSet<String>) {
    wanted.extend(
        imports(tokens, "function")
            .map(|(_, id)| id)
            .filter(|id| id.starts_with("std."))
            .map(str::to_owned),
    );
}
