//! Variant cases whose values have no names (`docs/PATTERN-SUGAR-V1.md`):
//!
//! ```text
//! variant Token { Number(i64), Span(i64, i64) }
//!       variant Token { Number { value: i64 }, Span { first: i64, second: i64 } }
//! Token::Number(3)                Token::Number { value: 3 }
//! Token::Span(a, _) => …          Token::Span { first: a, second: _part1 } => …
//! Token::Symbol('(') => …         Token::Symbol { value: _part1 } if _part1 == '(' => …
//! Token::Symbol('+' | '-') => …   … if (_part1 == '+' || _part1 == '-') => …
//! ```
//!
//! Rewritten in the token stream before parsing. A list that is no list of
//! types, or another number of values, keeps its tokens and its refusal.

use std::collections::{BTreeMap, BTreeSet};

use super::assertions::{is, word};
use crate::lexer::{Token, TokenKind};

/// The tag and payload words of a local variant, starting at its opening
/// brace. Map rows and growing vectors must agree with HIR's `variant_cases`.
pub(super) fn vector_words(tokens: &[Token], open: usize, name: &str) -> Option<u64> {
    if !crate::hir::copy_record_collection::VARIANT_ROWS {
        return None;
    }
    let (mut depth, mut scalars) = (1usize, 0u64);
    for index in open + 1..tokens.len() {
        match tokens[index].kind {
            TokenKind::LBrace => depth += 1,
            TokenKind::RBrace => {
                depth -= 1;
                if depth == 0 {
                    let words = scalars + 1;
                    return (words <= crate::hir::copy_record_collection::MAX_FIELDS as u64)
                        .then_some(words);
                }
            }
            TokenKind::Colon => {
                let ends = matches!(
                    tokens.get(index + 2).map(|token| &token.kind),
                    Some(TokenKind::Comma | TokenKind::RBrace)
                );
                match word(tokens, index + 1) {
                    // A scalar, or a node of the variant itself.
                    Some(ty) if ends && (super::casts::scalar_word(ty).is_some() || ty == name) => {
                        scalars += 1
                    }
                    _ => return None,
                }
            }
            TokenKind::Eof => return None,
            _ => {}
        }
    }
    None
}

/// The field of a case with one value.
const ONE: [&str; 1] = ["value"];
/// The fields of a case with more, as in a tuple.
const MORE: [&str; 4] = ["first", "second", "third", "fourth"];

fn fields(count: usize) -> Option<&'static [&'static str]> {
    match count {
        1 => Some(&ONE),
        2..=4 => Some(&MORE[..count]),
        _ => None,
    }
}

