//! `forall i in a..b: p` and `exists x in items: p`, rewritten in the token
//! stream before parsing ([`crate::ast::quantifiers`] has the form).
//!
//! The clause becomes a call, and two functions go to the end of the file.
//! Every name of the function around the clause that `p` or a bound reads is
//! a parameter of both: a parameter of that function with its type, `result`
//! with the type of the result, and a local whose `let` says its type or
//! begins with a literal. Any other local is refused with the `let` to write,
//! since nothing here infers a type.
//!
//! A `forall` that is a whole clause, or one side of its `&&`, fails at the
//! index: the function for one index has `p` as its `requires`, in an
//! `ensures` as its `ensures`. Behind `||`
//! or `!`, in parentheses and for `exists` the functions only give the value.
//! `&&` and `||` are untouched, so a quantifier behind a false `n > 0 &&` does
//! not run.

use std::collections::BTreeSet;

use crate::ast::quantifiers::{named, AT, RESULT, WORDS};
use crate::ast::Span;
use crate::diagnostic::Diagnostic;
use crate::lexer::{Token, TokenKind as K};

use super::assertions::{is, word};

/// The words that end a clause.
const CLAUSES: [&str; 4] = ["requires", "ensures", "invariant", "decreases"];
const SCALARS: [&str; 8] = ["i64", "i32", "u8", "usize", "f64", "f32", "char", "bool"];
/// Words in an expression that are no names of values.
const WORDS_OF_SYNTAX: [&str; 12] = [
    "true", "false", "if", "else", "match", "as", "borrow", "own", "let", "mut", "in", "return",
];
const LOW: &str = "quantified_low";
const HIGH: &str = "quantified_high";
const INDEX: &str = "quantified_at";
const HELD: &str = "quantified_held";
/// A file has fewer quantifiers than this; one more is refused by the parser.
const MOST: usize = 256;

fn kind(text: &str) -> K {
    match text {
        "(" => K::LParen,
        ")" => K::RParen,
        "{" => K::LBrace,
        "}" => K::RBrace,
        "[" => K::LBracket,
        "]" => K::RBracket,
        ":" => K::Colon,
        "." => K::Dot,
        "," => K::Comma,
        ";" => K::Semicolon,
        "+" => K::Plus,
        "!" => K::Bang,
        "=" => K::Eq,
        "<" => K::Lt,
        "&&" => K::AndAnd,
        "->" => K::Arrow,
        "0" => K::Int(0),
        "1" => K::Int(1),
        name => K::Ident(name.to_owned()),
    }
}

/// The words of `template`, with `$n` for the tokens of `given[n]`.
fn code(template: &str, given: &[&[Token]], span: Span) -> Vec<Token> {
    let span = Span {
        end: span.start,
        ..span
    };
    let mut tokens = Vec::new();
    for text in template.split_whitespace() {
        let index = text.strip_prefix('$');
        match index.and_then(|index| index.parse::<usize>().ok()) {
            Some(index) => tokens.extend_from_slice(given[index]),
            None => tokens.push(Token {
                kind: kind(text),
                span,
            }),
        }
    }
    tokens
}

fn opens(kind: &K) -> bool {
    matches!(kind, K::LParen | K::LBracket | K::LBrace)
}

fn closes(kind: &K) -> bool {
    matches!(kind, K::RParen | K::RBracket | K::RBrace)
}

/// The parts of `tokens` between the commas outside every bracket, `<…>` of
/// a type included.
fn parts(tokens: &[Token]) -> Vec<&[Token]> {
    let mut found = Vec::new();
    let (mut depth, mut start) = (0usize, 0usize);
    for (at, token) in tokens.iter().enumerate() {
        match &token.kind {
            kind if opens(kind) || *kind == K::Lt => depth += 1,
            kind if closes(kind) || *kind == K::Gt => depth = depth.saturating_sub(1),
            K::Comma if depth == 0 => {
                found.push(&tokens[start..at]);
                start = at + 1;
            }
            _ => {}
        }
    }
    if start < tokens.len() {
        found.push(&tokens[start..]);
    }
    found
}

