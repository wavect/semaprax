//! What each occurrence of a name that owns a record asks for.

use std::collections::BTreeMap;

use super::{argument, collection, map, Binding, File};
use crate::lexer::{Token, TokenKind};

/// The methods that change a vector, a map or a set under a name.
pub(super) const CHANGING: [&str; 23] = [
    "push",
    "append",
    "add",
    "push_back",
    "pop",
    "pop_back",
    "clear",
    "sort",
    "sort_by",
    "sort_by_key",
    "reverse",
    "insert",
    "set",
    "put",
    "remove",
    "delete",
    "extend",
    "truncate",
    "swap",
    "retain",
    "dedup",
    "resize",
    "fill",
];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Use {
    /// The record itself.
    Whole,
    /// `name = value;`
    Assign,
    /// A read of the field at this position.
    Read(usize),
    /// A change of the field, and the token behind its place: an operator, or
    /// the `.` before a method. A loop over a map is one too, since it names
    /// what it visits.
    Change(usize, usize),
}

impl Use {
    pub(super) fn whole(self) -> bool {
        matches!(self, Use::Whole | Use::Assign)
    }
}

/// The uses of `binding` by their token. `None` where none needs the fields
/// under names of their own, and where the name is bound again.
pub(super) fn find(file: &File<'_>, binding: &Binding<'_>) -> Option<BTreeMap<usize, Use>> {
    let fields = file.records.get(binding.record)?;
    let mut uses = BTreeMap::new();
    let (mut changes, mut visits) = (false, false);
    for at in binding.from..binding.until {
        if file.word(at) != Some(binding.name)
            || crate::parser::list_chains::field(file.tokens, at)
            || file.is_before(at, &TokenKind::ColonColon)
        {
            continue;
        }
        let bound = matches!(
            file.word_before(at),
            Some("let" | "mut" | "for" | "own" | "borrow" | "fn")
        );
        let closed = file.is_before(at, &TokenKind::Pipe) || file.is(at + 1, &TokenKind::Pipe);
        if bound || closed {
            return None;
        }
        if file.is(at + 1, &TokenKind::Colon) {
            // The name of a field.
            continue;
        }
        let field = file
            .word(at + 2)
            .filter(|_| file.is(at + 1, &TokenKind::Dot) && !file.is(at + 3, &TokenKind::LParen))
            .and_then(|word| fields.iter().position(|field| field.name == word));
        let kind = match field {
            None if file.starts(at) && file.is(at + 1, &TokenKind::Eq) => {
                changes = true;
                Use::Assign
            }
            None => Use::Whole,
            Some(field) if map(fields[field].ty) && visited(file, at) => {
                visits = true;
                Use::Change(field, at + 3)
            }
            Some(field) => match change(file, at, fields[field].ty) {
                Some(after) => {
                    changes = true;
                    Use::Change(field, after)
                }
                None => Use::Read(field),
            },
        };
        uses.insert(at, kind);
    }
    let needed = if binding.plain.is_some() {
        changes
    } else if binding.changes {
        changes || visits
    } else {
        visits && !changes
    };
    needed.then_some(uses)
}

/// Whether a loop visits what starts at `at`.
fn visited(file: &File<'_>, at: usize) -> bool {
    file.word_before(at) == Some("in")
        && (file.is(at + 3, &TokenKind::LBrace) || file.is(at + 3, &TokenKind::Dot))
}

/// The token behind the place that starts at `at`, where the statement
/// changes it: `name.items[i].count += 1;` or `name.items.push(x);`.
pub(super) fn change(file: &File<'_>, at: usize, ty: &[Token]) -> Option<usize> {
    let mut ty = Some(ty);
    let mut after = at + 3;
    loop {
        if file.is(after, &TokenKind::LBracket) {
            ty = ty.and_then(|ty| argument(ty, &["Vec"]));
            after = file.next(after);
            continue;
        }
        let Some(word) = file
            .word(after + 1)
            .filter(|_| file.is(after, &TokenKind::Dot))
        else {
            break;
        };
        if file.is(after + 2, &TokenKind::LParen) {
            return (CHANGING.contains(&word) && ty.is_some_and(collection)).then_some(after);
        }
        ty = ty.and_then(|ty| file.field(ty, word));
        after += 2;
    }
    (file.starts(at) && file.assigns(after).is_some()).then_some(after)
}