/// `vec![…]` is the list `[…]`. No name `vec` stands before `![`. An empty
/// collection of other languages is the one of this language: `Vec::new()` is
/// `[]`, `Map::new()` and the whole value `{}` are `map_new()`, and
/// `String::new()` is `""`. `{}` is a value behind `=`, in a field, as an
/// argument and behind `return`, where no block stands.
pub(super) fn plain_lists(tokens: Vec<Token>) -> Vec<Token> {
    let declared: BTreeSet<&str> = (1..tokens.len())
        .filter(|at| {
            matches!(
                word(&tokens, at - 1),
                Some("record" | "class" | "variant" | "resource")
            )
        })
        .filter_map(|at| word(&tokens, at))
        .collect();
    let mut dropped = BTreeSet::new();
    let mut changed: Vec<(usize, TokenKind)> = Vec::new();
    for at in 0..tokens.len() {
        let is = |offset: usize, kind: &TokenKind| is(&tokens, at + offset, kind);
        let ends = |kinds: &[TokenKind]| kinds.iter().any(|kind| is(3, kind));
        if is(1, &TokenKind::LBrace)
            && is(2, &TokenKind::RBrace)
            && match &tokens[at].kind {
                TokenKind::Eq => ends(&[TokenKind::Semicolon]),
                TokenKind::Colon => ends(&[TokenKind::Comma, TokenKind::RBrace]),
                TokenKind::LParen | TokenKind::Comma => {
                    ends(&[TokenKind::Comma, TokenKind::RParen])
                }
                TokenKind::Ident(word) => word == "return" && ends(&[TokenKind::Semicolon]),
                _ => false,
            }
        {
            // Three tokens stand for two, so the first stays and the braces
            // hold the call: the name shares the place of the `{`.
            changed.push((at + 1, TokenKind::Ident("map_new".to_owned())));
            changed.push((at + 2, TokenKind::RParen));
            continue;
        }
        let Some(name) = word(&tokens, at) else {
            continue;
        };
        if name == "vec" && is(1, &TokenKind::Bang) && is(2, &TokenKind::LBracket) {
            dropped.extend([at, at + 1]);
            continue;
        }
        if !matches!(name, "Vec" | "Map" | "HashMap" | "BTreeMap" | "String")
            || declared.contains(name)
            || !is(1, &TokenKind::ColonColon)
            || word(&tokens, at + 2) != Some("new")
            || !is(3, &TokenKind::LParen)
            || !is(4, &TokenKind::RParen)
        {
            continue;
        }
        match name {
            "Vec" => {
                dropped.extend([at, at + 1, at + 2]);
                changed.push((at + 3, TokenKind::LBracket));
                changed.push((at + 4, TokenKind::RBracket));
            }
            "String" => {
                dropped.extend([at + 1, at + 2, at + 3, at + 4]);
                changed.push((at, TokenKind::String(String::new())));
            }
            _ => {
                dropped.extend([at + 1, at + 2]);
                changed.push((at, TokenKind::Ident("map_new".to_owned())));
            }
        }
    }
    if dropped.is_empty() && changed.is_empty() {
        return tokens;
    }
    let mut kept = Vec::with_capacity(tokens.len() + 1);
    for (at, mut token) in tokens.into_iter().enumerate() {
        if dropped.contains(&at) {
            continue;
        }
        if let Some((_, kind)) = changed.iter().find(|(place, _)| *place == at) {
            token.kind = kind.clone();
        }
        let braces = token.kind == TokenKind::RParen
            && kept.last().is_some_and(
                |last: &Token| matches!(&last.kind, TokenKind::Ident(name) if name == "map_new"),
            );
        if braces {
            kept.push(Token {
                kind: TokenKind::LParen,
                span: token.span,
            });
        }
        kept.push(token);
    }
    kept
}

/// The `)` of the `(` at `open`, and the start of each part between its commas.
/// Between types a comma inside `<…>` splits nothing.
fn parts(tokens: &[Token], open: usize, types: bool) -> Option<(usize, Vec<usize>)> {
    let (mut depth, mut angles) = (0usize, 0usize);
    let mut starts = vec![open + 1];
    for (index, token) in tokens.iter().enumerate().skip(open) {
        match token.kind {
            TokenKind::LParen | TokenKind::LBracket | TokenKind::LBrace => depth += 1,
            TokenKind::RParen | TokenKind::RBracket | TokenKind::RBrace => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    // A comma may stand behind the last part.
                    if starts.last() == Some(&index) && starts.len() > 1 {
                        starts.pop();
                    }
                    return (index > open + 1).then_some((index, starts));
                }
            }
            TokenKind::Lt if types => angles += 1,
            TokenKind::Gt if types => angles = angles.saturating_sub(1),
            TokenKind::Comma if depth == 1 && angles == 0 => starts.push(index + 1),
            TokenKind::Colon | TokenKind::Semicolon if types && depth == 1 => return None,
            TokenKind::Eof => return None,
            _ => {}
        }
    }
    None
}

/// The name of a value and the tokens of the literals it may equal.
type Test = (String, Vec<Vec<TokenKind>>);

/// What becomes of the tokens of every list.
#[derive(Default)]
struct Edits {
    /// The names to write in front of a token, each with its `:`.
    named: BTreeMap<usize, &'static str>,
    /// The identity to write in front of that name.
    ids: BTreeMap<usize, String>,
    opens: BTreeSet<usize>,
    /// The `)` that closes a list, with the tests of its literals.
    closes: BTreeMap<usize, Vec<Test>>,
    /// A token that a new name replaces.
    hidden: BTreeMap<usize, String>,
    /// The rest of the literals that a new name replaces.
    dropped: BTreeSet<usize>,
    /// The `if` of an arm whose literals are tested first, and its `=>`: the
    /// condition between them is put in parentheses.
    joins: BTreeSet<usize>,
    ends: BTreeSet<usize>,
}

