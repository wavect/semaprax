//! Which classes are read as a record and its functions, and the tokens with
//! those declarations. Each method is still a function with `self` in them.

use std::collections::{BTreeMap, BTreeSet};

use crate::lexer::{Token, TokenKind};
use crate::parser::assertions::{is, word};
use crate::parser::class_functions::{class, members, Class, Function};
use crate::parser::tuple_match::patterns::closing;

/// The words of a type that owns data.
const DATA: [&str; 5] = ["Vec", "Map", "Set", "StringMap", "string"];

/// A method in the new tokens.
pub(super) struct Declared {
    pub(super) class: String,
    pub(super) name: String,
    /// The first token, that of its attribute if it has one.
    pub(super) start: usize,
    /// The `fn`, and behind it the name of the free function.
    pub(super) keyword: usize,
    /// The token after its `}`.
    pub(super) end: usize,
}

pub(super) struct Lowered {
    pub(super) tokens: Vec<Token>,
    pub(super) methods: Vec<Declared>,
    /// The declared types that own data.
    pub(super) owning: BTreeSet<String>,
}

/// `impl Name { … }`.
fn implementation(tokens: &[Token], at: usize) -> Option<Class> {
    if word(tokens, at) != Some("impl") || !is(tokens, at + 2, &TokenKind::LBrace) {
        return None;
    }
    members(tokens, word(tokens, at + 1)?.to_owned(), at + 2)
}

/// Whether every function of `class` was read and has only an identity and `pub`
/// in front of it, so that nothing is lost.
fn complete(tokens: &[Token], class: &Class) -> bool {
    let plain = class.functions.iter().all(|known| {
        let mut at = known.start;
        if is(tokens, at, &TokenKind::At) {
            at = closing(tokens, at + 2).map_or(at, |close| close + 1);
        }
        at + usize::from(word(tokens, at) == Some("pub")) == known.keyword
    });
    plain
        && !(class.open..class.close).any(|at| {
            word(tokens, at) == Some("fn")
                && !(class.functions.iter()).any(|known| (known.keyword..known.end).contains(&at))
        })
}

/// The declared types that own data, themselves or in another one.
fn owning(tokens: &[Token], classes: &[(usize, Class)]) -> BTreeSet<String> {
    let mut bodies: Vec<(&str, Vec<usize>)> = Vec::new();
    for at in 0..tokens.len() {
        if !matches!(word(tokens, at), Some("record" | "variant")) {
            continue;
        }
        let Some(name) = word(tokens, at + 1) else {
            continue;
        };
        let open = (at + 2..tokens.len().min(at + 40))
            .find(|index| is(tokens, *index, &TokenKind::LBrace));
        if let Some((open, close)) = open.and_then(|open| Some((open, closing(tokens, open)?))) {
            bodies.push((name, (open..close).collect()));
        }
    }
    for (at, class) in classes {
        if word(tokens, *at) == Some("class") {
            bodies.push((class.name.as_str(), fields(class).collect()));
        }
    }
    let mut found = BTreeSet::new();
    loop {
        let before = found.len();
        for (name, body) in &bodies {
            let owns = |at: &usize| {
                word(tokens, *at).is_some_and(|word| DATA.contains(&word) || found.contains(word))
            };
            if !found.contains(*name) && body.iter().any(owns) {
                found.insert((*name).to_owned());
            }
        }
        if found.len() == before {
            return found;
        }
    }
}

/// The tokens of a class that are no function.
fn fields(class: &Class) -> impl Iterator<Item = usize> + '_ {
    (class.open + 1..class.close).filter(move |at| {
        !(class.functions.iter()).any(|known| (known.start..known.end).contains(at))
    })
}