/// The function around a quantifier.
struct Around<'t> {
    /// Each parameter with the tokens of its type, without its mode.
    params: Vec<(&'t str, &'t [Token])>,
    result: &'t [Token],
    /// The `{` of the body.
    body: usize,
}

fn around(tokens: &[Token], at: usize) -> Option<Around<'_>> {
    let declared = |index: &usize| {
        word(tokens, *index) == Some("fn")
            && word(tokens, index + 1).is_some()
            && is(tokens, index + 2, &K::LParen)
    };
    let start = (0..at).rev().find(declared)?;
    let open = start + 2;
    let mut depth = 0usize;
    let close = (open..tokens.len()).find(|index| {
        match &tokens[*index].kind {
            K::LParen => depth += 1,
            K::RParen => depth -= 1,
            _ => {}
        }
        depth == 0
    })?;
    let mut params = Vec::new();
    for part in parts(&tokens[open + 1..close]) {
        let colon = part.iter().position(|token| token.kind == K::Colon)?;
        let name = word(part, colon.checked_sub(1)?)?;
        let mut ty = &part[colon + 1..];
        while matches!(word(ty, 0), Some("borrow" | "own" | "mut")) {
            ty = &ty[1..];
        }
        params.push((name, ty));
    }
    let mut depth = 0usize;
    let body = (close + 1..tokens.len()).find(|index| {
        let kind = &tokens[*index].kind;
        if *kind == K::LBrace && depth == 0 {
            return true;
        }
        if opens(kind) {
            depth += 1;
        } else if closes(kind) {
            depth = depth.saturating_sub(1);
        }
        false
    })?;
    let result = if is(tokens, close + 1, &K::Arrow) {
        let end = (close + 2..body)
            .find(|index| word(tokens, *index).is_some_and(|word| CLAUSES.contains(&word)))
            .unwrap_or(body);
        &tokens[close + 2..end]
    } else {
        &tokens[close..close]
    };
    Some(Around {
        params,
        result,
        body,
    })
}

/// The type of the local `name` of the function whose body begins at `body`,
/// as its `let` before `at` says it.
fn local(tokens: &[Token], body: usize, at: usize, name: &str, span: Span) -> Option<Vec<Token>> {
    let bound = (body..at).rev().find(|index| {
        word(tokens, *index) == Some(name)
            && (word(tokens, index - 1) == Some("let")
                || word(tokens, index - 1) == Some("mut") && word(tokens, index - 2) == Some("let"))
    })?;
    if is(tokens, bound + 1, &K::Colon) {
        let end = (bound + 2..at).find(|index| tokens[*index].kind == K::Eq)?;
        return Some(tokens[bound + 2..end].to_vec());
    }
    if !is(tokens, bound + 1, &K::Eq) || !is(tokens, bound + 3, &K::Semicolon) {
        return None;
    }
    let ty = match &tokens[bound + 2].kind {
        K::Int(_) => "i64",
        K::Usize(_) => "usize",
        K::Float(_) => "f64",
        K::String(_) => "string",
        K::Ident(word) if word == "true" || word == "false" => "bool",
        _ => return None,
    };
    Some(code(ty, &[], span))
}

fn refusal(message: String, help: &str, span: Span, path: &str) -> Diagnostic {
    Diagnostic::error("SPX-P106", message, span)
        .at_path(path)
        .with_help(help)
}

