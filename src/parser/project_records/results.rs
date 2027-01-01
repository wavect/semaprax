//! What the functions of a Project return, so that a value of a template in
//! another file prints as it does in the same file:
//! `string_format("{}", solve(a).rcond)` (#4078).

use std::collections::BTreeMap;

use crate::lexer::{Token, TokenKind};

use super::{at, identity, named, word, Named};

/// The result of a function that one word types.
pub(super) type Results = BTreeMap<String, Named>;

/// The functions of `tokens` whose result one word spells, by their identity.
/// `names` are the records that this file knows. A generic function is none.
pub(super) fn declared(tokens: &[Token], names: &BTreeMap<&str, &str>, results: &mut Results) {
    let mut id = None;
    for index in 0..tokens.len() {
        match &tokens[index].kind {
            TokenKind::At if identity(tokens, index).is_some() => id = identity(tokens, index),
            // The identity of a field or of another declaration.
            TokenKind::LBrace | TokenKind::RBrace | TokenKind::Semicolon | TokenKind::Comma => {
                id = None;
            }
            TokenKind::Ident(text) if text == "fn" => {
                let Some(id) = id.take() else { continue };
                let result = super::super::string_plus::result_type(tokens, index + 2);
                let Some(result) = result else { continue };
                let longer = [TokenKind::Lt, TokenKind::Dot, TokenKind::LParen]
                    .iter()
                    .any(|kind| at(tokens, result + 1, kind));
                let found = word(tokens, result).filter(|_| !longer);
                if let Some(found) = found.and_then(|word| named(word, names)) {
                    results.insert(id.to_owned(), found);
                }
            }
            _ => {}
        }
    }
}
