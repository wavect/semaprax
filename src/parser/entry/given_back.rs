//! Straight-line writeback of one map (#3068).
//!
//! A map returned by a function takes a new binding. A statement
//! `put(&mut m, k);` becomes `let mut m_next = put(m, k);`. A scalar result
//! travels with the map as a tuple. Later uses in the same function see the
//! new owner. A call below a branch or loop would need a join, so refuse it.
//! The existing move checker, tuple lowering and cleanup plans see every move.

use std::collections::{BTreeMap, BTreeSet};

use crate::diagnostic::Diagnostic;
use crate::lexer::{Token, TokenKind as K};
use crate::parser::assertions::{is, word};
use crate::parser::{casts, let_exit::Layout, tuples};

struct Function {
    name: usize,
    open: usize,
    close: usize,
    reference: Option<Reference>,
}

#[derive(Clone, Copy)]
struct Reference {
    parameter: usize,
    position: usize,
    scalar: bool,
}

struct Rewrite<'a> {
    tokens: &'a [Token],
    layout: Layout,
    path: &'a str,
    // Source range start -> (exclusive end, replacement).
    edits: BTreeMap<usize, (usize, Vec<Token>)>,
    taken: BTreeSet<String>,
    serial: usize,
}

fn ident(name: &str) -> K {
    K::Ident(name.to_owned())
}

pub(super) fn normalize(tokens: Vec<Token>, path: &str) -> Result<(Vec<Token>, bool), Diagnostic> {
    let candidate = (1..tokens.len()).any(|i| {
        word(&tokens, i) == Some("mut")
            && matches!(tokens[i - 1].kind, K::LParen | K::Comma | K::Amp | K::Colon)
    });
    if !candidate {
        return Ok((tokens, false));
    }
    let Some(layout) = Layout::new(&tokens) else {
        return Ok((tokens, false));
    };
    let mut pass = Rewrite {
        tokens: &tokens,
        layout,
        path,
        edits: BTreeMap::new(),
        taken: (0..tokens.len())
            .filter_map(|i| word(&tokens, i).map(str::to_owned))
            .collect(),
        serial: 0,
    };
    let mut functions = Vec::new();
    let mut targets = BTreeMap::new();
    for at in 0..tokens.len() {
        if pass.layout.enclosing[at].is_some() || word(&tokens, at) != Some("fn") {
            continue;
        }
        let Some(function) = pass.function(at)? else {
            continue;
        };
        if let Some(reference) = function.reference {
            let Some(name) = word(&tokens, function.name) else {
                return Err(pass.refuse(at, "a map writeback needs a named function"));
            };
            if targets.insert(name, reference).is_some() {
                return Err(pass.refuse(at, "a writeback function needs a unique name"));
            }
        }
        functions.push(function);
    }
    if !targets.is_empty() {
        // A bare call must not silently start consuming the caller's map.
        // Mark every reference to a target, then account for direct calls.
        let mut uses: BTreeSet<_> = (0..tokens.len())
            .filter(|&i| word(&tokens, i).is_some_and(|s| targets.contains_key(s)))
            .collect();
        for f in &functions {
            if f.reference.is_some() {
                uses.remove(&f.name);
            }
            pass.body(f, &targets, &mut uses)?;
        }
        if let Some(&at) = uses.first() {
            return Err(pass.refuse(at, "a writeback function needs a direct call in this file"));
        }
    }
    if pass.edits.is_empty() {
        return Ok((tokens, false));
    }
    let mut result = Vec::with_capacity(tokens.len());
    let mut from = 0;
    for (start, (end, replacement)) in pass.edits {
        if start < from {
            return Err(Diagnostic::error(
                "SPX-P106",
                "overlapping map writebacks",
                tokens[start].span,
            )
            .at_path(path));
        }
        result.extend_from_slice(&tokens[from..start]);
        result.extend(replacement);
        from = end;
    }
    result.extend_from_slice(&tokens[from..]);
    Ok((result, true))
}