/// The word of the clause that the quantifier at `at` is, or is one side of
/// the `&&` of; nothing for a quantifier anywhere else.
fn conjunct(tokens: &[Token], at: usize) -> Option<&'static str> {
    // A comparison or negation consumes the boolean before the clause does.
    // Only a direct clause or the right operand of && can fail at the index.
    let before = at.checked_sub(1)?;
    if !is(tokens, before, &K::AndAnd) {
        let start = word(tokens, before)?;
        return CLAUSES.into_iter().find(|clause| *clause == start);
    }
    // An earlier comparison can be the left operand of &&. An enclosing ||
    // or an open group still requires the value of the entire conjunction.
    let mut depth = 0usize;
    for index in (0..before).rev() {
        let kind = &tokens[index].kind;
        if closes(kind) {
            depth += 1;
        } else if opens(kind) {
            if depth == 0 {
                return None;
            }
            depth -= 1;
        } else if depth == 0 {
            match kind {
                K::OrOr | K::FatArrow | K::Eq | K::Semicolon => return None,
                K::Ident(word) => {
                    if let Some(clause) =
                        CLAUSES.into_iter().find(|clause| *clause == word.as_str())
                    {
                        return Some(clause);
                    }
                }
                _ => {}
            }
        }
    }
    None
}

/// Whether the tokens at `at` begin a quantifier: the word, a name, and `in`
/// or the type of the name.
fn begins(tokens: &[Token], at: usize) -> bool {
    word(tokens, at).is_some_and(|word| WORDS.contains(&word))
        && word(tokens, at + 1).is_some()
        && (word(tokens, at + 2) == Some("in")
            || is(tokens, at + 2, &K::Colon) && word(tokens, at + 4) == Some("in"))
}

pub(super) fn normalize(
    mut tokens: Vec<Token>,
    path: &str,
) -> Result<(Vec<Token>, BTreeSet<String>), Diagnostic> {
    let mut generated = BTreeSet::new();
    let mut reserved = None;
    let mut number = 0;
    for _ in 0..MOST {
        // The first one first: one inside it is then a quantifier in the
        // function of the outer one, whose index is a parameter there.
        let Some(at) = (0..tokens.len()).find(|at| begins(&tokens, *at)) else {
            break;
        };
        // A source reference to either half of a pair must never bind to
        // a supplied function, even when that reference was unresolved.
        let occupied = reserved.get_or_insert_with(|| {
            tokens
                .iter()
                .filter_map(|token| match &token.kind {
                    K::Ident(name) => named(name),
                    _ => None,
                })
                .collect::<BTreeSet<_>>()
        });
        let quantifier = WORDS
            .into_iter()
            .find(|word_at| word(&tokens, at) == Some(*word_at))
            .expect("begins checked the quantifier");
        number += 1;
        while occupied.contains(&(quantifier, number)) {
            number += 1;
        }
        let name = format!("{quantifier}_{number}");
        generated.insert(format!("{name}{AT}"));
        generated.insert(name);
        let (call, end, functions) = one(&tokens, at, number, path)?;
        tokens.splice(at..end, call);
        let end = tokens.len().saturating_sub(1);
        let last = if is(&tokens, end, &K::Eof) {
            end
        } else {
            tokens.len()
        };
        tokens.splice(last..last, functions);
    }
    Ok((tokens, generated))
}

/// The diagnostic name of an element's index must not bind an identifier
/// in the list or condition, including a reference inside a nested clause.
/// Reserve spellings before substituting the element. Each rejected suffix
/// accounts for a distinct token, so no search beyond that set is needed.
fn list_index(variable: &str, domain_and_condition: &[Token]) -> String {
    let base = format!("{variable}_index");
    let occupied: BTreeSet<_> = domain_and_condition
        .iter()
        .filter_map(|token| match &token.kind {
            K::Ident(name) => name.strip_prefix(&base),
            _ => None,
        })
        .collect();
    if !occupied.contains("") {
        return base;
    }
    for n in 1..occupied.len() {
        let suffix = format!("_{n}");
        if !occupied.contains(suffix.as_str()) {
            return base + &suffix;
        }
    }
    // The empty suffix occupies one position, leaving this suffix free.
    format!("{base}_{}", occupied.len())
}