/// The identity that the source writes in front of the case at `name`.
fn identity(tokens: &[Token], name: usize) -> Option<&str> {
    let at = name.checked_sub(5)?;
    let TokenKind::String(id) = &tokens[at + 3].kind else {
        return None;
    };
    (tokens[at].kind == TokenKind::At && word(tokens, at + 1) == Some("id")).then_some(id.as_str())
}

/// The cases with unnamed values, with their number.
fn cases(tokens: &[Token], edits: &mut Edits) -> BTreeMap<(String, String), usize> {
    let mut found = BTreeMap::new();
    for at in 0..tokens.len() {
        if word(tokens, at) != Some("variant") {
            continue;
        }
        let Some(owner) = word(tokens, at + 1) else {
            continue;
        };
        // `variant Name<T, U> {`
        let open = (at + 2..tokens.len()).find(|index| {
            !matches!(
                tokens[*index].kind,
                TokenKind::Lt | TokenKind::Gt | TokenKind::Comma | TokenKind::Ident(_)
            )
        });
        let Some(open) = open.filter(|open| is(tokens, *open, &TokenKind::LBrace)) else {
            continue;
        };
        let mut index = open + 1;
        let mut depth = 1usize;
        while depth > 0 && index < tokens.len() {
            match &tokens[index].kind {
                TokenKind::Ident(case)
                    if depth == 1
                        && is(tokens, index + 1, &TokenKind::LParen)
                        && !is(tokens, index - 1, &TokenKind::At) =>
                {
                    let list = parts(tokens, index + 1, true);
                    let list = list.and_then(|(close, starts)| {
                        Some((close, fields(starts.len())?.iter().zip(starts)))
                    });
                    if let Some((close, named)) = list {
                        let mut count = 0;
                        let id = identity(tokens, index);
                        for (name, start) in named {
                            if let Some(id) = id {
                                edits.ids.insert(start, format!("{id}.{name}"));
                            }
                            edits.named.insert(start, *name);
                            count += 1;
                        }
                        edits.opens.insert(index + 1);
                        edits.closes.insert(close, Vec::new());
                        found.insert((owner.to_owned(), case.clone()), count);
                        index = close;
                    }
                }
                TokenKind::LParen | TokenKind::LBracket | TokenKind::LBrace => depth += 1,
                TokenKind::RParen | TokenKind::RBracket | TokenKind::RBrace => depth -= 1,
                _ => {}
            }
            index += 1;
        }
    }
    found
}

fn literal(kind: &TokenKind) -> bool {
    match kind {
        TokenKind::Ident(word) => matches!(word.as_str(), "true" | "false"),
        TokenKind::Int(_)
        | TokenKind::Int32(_)
        | TokenKind::Uint8(_)
        | TokenKind::Usize(_)
        | TokenKind::Char(_) => true,
        _ => false,
    }
}

/// The literals, divided by `|`, that are the whole part at `start`, and the
/// token after them.
fn tested(tokens: &[Token], start: usize) -> Option<(usize, Vec<Vec<TokenKind>>)> {
    let mut found = Vec::new();
    let mut at = start;
    loop {
        let mut value = Vec::new();
        if is(tokens, at, &TokenKind::Minus) {
            value.push(TokenKind::Minus);
            at += 1;
        }
        let kind = &tokens.get(at)?.kind;
        if !literal(kind) {
            return None;
        }
        value.push(kind.clone());
        found.push(value);
        at += 1;
        match tokens.get(at)?.kind {
            TokenKind::Pipe => at += 1,
            TokenKind::Comma | TokenKind::RParen => return Some((at, found)),
            _ => return None,
        }
    }
}

/// The `=>` that ends the condition of an arm, which starts at `from`.
fn arrow(tokens: &[Token], from: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (index, token) in tokens.iter().enumerate().skip(from) {
        match token.kind {
            TokenKind::LParen | TokenKind::LBracket | TokenKind::LBrace => depth += 1,
            TokenKind::RParen | TokenKind::RBracket | TokenKind::RBrace => {
                depth = depth.checked_sub(1)?;
            }
            TokenKind::FatArrow if depth == 0 => return Some(index),
            TokenKind::Semicolon if depth == 0 => return None,
            _ => {}
        }
    }
    None
}

