//! Which declared types of a Project own data, so that a parameter of an
//! imported one has a mode (`param_modes`).

use std::collections::{BTreeMap, BTreeSet};

use crate::lexer::{Token, TokenKind};

use super::{at, identity, word};

/// The name, identity and opening brace of each `record`, `variant` and
/// `class` without type parameters.
pub(super) fn declared(tokens: &[Token]) -> impl Iterator<Item = (&str, &str, usize)> {
    (7..tokens.len()).filter_map(move |open| {
        let opens = at(tokens, open, &TokenKind::LBrace)
            && matches!(word(tokens, open - 2), Some("record" | "variant" | "class"));
        let name = word(tokens, open - 1).filter(|_| opens)?;
        Some((name, identity(tokens, open - 7)?, open))
    })
}

/// What the declaration `name` mentions: `""` for data it owns, or else the
/// identity of another declared type. A declaration that names itself is a
/// recursive variant, whose values are copied.
pub(super) fn mentions(
    tokens: &[Token],
    open: usize,
    name: &str,
    names: &BTreeMap<&str, &str>,
) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    let mut depth = 0usize;
    for index in open..tokens.len() {
        match &tokens[index].kind {
            TokenKind::LBrace => depth += 1,
            TokenKind::RBrace => {
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
            TokenKind::Ident(word) if word == "fn" => break,
            // A field or case name is followed by `:` or `{`.
            TokenKind::Ident(mentioned)
                if !at(tokens, index + 1, &TokenKind::Colon)
                    && !at(tokens, index + 1, &TokenKind::LBrace) =>
            {
                if mentioned == name {
                    return BTreeSet::new();
                }
                if matches!(
                    mentioned.as_str(),
                    "string" | "Bytes" | "Vec" | "Map" | "Set" | "Box"
                ) {
                    found.insert(String::new());
                } else if let Some(id) = names.get(mentioned.as_str()) {
                    found.insert((*id).to_owned());
                }
            }
            _ => {}
        }
    }
    found
}

/// The identities of the types that own data, directly or through a field.
pub(super) fn owning(mentions: &BTreeMap<String, BTreeSet<String>>) -> BTreeSet<String> {
    let mut owning = BTreeSet::from([String::new()]);
    loop {
        let known = owning.len();
        for (id, mentioned) in mentions {
            if mentioned.iter().any(|id| owning.contains(id)) {
                owning.insert(id.clone());
            }
        }
        if owning.len() == known {
            return owning;
        }
    }
}