/// The domain starts after `in`. Only the predicate, after the separator,
/// sees the new binding. Use the same boundaries when lowering and looking
/// through a clause that has yet to become its own function.
fn clause(tokens: &[Token], at: usize, path: &str) -> Result<(usize, usize, usize), Diagnostic> {
    let span = tokens[at].span;
    let quantifier = word(tokens, at).unwrap_or_default();
    let domain = at + if is(tokens, at + 2, &K::Colon) { 5 } else { 3 };
    let syntax = "write `forall i in 0..n: p` or `exists x in items: p`";
    // The bounds, up to the `:` outside every bracket.
    let mut depth = 0usize;
    let colon = (domain..tokens.len()).find(|index| {
        let kind = &tokens[*index].kind;
        if opens(kind) {
            depth += 1;
        } else if closes(kind) {
            depth = depth.saturating_sub(1);
        }
        depth == 0 && matches!(kind, K::Colon | K::FatArrow | K::Eof)
    });
    let Some(colon) = colon.filter(|colon| tokens[*colon].kind != K::Eof && *colon > domain) else {
        let message = format!("`{quantifier}` needs a range or a list, then `:` and a condition");
        return Err(refusal(message, syntax, span, path));
    };
    // The condition, up to the end of the clause.
    let mut depth = 0usize;
    let end = (colon + 1..tokens.len())
        .find(|index| {
            let kind = &tokens[*index].kind;
            if depth == 0 {
                let ends = match kind {
                    K::RParen | K::RBracket | K::RBrace | K::LBrace => true,
                    K::Comma | K::Semicolon | K::Eof => true,
                    K::Ident(word) => CLAUSES.contains(&word.as_str()),
                    _ => false,
                };
                if ends {
                    return true;
                }
            }
            if opens(kind) {
                depth += 1;
            } else if closes(kind) {
                depth -= 1;
            }
            false
        })
        .unwrap_or(tokens.len());
    if end == colon + 1 {
        let message = format!("`{quantifier}` has no condition after `:`");
        return Err(refusal(message, syntax, span, path));
    }
    Ok((domain, colon, end))
}

struct Binder<'a> {
    name: &'a str,
    header: std::ops::Range<usize>,
    predicate: std::ops::Range<usize>,
}

fn nested<'a>(tokens: &'a [Token], path: &str) -> Result<Vec<Binder<'a>>, Diagnostic> {
    let mut binders = Vec::new();
    for at in (0..tokens.len()).filter(|&at| begins(tokens, at)) {
        // Bound repeated clause scans even before the outer rewrite loop
        // has had a chance to enforce its own file limit.
        if binders.len() == MOST {
            return Err(refusal(
                format!("more than {MOST} nested quantifiers"),
                "split the conditions across files",
                tokens[at].span,
                path,
            ));
        }
        let (domain, colon, end) = clause(tokens, at, path)?;
        binders.push(Binder {
            name: word(tokens, at + 1).unwrap_or_default(),
            header: at..domain,
            predicate: colon + 1..end,
        });
    }
    Ok(binders)
}