pub(super) fn normalize(tokens: Vec<Token>) -> Vec<Token> {
    let mut edits = Edits::default();
    let cases = cases(&tokens, &mut edits);
    if cases.is_empty() {
        return tokens;
    }
    // `_part1` is a name of the file only where its explicit text was kept.
    let mut taken = tokens
        .iter()
        .filter_map(|token| match &token.kind {
            TokenKind::Ident(name) => name.strip_prefix("_part")?.parse::<usize>().ok(),
            _ => None,
        })
        .max()
        .unwrap_or(0);
    let mut fresh = || {
        taken += 1;
        format!("_part{taken}")
    };
    for at in 0..tokens.len() {
        let (Some(owner), Some(case)) = (word(&tokens, at), word(&tokens, at + 2)) else {
            continue;
        };
        if !is(&tokens, at + 1, &TokenKind::ColonColon) || !is(&tokens, at + 3, &TokenKind::LParen)
        {
            continue;
        }
        let Some(count) = cases.get(&(owner.to_owned(), case.to_owned())) else {
            continue;
        };
        let Some((close, starts)) = parts(&tokens, at + 3, false) else {
            continue;
        };
        let Some(names) = fields(*count).filter(|_| starts.len() == *count) else {
            continue;
        };
        // A pattern stands before `=>`, a condition of its arm, or the `=` of
        // `let`; a value never does.
        let guarded = word(&tokens, close + 1) == Some("if");
        let pattern = guarded
            || is(&tokens, close + 1, &TokenKind::FatArrow)
            || is(&tokens, close + 1, &TokenKind::Eq);
        let end = if guarded {
            arrow(&tokens, close + 2)
        } else {
            None
        };
        if guarded && end.is_none() {
            continue;
        }
        let mut tests = Vec::new();
        for (name, start) in names.iter().zip(starts) {
            edits.named.insert(start, *name);
            if !pattern {
                continue;
            }
            if word(&tokens, start) == Some("_") {
                edits.hidden.insert(start, fresh());
            } else if let Some((after, values)) =
                tested(&tokens, start).filter(|_| !is(&tokens, close + 1, &TokenKind::Eq))
            {
                let name = fresh();
                edits.hidden.insert(start, name.clone());
                edits.dropped.extend(start + 1..after);
                tests.push((name, values));
            }
        }
        if let Some(end) = end.filter(|_| !tests.is_empty()) {
            edits.joins.insert(close + 1);
            edits.ends.insert(end);
        }
        edits.opens.insert(at + 3);
        edits.closes.insert(close, tests);
    }
    let mut output = Vec::with_capacity(tokens.len() + 3 * edits.named.len());
    for (index, token) in tokens.into_iter().enumerate() {
        let span = token.span;
        let mut put = |kind| output.push(Token { kind, span });
        if edits.joins.contains(&index) {
            put(TokenKind::AndAnd);
            put(TokenKind::LParen);
            continue;
        }
        if edits.ends.contains(&index) {
            put(TokenKind::RParen);
        }
        if let Some(id) = edits.ids.remove(&index) {
            for kind in [
                TokenKind::At,
                TokenKind::Ident("id".to_owned()),
                TokenKind::LParen,
                TokenKind::String(id),
                TokenKind::RParen,
            ] {
                put(kind);
            }
        }
        if let Some(name) = edits.named.get(&index) {
            put(TokenKind::Ident((*name).to_owned()));
            put(TokenKind::Colon);
        }
        if edits.dropped.contains(&index) {
            continue;
        }
        if edits.opens.contains(&index) {
            put(TokenKind::LBrace);
        } else if let Some(name) = edits.hidden.remove(&index) {
            put(TokenKind::Ident(name));
        } else if let Some(tests) = edits.closes.remove(&index) {
            put(TokenKind::RBrace);
            for (at, (name, values)) in tests.into_iter().enumerate() {
                put(match at {
                    0 => TokenKind::Ident("if".to_owned()),
                    _ => TokenKind::AndAnd,
                });
                let several = values.len() > 1;
                if several {
                    put(TokenKind::LParen);
                }
                for (at, value) in values.into_iter().enumerate() {
                    if at > 0 {
                        put(TokenKind::OrOr);
                    }
                    put(TokenKind::Ident(name.clone()));
                    put(TokenKind::EqEq);
                    value.into_iter().for_each(&mut put);
                }
                if several {
                    put(TokenKind::RParen);
                }
            }
        } else {
            put(token.kind);
        }
    }
    output
}