/// Whether a method of `class` assigns to a field, or says that it does. The
/// explicit `self: Class` stays a parameter that nothing assigns (`SPX-U107`).
fn assigns(tokens: &[Token], class: &Class) -> bool {
    let explicit = |method: &Function| {
        (method.keyword + 3..method.end)
            .find(|at| word(tokens, *at) == Some("self"))
            .is_some_and(|at| is(tokens, at + 1, &TokenKind::Colon))
    };
    let mut methods = class.functions.iter().filter(|known| known.receiver);
    methods.any(|method| {
        if explicit(method) {
            return false;
        }
        (method.keyword..method.end).any(|at| {
            if word(tokens, at) != Some("self") {
                return false;
            }
            if word(tokens, at - 1) == Some("mut") || is(tokens, at - 1, &TokenKind::Amp) {
                return true;
            }
            let mut after = at + 1;
            while is(tokens, after, &TokenKind::Dot) && word(tokens, after + 1).is_some() {
                after += 2;
            }
            if !matches!(
                tokens[at - 1].kind,
                TokenKind::LBrace | TokenKind::RBrace | TokenKind::Semicolon | TokenKind::FatArrow
            ) {
                return false;
            }
            let operator = matches!(
                tokens[after].kind,
                TokenKind::Plus
                    | TokenKind::Minus
                    | TokenKind::Star
                    | TokenKind::Slash
                    | TokenKind::Percent
                    | TokenKind::Amp
                    | TokenKind::Pipe
                    | TokenKind::Caret
            );
            is(tokens, after + usize::from(operator), &TokenKind::Eq)
        })
    })
}

/// `None` where the file has no such class.
pub(super) fn lower(tokens: &[Token]) -> Option<Lowered> {
    let mut classes: Vec<(usize, Class)> = (0..tokens.len())
        .filter_map(|at| {
            let found = class(tokens, at).or_else(|| implementation(tokens, at))?;
            Some((at, found))
        })
        .collect();
    if classes.is_empty() {
        return None;
    }
    let declares = |keyword: &str, name: &str| {
        (1..tokens.len())
            .filter(|at| word(tokens, *at) == Some(name) && word(tokens, at - 1) == Some(keyword))
            .count()
    };
    // The words behind a `:` in the head of a class are its parents.
    let mut parents = BTreeSet::new();
    for at in 0..tokens.len() {
        if word(tokens, at) == Some("class") {
            let head = (at + 2..tokens.len())
                .take_while(|at| !matches!(tokens[*at].kind, TokenKind::LBrace | TokenKind::Eof));
            parents.extend(head.filter_map(|at| word(tokens, at)));
        }
    }
    let owning = owning(tokens, &classes);
    classes.retain(|(at, class)| {
        let single = declares("class", &class.name) + declares("record", &class.name) == 1;
        let shape = is(tokens, at + 2, &TokenKind::LBrace) && complete(tokens, class);
        single && shape && !parents.contains(class.name.as_str())
    });
    let mut lowered: BTreeSet<String> = classes
        .iter()
        .filter(|(at, class)| {
            word(tokens, *at) == Some("impl")
                || owning.contains(&class.name)
                || assigns(tokens, class)
        })
        .map(|(_, class)| class.name.clone())
        .collect();
    // A class that holds such a class is read the same way.
    loop {
        let more = classes.iter().find(|(_, class)| {
            !lowered.contains(&class.name)
                && fields(class)
                    .any(|at| word(tokens, at).is_some_and(|word| lowered.contains(word)))
        });
        let Some((_, class)) = more else {
            break;
        };
        lowered.insert(class.name.clone());
    }
    classes.retain(|(_, class)| lowered.contains(&class.name));
    if classes.is_empty() {
        return None;
    }
    Some(write(tokens, &classes, owning))
}