fn bound(binders: &[Binder<'_>], at: usize, name: &str) -> bool {
    binders
        .iter()
        .any(|b| b.header.contains(&at) || b.name == name && b.predicate.contains(&at))
}

// Keep str"…" intact both when substituting a list element and when
// collecting free inputs. A separated identifier is still an ordinary read.
fn literal_prefix(tokens: &[Token], at: usize) -> bool {
    word(tokens, at) == Some("str")
        && tokens
            .get(at + 1)
            .is_some_and(|literal| super::static_text::adjacent_literal(tokens[at].span, literal))
}

// A nested upper bound starts just after the two Dot tokens of `..`.
// Its first identifier is a value read, unlike the field in `row.value`.
fn follows_field_dot(tokens: &[Token], at: usize) -> bool {
    at > 0 && is(tokens, at - 1, &K::Dot) && (at == 1 || !is(tokens, at - 2, &K::Dot))
}

/// A same-named inner binding is safe when all uses of the element name
/// belong to it and no outer index read would be rewritten under it.
pub(crate) fn shadowed_element(tokens: &[Token], element: &str, index: &str) -> Option<()> {
    let binders = nested(tokens, "quantifier").ok()?;
    for at in 0..tokens.len() {
        let Some(name) = word(tokens, at) else {
            continue;
        };
        if name == element && !literal_prefix(tokens, at) && !bound(&binders, at, name)
            || name == index
                && binders
                    .iter()
                    .any(|b| b.name == element && b.predicate.contains(&at))
        {
            return None;
        }
    }
    Some(())
}

/// A whole list read, with its element spelling if this is the canonical
/// call. An index can contain its own calls, casts and subscripts. Do not
/// mistake the first and last brackets of `a[i] + b[j]` for one read.
fn indexed_bound(mut part: &[Token]) -> Option<(&str, Option<&str>)> {
    while let [open, inside @ .., close] = part {
        if open.kind != K::LParen || close.kind != K::RParen {
            break;
        }
        part = inside;
    }
    let (name, written, index) = match part {
        [_, open, index @ .., close] if open.kind == K::LBracket && close.kind == K::RBracket => {
            (word(part, 0)?, None, index)
        }
        [_, lt, _, gt, open, _, comma, index @ .., close]
            if word(part, 0) == Some("vec_get")
                && lt.kind == K::Lt
                && gt.kind == K::Gt
                && open.kind == K::LParen
                && comma.kind == K::Comma
                && close.kind == K::RParen =>
        {
            (word(part, 5)?, Some(word(part, 2)?), index)
        }
        _ => return None,
    };
    let mut depth = 0usize;
    for token in index {
        if opens(&token.kind) {
            depth += 1;
        } else if closes(&token.kind) {
            depth = depth.checked_sub(1)?;
        } else if depth == 0 && token.kind == K::Comma {
            return None;
        }
    }
    (!index.is_empty() && depth == 0).then_some((name, written))
}

/// The provisional result is passed under a private parameter. It must
/// remain free even in the body of a nested quantifier. Both lowering and
/// respelling see the index, the ordered captures and those inner binders.
pub(crate) fn result_parameter<'a>(
    index: &'a str,
    captures: impl Iterator<Item = &'a str>,
    condition: &'a [Token],
) -> std::borrow::Cow<'static, str> {
    let nested = (0..condition.len())
        .filter(|&at| begins(condition, at))
        .filter_map(|at| word(condition, at + 1));
    let occupied: BTreeSet<_> = captures
        .chain(std::iter::once(index))
        .chain(nested)
        .filter(|name| name.starts_with(RESULT))
        .collect();
    if !occupied.contains(RESULT) {
        return std::borrow::Cow::Borrowed(RESULT);
    }
    let mut suffix = 1usize;
    loop {
        let alternative = format!("{RESULT}_{suffix}");
        if !occupied.contains(alternative.as_str()) {
            return std::borrow::Cow::Owned(alternative);
        }
        suffix += 1;
    }
}