impl Rewrite<'_> {
    fn refuse(&self, at: usize, why: &str) -> Diagnostic {
        Diagnostic::error("SPX-P106", why, self.tokens[at].span)
            .at_path(self.path)
            .with_help("use one mutable map name in a direct statement, `put(&mut m, key);` or `let value = read(key, &mut m);`. For other forms return the map explicitly and bind `let mut next = put(m, key);`")
    }

    fn fresh(&mut self) -> String {
        loop {
            self.serial += 1;
            let name = format!("returned_map_{}", self.serial);
            if self.taken.insert(name.clone()) {
                return name;
            }
        }
    }

    fn edit(&mut self, from: usize, end: usize, kinds: impl IntoIterator<Item = K>) {
        let span = self.tokens[from].span;
        self.edits.insert(
            from,
            (
                end,
                kinds.into_iter().map(|kind| Token { kind, span }).collect(),
            ),
        );
    }

    /// Only advance from open delimiters. A closing delimiter's partner
    /// points backwards and cannot be a range end.
    fn close(&self, at: usize) -> Result<usize, Diagnostic> {
        self.layout.partner[at]
            .filter(|&end| end > at)
            .ok_or_else(|| self.refuse(at, "expected a complete delimiter pair"))
    }

    fn function(&mut self, at: usize) -> Result<Option<Function>, Diagnostic> {
        let t = self.tokens;
        if word(t, at + 1).is_none() || !is(t, at + 2, &K::LParen) {
            return Ok(None);
        }
        let end = self.close(at + 2)?;
        let mut open = end + 1;
        while open < t.len() && !matches!(t[open].kind, K::LBrace | K::Semicolon | K::Eq | K::Eof) {
            open = self.layout.partner[open]
                .filter(|&n| n > open)
                .unwrap_or(open)
                + 1;
        }
        if !is(t, open, &K::LBrace) {
            return Ok(None);
        }
        let close = self.close(open)?;
        let mut reference = None;
        let mut position = 0;
        let mut start = at + 3;
        while start < end {
            let prefix = word(t, start) == Some("mut") && is(t, start + 2, &K::Colon);
            let name = start + usize::from(prefix);
            if word(t, name).is_none() || !is(t, name + 1, &K::Colon) {
                break;
            }
            let mode = name + 2;
            let by_ref = is(t, mode, &K::Amp) && word(t, mode + 1) == Some("mut");
            let mutable = word(t, mode) == Some("mut");
            let ty = mode
                + if by_ref {
                    2
                } else {
                    usize::from(
                        mutable || matches!(word(t, mode), Some("own" | "borrow" | "shared")),
                    )
                };
            let Some((kind, next)) = tuples::type_at(t, ty, 3) else {
                break;
            };
            if next != end && !is(t, next, &K::Comma) {
                break;
            }
            let map = word(t, ty) == Some("Map") && crate::map_ops::ast_collection(&kind);
            if by_ref && map && !prefix {
                if reference.is_some() {
                    return Err(
                        self.refuse(mode, "only one map can be returned through a reference")
                    );
                }
                let scalar = open == end + 3
                    && is(t, end + 1, &K::Arrow)
                    && word(t, end + 2).and_then(casts::scalar_word).is_some();
                if !scalar && open != end + 1 {
                    // Preserve the usual reference refusal for other signatures.
                    break;
                }
                reference = Some(Reference {
                    parameter: name,
                    position,
                    scalar,
                });
                self.edit(mode, ty, [ident("own")]);
                let mut result = vec![K::Arrow];
                if scalar {
                    result.extend([K::LParen, t[end + 2].kind.clone(), K::Comma]);
                }
                result.extend(t[ty..next].iter().map(|x| x.kind.clone()));
                if scalar {
                    result.push(K::RParen);
                }
                result.push(K::LBrace);
                self.edit(end + 1, open + 1, result);
            } else if (map || word(t, ty) == Some("Vec")) && (prefix || mutable) && !by_ref {
                if prefix && ty == mode {
                    self.edit(start, mode, [t[name].kind.clone(), K::Colon, ident("own")]);
                } else if mutable && !prefix {
                    self.edit(mode, ty, [ident("own")]);
                }
            }
            position += 1;
            start = next + 1;
        }
        Ok(Some(Function {
            name: at + 1,
            open,
            close,
            reference,
        }))
    }

    fn body(
        &mut self,
        f: &Function,
        targets: &BTreeMap<&str, Reference>,
        uses: &mut BTreeSet<usize>,
    ) -> Result<(), Diagnostic> {
        let t = self.tokens;
        let mut current = BTreeMap::<&str, String>::new();
        let mut locals = BTreeSet::new();
        let param = f.reference.and_then(|r| word(t, r.parameter));
        locals.extend(param);
        let mut tail = f.open + 1;
        let mut pending = None;
        for at in f.open + 1..f.close {
            let outer = self.layout.enclosing[at] == Some(f.open);
            if outer && matches!(t[at].kind, K::Semicolon | K::RBrace) {
                tail = at + 1;
                if let Some((name, next)) = pending.take() {
                    current.insert(name, next);
                }
            }
            let Some(name) = word(t, at) else { continue };
            if outer && at == tail && name == "let" && word(t, at + 1) == Some("mut") {
                if let Some(bound) = word(t, at + 2) {
                    // A pattern or an if-let never proves caller mutability.
                    if matches!(
                        t.get(at + 3).map(|token| &token.kind),
                        Some(K::Eq | K::Colon)
                    ) {
                        locals.insert(bound);
                    }
                }
            }
            if uses.remove(&at) {
                let target = targets[name];
                if !outer || !is(t, at + 1, &K::LParen) {
                    return Err(
                        self.refuse(at, "a map writeback cannot be conditional or indirect")
                    );
                }
                let close = self.close(at + 1)?;
                let start = if target.scalar
                    && at >= 3
                    && word(t, at - 3) == Some("let")
                    && word(t, at - 2).is_some()
                    && is(t, at - 1, &K::Eq)
                {
                    at - 3
                } else {
                    at
                };
                if start != tail
                    || target.scalar == (start == at)
                    || !is(t, close + 1, &K::Semicolon)
                {
                    return Err(self.refuse(
                        at,
                        "a writeback call must stand alone or bind its scalar result",
                    ));
                }
                let mut argument = at + 2;
                for _ in 0..target.position {
                    while argument < close && !is(t, argument, &K::Comma) {
                        argument = self.layout.partner[argument]
                            .filter(|&i| i > argument)
                            .unwrap_or(argument)
                            + 1;
                    }
                    argument += 1;
                    if argument >= close {
                        break;
                    }
                }
                let place = word(t, argument + 2)
                    .filter(|map| {
                        argument + 3 <= close
                            && is(t, argument, &K::Amp)
                            && word(t, argument + 1) == Some("mut")
                            && (argument + 3 == close || is(t, argument + 3, &K::Comma))
                            && locals.contains(map)
                    })
                    .ok_or_else(|| {
                        self.refuse(
                            at,
                            "expected `&mut` and a mutable local map or forwarded map parameter",
                        )
                    })?;
                if target.scalar && word(t, at - 2) == Some(place) {
                    return Err(self.refuse(at, "the scalar result cannot shadow its map"));
                }
                if (at + 2..close).any(|i| i != argument + 2 && word(t, i) == Some(place)) {
                    return Err(self.refuse(
                        at,
                        "the map cannot appear in another argument of the same call",
                    ));
                }
                self.edit(argument, argument + 2, []);
                let next = self.fresh();
                if target.scalar {
                    let returned = self.fresh();
                    self.edit(
                        start,
                        at,
                        [
                            ident("let"),
                            K::LParen,
                            t[at - 2].kind.clone(),
                            K::Comma,
                            ident(&returned),
                            K::RParen,
                            K::Eq,
                        ],
                    );
                    self.edit(
                        close + 1,
                        close + 2,
                        [
                            K::Semicolon,
                            ident("let"),
                            ident("mut"),
                            ident(&next),
                            K::Eq,
                            ident(&returned),
                            K::Semicolon,
                        ],
                    );
                } else {
                    self.edit(
                        at,
                        at + 1,
                        [ident("let"), ident("mut"), ident(&next), K::Eq, ident(name)],
                    );
                }
                pending = Some((place, next));
            } else if let ("return", Some(map)) = (name, param) {
                if !f.reference.is_some_and(|r| r.scalar)
                    || !matches!(t[at - 1].kind, K::LBrace | K::Semicolon | K::RBrace)
                {
                    return Err(self.refuse(
                        at,
                        "only a separate scalar return can give a map back early",
                    ));
                }
                let mut end = at + 1;
                while end < f.close && !is(t, end, &K::Semicolon) {
                    if matches!(t[end].kind, K::RBrace | K::RParen | K::RBracket) {
                        break;
                    }
                    end = self.layout.partner[end].filter(|&i| i > end).unwrap_or(end) + 1;
                }
                if !is(t, end, &K::Semicolon) {
                    return Err(self.refuse(at, "end a scalar return with a semicolon"));
                }
                let value = self.fresh();
                let owner = current.get(map).map_or(map, String::as_str);
                self.edit(at, at + 1, [ident("let"), ident(&value), K::Eq]);
                self.edit(
                    end,
                    end + 1,
                    [
                        K::Semicolon,
                        ident("return"),
                        K::LParen,
                        ident(&value),
                        K::Comma,
                        ident(owner),
                        K::RParen,
                        K::Semicolon,
                    ],
                );
            } else if let Some(latest) = current.get(name) {
                // A member label is not a use of the local. Never rename an
                // ambiguous binder or turn a shorthand field into another field.
                if matches!(t[at - 1].kind, K::Dot | K::ColonColon) {
                    continue;
                }
                let forwarded = at >= 2
                    && is(t, at - 2, &K::Amp)
                    && word(t, at - 1) == Some("mut")
                    && self.edits.contains_key(&(at - 2));
                // Parentheses can also introduce a tuple pattern. Admit a
                // whole map only inside a named call, never in a binding.
                let argument = self.layout.enclosing[at].is_some_and(|open| {
                    is(t, open, &K::LParen)
                        && open > 0
                        && word(t, open - 1)
                            .is_some_and(|callee| !matches!(callee, "let" | "for" | "fn" | "mut"))
                        && !is(t, at + 1, &K::Colon)
                }) && matches!(t[at - 1].kind, K::LParen | K::Comma);
                if !matches!(t[at + 1].kind, K::LBracket | K::Dot)
                    && !argument
                    && !forwarded
                    && !is(t, at - 1, &K::Eq)
                {
                    return Err(self.refuse(at, "bind the map access to a name after writeback"));
                }
                self.edit(at, at + 1, [ident(latest)]);
            }
        }
        let (Some(reference), Some(name)) = (f.reference, param) else {
            return Ok(());
        };
        let owner = current.get(name).map_or(name, String::as_str);
        if reference.scalar {
            if tail >= f.close || self.edits.contains_key(&tail) {
                return Err(self.refuse(
                    f.close,
                    "give the final scalar value a name before returning it",
                ));
            }
            let value = self.fresh();
            self.edit(
                tail,
                tail + 1,
                [ident("let"), ident(&value), K::Eq, t[tail].kind.clone()],
            );
            self.edit(
                f.close,
                f.close + 1,
                [
                    K::Semicolon,
                    K::LParen,
                    ident(&value),
                    K::Comma,
                    ident(owner),
                    K::RParen,
                    K::RBrace,
                ],
            );
        } else {
            if tail != f.close {
                return Err(self.refuse(f.close, "end a map update with a statement"));
            }
            self.edit(f.close, f.close + 1, [ident(owner), K::RBrace]);
        }
        Ok(())
    }
}