fn write(tokens: &[Token], classes: &[(usize, Class)], owning: BTreeSet<String>) -> Lowered {
    let mut taken: BTreeSet<String> = (0..tokens.len())
        .filter_map(|at| word(tokens, at).map(str::to_owned))
        .collect();
    let mut free = BTreeMap::new();
    for (_, class) in classes {
        for function in &class.functions {
            let mut name = format!("{}_{}", class.name, function.name);
            while !taken.insert(name.clone()) {
                name.push_str("_2");
            }
            free.insert((class.name.as_str(), function.name.as_str()), name);
        }
    }
    // A range of the file, with `Self` as the class and `Class::name(` as the
    // free function.
    let copied = |from: usize, to: usize, own: Option<&str>, output: &mut Vec<Token>| {
        let mut at = from;
        while at < to {
            let mut token = tokens[at].clone();
            if let (Some("Self"), Some(own)) = (word(tokens, at), own) {
                token.kind = TokenKind::Ident(own.to_owned());
            }
            let called = match (&token.kind, word(tokens, at + 2)) {
                (TokenKind::Ident(class), Some(function))
                    if is(tokens, at + 1, &TokenKind::ColonColon)
                        && is(tokens, at + 3, &TokenKind::LParen) =>
                {
                    free.get(&(class.as_str(), function)).cloned()
                }
                _ => None,
            };
            if let Some(name) = called {
                token.kind = TokenKind::Ident(name);
                token.span = token.span.merge(tokens[at + 2].span);
                at += 2;
            }
            output.push(token);
            at += 1;
        }
    };
    let mut output = Vec::with_capacity(tokens.len() + 64);
    let mut methods = Vec::new();
    let mut from = 0;
    for (at, class) in classes {
        copied(from, *at, None, &mut output);
        from = class.close + 1;
        if word(tokens, *at) == Some("class") {
            output.push(Token {
                kind: TokenKind::Ident("record".to_owned()),
                span: tokens[*at].span,
            });
            output.extend_from_slice(&tokens[at + 1..=class.open]);
            for field in fields(class) {
                copied(field, field + 1, Some(&class.name), &mut output);
            }
            output.push(tokens[class.close].clone());
        }
        for function in &class.functions {
            let start = output.len();
            // `pub` between the attribute and `fn` is for methods only.
            if is(tokens, function.start, &TokenKind::At) {
                let end = closing(tokens, function.start + 2).unwrap_or(function.start);
                output.extend_from_slice(&tokens[function.start..=end]);
            }
            let keyword = output.len();
            output.push(tokens[function.keyword].clone());
            output.push(Token {
                kind: TokenKind::Ident(
                    free[&(class.name.as_str(), function.name.as_str())].clone(),
                ),
                span: tokens[function.keyword + 1].span,
            });
            output.push(tokens[function.keyword + 2].clone());
            let mut next = function.keyword + 3;
            if function.receiver {
                next = receiver(tokens, class, function, &mut output);
                methods.push(Declared {
                    class: class.name.clone(),
                    name: function.name.clone(),
                    start,
                    keyword,
                    end: 0,
                });
            }
            copied(next, function.end, Some(&class.name), &mut output);
            if function.receiver {
                if let Some(method) = methods.last_mut() {
                    method.end = output.len();
                }
            }
        }
    }
    copied(from, tokens.len(), None, &mut output);
    Lowered {
        tokens: output,
        methods,
        owning,
    }
}

/// `self`, `mut self`, `&self`, `&mut self` or `self: own Class` as
/// `self: Class`; the token behind it. A mode that is written, or that a parse
/// before chose, is kept.
fn receiver(
    tokens: &[Token],
    class: &Class,
    function: &Function,
    output: &mut Vec<Token>,
) -> usize {
    let mut at = function.keyword + 3;
    while word(tokens, at) != Some("self") {
        at += 1;
    }
    let span = tokens[at].span;
    let mut end = at + 1;
    while !matches!(
        tokens[end].kind,
        TokenKind::Comma | TokenKind::RParen | TokenKind::Eof
    ) {
        end += 1;
    }
    output.push(tokens[at].clone());
    let place = super::before(span);
    output.push(Token {
        kind: TokenKind::Colon,
        span: place,
    });
    let mode = (at + 1..end).find(|at| matches!(word(tokens, *at), Some("own" | "borrow")));
    if let Some(mode) = mode {
        output.push(tokens[mode].clone());
    }
    output.push(Token {
        kind: TokenKind::Ident(class.name.clone()),
        span: place,
    });
    end
}