/// The call that stands for the quantifier at `at`, where the quantifier
/// ends, and its two functions.
fn one(
    tokens: &[Token],
    at: usize,
    number: usize,
    path: &str,
) -> Result<(Vec<Token>, usize, Vec<Token>), Diagnostic> {
    let span = tokens[at].span;
    let quantifier = word(tokens, at).unwrap_or_default();
    let variable = word(tokens, at + 1).unwrap_or_default().to_owned();
    let stated = is(tokens, at + 2, &K::Colon).then(|| word(tokens, at + 3).unwrap_or_default());
    let (domain, colon, end) = clause(tokens, at, path)?;
    let syntax = "write `forall i in 0..n: p` or `exists x in items: p`";
    let bounds = &tokens[domain..colon];
    let range = (1..bounds.len().saturating_sub(1)).find(|index| {
        let before = &bounds[..*index];
        let nested = before.iter().filter(|token| opens(&token.kind)).count()
            != before.iter().filter(|token| closes(&token.kind)).count();
        !nested && bounds[*index].kind == K::Dot && bounds[index + 1].kind == K::Dot
    });
    let mut condition = tokens[colon + 1..end].to_vec();
    let mut list = false;
    let (index_name, low, high, upper_bound) = match (range, bounds) {
        (Some(dots), _) => {
            let inclusive = bounds
                .get(dots + 2)
                .is_some_and(|token| token.kind == K::Eq);
            let rest = &bounds[dots + if inclusive { 3 } else { 2 }..];
            let high = if inclusive {
                code("( $0 ) + 1", &[rest], span)
            } else {
                rest.to_vec()
            };
            (variable.clone(), bounds[..dots].to_vec(), high, rest)
        }
        (None, [items]) if matches!(items.kind, K::Ident(_)) => {
            // Each element by its index, which a failure names.
            list = true;
            let index_name = list_index(&variable, &tokens[domain..end]);
            let element = code(&format!("$0 [ {index_name} ]"), &[bounds], span);
            let binders = nested(&condition, path)?;
            let mut read = Vec::with_capacity(condition.len());
            for (place, token) in condition.iter().enumerate() {
                let named = matches!(&token.kind, K::Ident(word) if *word == variable)
                    && !bound(&binders, place, &variable)
                    && !literal_prefix(&condition, place)
                    && !follows_field_dot(&condition, place);
                if named {
                    // The text of the name is the text of the element.
                    read.extend(element.iter().cloned().map(|part| Token {
                        span: token.span,
                        ..part
                    }));
                } else {
                    read.push(token.clone());
                }
            }
            condition = read;
            let high = code("$0 . len ( )", &[bounds], span);
            (index_name, code("0", &[], span), high, bounds)
        }
        _ => {
            let message =
                format!("`{quantifier}` runs over a range `a..b` or over a list by its name");
            return Err(refusal(message, syntax, span, path));
        }
    };
    let Some(function) = around(tokens, at) else {
        let message = format!("`{quantifier}` stands in a clause or in the body of a function");
        return Err(refusal(message, syntax, span, path));
    };
    let signature = at < function.body;
    // Every name that is read, in the order of the text.
    let mut captured: Vec<(String, Vec<Token>)> = Vec::new();
    // The bounds are read where the quantifier stands, the condition in its
    // function. A quantifier in the condition has a name of its own.
    let read: Vec<&[Token]> = vec![&condition];
    let binders = nested(&condition, path)?;
    let mut result_reads = Vec::new();
    for part in &read {
        // Canonical list reads spell the operation with type arguments.
        // The name in `vec_get<i64>(v, i)` is a callee, just like `f(v, i)`.
        let closes = super::lookahead::generic_closes(part);
        for (place, token) in part.iter().enumerate() {
            let K::Ident(name) = &token.kind else {
                continue;
            };
            if bound(&binders, place, name) {
                continue;
            }
            let before = place.checked_sub(1).map(|before| &part[before].kind);
            let after = part.get(place + 1).map(|after| &after.kind);
            let no_value = literal_prefix(part, place)
                || follows_field_dot(part, place)
                || matches!(before, Some(K::ColonColon))
                || matches!(after, Some(K::LParen | K::ColonColon | K::LBrace))
                || matches!(after, Some(K::Lt))
                    && super::assertions::type_arguments(part, &closes, place + 1)
                || WORDS_OF_SYNTAX.contains(&name.as_str())
                || SCALARS.contains(&name.as_str())
                || name.starts_with(|first: char| first.is_uppercase())
                || *name == index_name;
            if no_value {
                continue;
            }
            if name == "result" && signature {
                result_reads.push(place);
            }
            if captured.iter().any(|(known, _)| known == name) {
                continue;
            }
            let param = function
                .params
                .iter()
                .find(|(param, _)| *param == name.as_str());
            let ty = match param {
                Some((_, ty)) => ty.to_vec(),
                None if name == "result" && signature => {
                    // A number, or a list of numbers, which a postcondition
                    // lends to the check as it lends it to `len`.
                    let number = |token: &Token| matches!(&token.kind, K::Ident(word) if SCALARS.contains(&word.as_str()));
                    let admitted = match function.result {
                        [one] => number(one),
                        [list, open, one, close] => {
                            list.kind == kind("Vec")
                                && open.kind == K::Lt
                                && number(one)
                                && close.kind == K::Gt
                        }
                        _ => false,
                    };
                    if !admitted {
                        let message = format!(
                            "`{quantifier}` reads `result`, which is no number and no list of \
                             numbers here: a clause cannot lend it to the check of the quantifier"
                        );
                        let help =
                            "state it where the result has a name: in the caller or a test, \
                                    `let rows: Vec<string> = made(); assert(forall i in \
                                    0..rows.len(): rows[i] != \"\");`";
                        return Err(refusal(message, help, token.span, path));
                    }
                    function.result.to_vec()
                }
                None => {
                    let found = (!signature)
                        .then(|| local(tokens, function.body, at, name, span))
                        .flatten();
                    let Some(ty) = found else {
                        let message = format!(
                            "`{quantifier}` reads `{name}`, whose type no `let` before it says"
                        );
                        let help = format!(
                            "give `{name}` its type where it is bound, `let mut {name}: i64 = 0;`; \
                             a quantifier is checked by a function that takes what it reads"
                        );
                        return Err(refusal(message, &help, token.span, path));
                    };
                    ty
                }
            };
            captured.push((name.clone(), ty));
        }
    }
    // The bounds decide the type of the index: a `usize` where one of them
    // is one, as a length is, and an `i64` otherwise.
    let declared_type = |name: &str| {
        let param = function.params.iter().find(|(param, _)| *param == name);
        match param {
            Some((_, ty)) => Some(ty.to_vec()),
            None if signature => None,
            None => local(tokens, function.body, at, name, span),
        }
    };
    let counted = |part: &[Token]| {
        // The element supplies this bound, even when its index is a
        // generated usize from an enclosing list quantifier.
        if let Some((name, written)) = indexed_bound(part) {
            let ty = declared_type(name);
            let ty = match ty.as_deref() {
                Some(ty) => ty,
                None if name == "result" && signature => function.result,
                None => &[],
            };
            if let [_, lt, _, gt] = ty {
                let element = word(ty, 2);
                if word(ty, 0) == Some("Vec")
                    && lt.kind == K::Lt
                    && gt.kind == K::Gt
                    && matches!(element, Some("i64" | "usize"))
                    && (written.is_none() || written == element)
                {
                    return element == Some("usize");
                }
            }
        }
        // `… as i64` says it.
        if let Some(cast) = part.iter().rposition(|token| token.kind == kind("as")) {
            return part
                .get(cast + 1)
                .is_some_and(|ty| ty.kind == kind("usize"));
        }
        part.iter()
            .enumerate()
            .any(|(place, token)| match &token.kind {
                K::Usize(_) => true,
                K::Ident(word) => {
                    let field = place
                        .checked_sub(1)
                        .is_some_and(|before| part[before].kind == K::Dot);
                    // A bare `len` or `vec_len` can be a declared integer.
                    // Keep the length hint for calls and unresolved locals
                    // such as `let len = items.len();`.
                    let length = matches!(word.as_str(), "len" | "vec_len");
                    let after = part.get(place + 1).map(|t| &t.kind);
                    if field || length && matches!(after, Some(K::LParen | K::Lt)) {
                        return length;
                    }
                    declared_type(word).map_or(
                        length,
                        |ty| matches!(ty.as_slice(), [one] if one.kind == kind("usize")),
                    )
                }
                _ => false,
            })
    };
    let index_type = match stated {
        Some(stated) => stated,
        None if list || counted(&low) || counted(upper_bound) => "usize",
        None => "i64",
    };
    // Rewrite only the value reads found above, never a field, callee
    // or nested binding that happens to be spelled `result`.
    let result = if result_reads.is_empty() {
        std::borrow::Cow::Borrowed(RESULT)
    } else {
        let inner = result_parameter(
            &index_name,
            captured.iter().map(|(name, _)| name.as_str()),
            &condition,
        );
        for at in result_reads {
            condition[at].kind = kind(&inner);
        }
        inner
    };
    let mut declared = Vec::new();
    let mut passed = Vec::new();
    let mut given = Vec::new();
    for (name, ty) in &captured {
        let scalar = matches!(ty.as_slice(), [one]
            if matches!(&one.kind, K::Ident(word) if SCALARS.contains(&word.as_str())));
        let mode = if scalar { "" } else { "borrow" };
        let inner: &str = if name == "result" { &result } else { name };
        declared.extend(code(&format!(", {inner} : {mode} $0"), &[ty], span));
        passed.extend(code(&format!(", {inner}"), &[], span));
        given.extend(code(&format!(", {name}"), &[], span));
    }
    // What a failure and a report quote is the quantifier as it is written:
    // the condition begins where the quantifier does, and so does the call.
    let written = |last: Span| Span {
        end: last.end,
        ..span
    };
    let last = tokens[end - 1].span;
    if let Some(first) = condition.first_mut() {
        first.span = written(first.span);
    }
    if let Some(close) = condition.last_mut() {
        close.span.end = close.span.end.max(last.end);
    }
    // In an `ensures` a false one is a false `ensures`, anywhere else a
    // false `requires`, as a loop check is.
    let clause = conjunct(tokens, at).filter(|_| quantifier == "forall");
    let hard = clause.is_some();
    let phase = clause
        .filter(|clause| *clause == "ensures")
        .unwrap_or("requires");
    let name = format!("{quantifier}_{number}");
    let each = format!("{name}{AT}");
    let head = format!("fn {each} ( {index_name} : {index_type} $0 ) -> bool");
    let mut functions = if hard {
        code(
            &format!("{head} {phase} $1 {{ true }}"),
            &[&declared, &condition],
            span,
        )
    } else {
        code(&format!("{head} {{ $1 }}"), &[&declared, &condition], span)
    };
    // Only the captures share the loop's scope. Keep ordinary lowered
    // names unless a captured input already occupies one. The four bases
    // have disjoint numbered alternatives.
    let mut occupied = None;
    let [lower, upper, index, held] = [LOW, HIGH, INDEX, HELD].map(|base| {
        if !captured.iter().any(|(name, _)| name == base) {
            return std::borrow::Cow::Borrowed(base);
        }
        let occupied = occupied.get_or_insert_with(|| {
            captured
                .iter()
                .map(|(name, _)| name.as_str())
                .collect::<BTreeSet<_>>()
        });
        let mut suffix = 1usize;
        loop {
            let alternative = format!("{base}_{suffix}");
            if !occupied.contains(alternative.as_str()) {
                return std::borrow::Cow::Owned(alternative);
            }
            suffix += 1;
        }
    });
    let start = format!(
        "fn {name} ( {lower} : {index_type} , {upper} : {index_type} $0 ) -> bool {{ \
         let mut {index} : {index_type} = {lower} ;"
    );
    let step = format!("{index} + = 1 ;");
    let body = if hard {
        format!(
            "{start} while {index} < {upper} {{ let {held} = {each} ( {index} $1 ) ; \
             {step} }} true }}"
        )
    } else if quantifier == "forall" {
        format!(
            "{start} let mut {held} = true ; while {index} < {upper} && {held} {{ \
             if ! {each} ( {index} $1 ) {{ {held} = false ; }} {step} }} {held} }}"
        )
    } else {
        format!(
            "{start} let mut {held} = false ; while {index} < {upper} && ! {held} {{ \
             if {each} ( {index} $1 ) {{ {held} = true ; }} {step} }} {held} }}"
        )
    };
    functions.extend(code(&body, &[&declared, &passed], span));
    let mut call = code(
        &format!("{name} ( $0 , $1 $2 )"),
        &[&low, &high, &given],
        span,
    );
    call[0].span = tokens[at].span;
    if let Some(close) = call.last_mut() {
        close.span = last;
    }
    Ok((call, end, functions))
}
