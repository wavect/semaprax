//! A class whose methods change it, or that owns data
//! (`docs/METHOD-CALLS-V1.md`), as a record and functions, rewritten in the
//! token stream before any other form:
//!
//! ```text
//! class Cache {                              record Cache { n: i64, items: Vec<i64> }
//!     n: i64, items: Vec<i64>,
//!     fn put(self, x: i64) {                 fn Cache_put(cache: own Cache, x: i64) -> Cache {
//!         self.items.push(x);                    cache.items.push(x); cache.n += 1; cache
//!         self.n += 1;                       }
//!     }
//!     fn size(self) -> i64 { self.n }        fn Cache_size(n: i64) -> i64 { n }
//! }
//! cache.put(k);                              cache.items.push(k); cache.n += 1;
//! cache.size()                               Cache_size(cache.n)
//! ```
//!
//! A method that only reads takes the fields that it reads. One that changes
//! `self` stands where it is called, with the name it is called on for `self`
//! and names of their own for its locals, so the change is one of that name, in
//! a loop as well. One that changes `self` and returns it is a function that
//! takes the value and gives the changed one; `builder.add(x);` alone keeps the
//! change under the name. A call whose change would be lost is refused.
//!
//! A class with a parent, one that is a parent and one with type parameters stay
//! classes, and so does every class that was one before.

use std::collections::BTreeSet;

use super::uses::{change, CHANGING};
use super::{argument, before, collection, File};
use crate::ast::Span;
use crate::diagnostic::Diagnostic;
use crate::lexer::{Token, TokenKind};

mod declare;
mod inline;

use declare::{Declared, Lowered};

struct Param<'a> {
    name: &'a str,
    ty: (usize, usize),
    /// Whether the body changes it, so that it is a `let mut` where the body
    /// stands at the call.
    changed: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum Kind {
    /// Reads these fields.
    Reads(BTreeSet<usize>),
    /// Uses `self` as a value and changes nothing.
    Whole,
    /// Changes `self`.
    Changes,
    /// Changes `self` and returns it.
    Passes,
}

struct Method<'a> {
    class: &'a str,
    name: &'a str,
    free: &'a str,
    start: usize,
    keyword: usize,
    /// The parentheses of the parameters.
    open: usize,
    close: usize,
    result: Option<(usize, usize)>,
    body: usize,
    until: usize,
    end: usize,
    mode: Option<&'a str>,
    /// The token behind the type of `self`.
    behind: usize,
    params: Vec<Param<'a>>,
    /// The names that the body binds.
    locals: BTreeSet<&'a str>,
    kind: Kind,
}

/// `receiver.name(…)` where the receiver is a value of such a class.
struct Call {
    start: usize,
    dot: usize,
    end: usize,
    method: usize,
}

pub(in crate::parser) fn normalize(
    tokens: Vec<Token>,
    path: &str,
) -> Result<(Vec<Token>, bool), Diagnostic> {
    let Some(mut lowered) = declare::lower(&tokens) else {
        return Ok((tokens, false));
    };
    // Recognize Copy arguments before inlining removes their parameter types.
    // The usual alias pass respects declarations and keeps token indices stable.
    lowered.tokens = crate::parser::int_alias::normalize(lowered.tokens);
    spell_lists(&mut lowered);
    let Some(mut file) = File::of(&lowered.tokens) else {
        return Ok((tokens, false));
    };
    let Some(mut methods) = (lowered.methods.iter())
        .map(|declared| Method::new(&file, declared))
        .collect::<Option<Vec<_>>>()
    else {
        return Ok((tokens, false));
    };
    for method in &methods {
        let result = (method.result).map(|(from, to)| &file.tokens[from..to]);
        file.methods.insert((method.class, method.name), result);
    }
    let calls = calls(&file, &methods);
    classify(&file, &mut methods, &calls, &lowered.owning);
    let kinds: Vec<Kind> = methods.iter().map(|method| method.kind.clone()).collect();
    let changing = |at: usize| {
        calls.iter().any(|call| {
            call.start == at && matches!(kinds[call.method], Kind::Changes | Kind::Passes)
        })
    };
    for method in &mut methods {
        for param in &mut method.params {
            param.changed = (method.body..method.until).any(|at| {
                file.word(at) == Some(param.name) && (altered(&file, at) || changing(at))
            });
        }
    }
    let output = inline::write(&file, &methods, &calls, &lowered.owning, path)?;
    Ok((output, true))
}

/// `let mut bags = [Bag::new()];` gets its type, `: Vec<Bag>`, so that a method
/// called on a row is known.
fn spell_lists(lowered: &mut Lowered) {
    let mut found = Vec::new();
    if let Some(file) = File::of(&lowered.tokens) {
        for at in 0..file.tokens.len() {
            if file.word(at) != Some("let") {
                continue;
            }
            let name = at + 1 + usize::from(file.word(at + 1) == Some("mut"));
            let open = name + 2;
            let list = file.word(name).is_some()
                && file.is(name + 1, &TokenKind::Eq)
                && file.is(open, &TokenKind::LBracket)
                && file.is(file.next(open), &TokenKind::Semicolon);
            if !list {
                continue;
            }
            let mut end = open + 1;
            while end + 1 < file.next(open)
                && !file.is(end, &TokenKind::Comma)
                && !file.is(end, &TokenKind::Semicolon)
            {
                end = file.next(end);
            }
            let row = file.value_type(open + 1, end, 8);
            let class = row
                .filter(|ty| ty.len() == 1)
                .and_then(|ty| super::word(ty, 0));
            if let Some(class) = class {
                if lowered.methods.iter().any(|known| known.class == class) {
                    found.push((name, class.to_owned()));
                }
            }
        }
    }
    // From the end, so that the places before stay.
    for (name, class) in found.into_iter().rev() {
        let span = lowered.tokens[name].span;
        let kinds = [
            TokenKind::Colon,
            TokenKind::Ident("Vec".to_owned()),
            TokenKind::Lt,
            TokenKind::Ident(class),
            TokenKind::Gt,
        ];
        let count = kinds.len();
        let span = Span {
            start: span.end,
            ..span
        };
        let spelled = kinds.into_iter().map(|kind| Token { kind, span });
        lowered.tokens.splice(name + 1..name + 1, spelled);
        for method in &mut lowered.methods {
            for place in [&mut method.start, &mut method.keyword, &mut method.end] {
                if *place > name {
                    *place += count;
                }
            }
        }
    }
}

impl<'a> Method<'a> {
    fn new(file: &File<'a>, declared: &Declared) -> Option<Self> {
        let open = declared.keyword + 2;
        let close = file.layout.partner[open]?;
        let body = file.body(close)?;
        let result = file.is(close + 1, &TokenKind::Arrow).then(|| {
            let end = file.type_end(close + 2).unwrap_or(body);
            (close + 2, end)
        });
        let mode = file
            .word(open + 3)
            .filter(|word| matches!(*word, "own" | "borrow"));
        let class = file.word(open + 3 + usize::from(mode.is_some()))?;
        let behind = open + 4 + usize::from(mode.is_some());
        let mut method = Self {
            class,
            name: "",
            free: file.word(declared.keyword + 1)?,
            start: declared.start,
            keyword: declared.keyword,
            open,
            close,
            result,
            body,
            until: file.layout.partner[body]?,
            end: declared.end,
            mode,
            behind,
            params: params(file, behind, close)?,
            locals: BTreeSet::new(),
            kind: Kind::Whole,
        };
        debug_assert_eq!(class, declared.class);
        // The free name ends in that of the method, unless the file had it.
        let from = class.len() + 1;
        method.name = method.free.get(from..from + declared.name.len())?;
        method.locals = locals(file, body, method.until);
        Some(method)
    }

    fn param(&self, name: &str) -> Option<&Param<'a>> {
        self.params.iter().find(|param| param.name == name)
    }
}

/// The parameters behind `self`.
fn params<'a>(file: &File<'a>, behind: usize, close: usize) -> Option<Vec<Param<'a>>> {
    let mut found = Vec::new();
    let mut at = behind;
    while at < close {
        if file.is(at, &TokenKind::Comma) {
            at += 1;
            continue;
        }
        let name = file.word(at)?;
        if !file.is(at + 1, &TokenKind::Colon) {
            return None;
        }
        let mode = matches!(file.word(at + 2), Some("own" | "borrow" | "shared"));
        let start = at + 2 + usize::from(mode);
        let end = file.type_end(start).unwrap_or_else(|| {
            let mut end = start;
            while end < close && !file.is(end, &TokenKind::Comma) {
                end = file.next(end);
            }
            end
        });
        found.push(Param {
            name,
            ty: (start, end),
            changed: false,
        });
        at = end;
    }
    Some(found)
}

/// Whether the word at `at` stands for a value, not for a field or a function
/// of something.
fn free_word(file: &File<'_>, at: usize) -> bool {
    !crate::parser::list_chains::field(file.tokens, at)
        && !file.is_before(at, &TokenKind::ColonColon)
        && !file.is(at + 1, &TokenKind::ColonColon)
}

/// The names that `body..until` binds: behind `let` and `for`, in the patterns
/// of `if let` and of arms, and between the `|` of a closure.
fn locals<'a>(file: &File<'a>, body: usize, until: usize) -> BTreeSet<&'a str> {
    let mut found = BTreeSet::new();
    let mut bind = |from: usize, to: usize| {
        for at in from..to {
            let Some(name) = file.word(at) else {
                continue;
            };
            let binds = name.starts_with(|first: char| first.is_lowercase() || first == '_')
                && name != "_"
                && !matches!(name, "mut" | "own" | "borrow" | "true" | "false" | "if")
                && free_word(file, at)
                && !label(file, at)
                && !file.is(at + 1, &TokenKind::LParen);
            if binds {
                found.insert(name);
            }
        }
    };
    let mut at = body + 1;
    while at < until {
        match file.tokens[at].kind {
            TokenKind::Ident(ref word) if word == "let" || word == "for" => {
                let mut end = at + 1;
                // A `:` here is that of a type; those of a pattern are inside.
                while end < until
                    && !file.is(end, &TokenKind::Eq)
                    && !file.is(end, &TokenKind::Colon)
                    && file.word(end) != Some("in")
                {
                    end = file.next(end);
                }
                bind(at + 1, end);
            }
            TokenKind::FatArrow => {
                let mut start = at;
                while start > body + 1
                    && !matches!(
                        file.tokens[start - 1].kind,
                        TokenKind::Comma | TokenKind::LBrace | TokenKind::RBrace
                    )
                {
                    start = match file.tokens[start - 1].kind {
                        TokenKind::RParen | TokenKind::RBracket => {
                            file.layout.partner[start - 1].unwrap_or(start - 1)
                        }
                        _ => start - 1,
                    };
                }
                // `Shape::Dot { x } =>` ends in a `}` of its own.
                if file.is_before(at, &TokenKind::RBrace) {
                    start = file.layout.partner[at - 1].unwrap_or(at - 1);
                }
                let guard = (start..at).find(|index| file.word(*index) == Some("if"));
                bind(start, guard.unwrap_or(at));
            }
            TokenKind::Pipe => {
                // `|` between operands and between patterns opens nothing.
                let opens = [TokenKind::LParen, TokenKind::Comma, TokenKind::Eq]
                    .iter()
                    .any(|kind| file.is_before(at, kind));
                if opens {
                    let mut end = at + 1;
                    while end < until && !file.is(end, &TokenKind::Pipe) {
                        end += 1;
                    }
                    let mut start = at + 1;
                    while start < end {
                        let mut stop = start;
                        while stop < end
                            && !file.is(stop, &TokenKind::Colon)
                            && !file.is(stop, &TokenKind::Comma)
                        {
                            stop = file.next(stop);
                        }
                        bind(start, stop);
                        // Past the type.
                        while stop < end && !file.is(stop, &TokenKind::Comma) {
                            stop += 1;
                        }
                        start = stop + 1;
                    }
                    at = end;
                }
            }
            _ => {}
        }
        at += 1;
    }
    found
}

/// Whether the word at `at` is the name of a field in the braces of a record
/// or a pattern, `Point { x: 1 }`.
fn label(file: &File<'_>, at: usize) -> bool {
    file.is(at + 1, &TokenKind::Colon) && listed(file, at)
}

/// Whether the word at `at` begins an entry in the braces of a type.
fn listed(file: &File<'_>, at: usize) -> bool {
    [TokenKind::LBrace, TokenKind::Comma]
        .iter()
        .any(|kind| file.is_before(at, kind))
        && file.layout.enclosing[at].is_some_and(|open| {
            file.is(open, &TokenKind::LBrace)
                && open > 0
                && (file.is_before(open, &TokenKind::Gt)
                    || file
                        .word_before(open)
                        .is_some_and(|word| word.starts_with(|first: char| first.is_uppercase())))
        })
}

/// Whether the place at `at` is changed by its statement.
fn altered(file: &File<'_>, at: usize) -> bool {
    if !free_word(file, at) {
        return false;
    }
    let mut after = at + 1;
    loop {
        if file.is(after, &TokenKind::LBracket) {
            after = file.next(after);
        } else if file.is(after, &TokenKind::Dot) && file.word(after + 1).is_some() {
            if file.is(after + 2, &TokenKind::LParen) {
                return file
                    .word(after + 1)
                    .is_some_and(|word| CHANGING.contains(&word));
            }
            after += 2;
        } else {
            return file.starts(at) && file.assigns(after).is_some();
        }
    }
}

impl<'a> File<'a> {
    /// The type of a chain of fields, rows and methods.
    pub(super) fn typed(&self, start: usize, end: usize, depth: usize) -> Option<&'a [Token]> {
        let depth = depth.checked_sub(1)?;
        let name = self.word(start)?;
        let (mut ty, mut at) = match self.tokens[start + 1].kind {
            TokenKind::LParen => ((*self.results.get(name)?)?, self.next(start + 1)),
            TokenKind::LBrace if self.records.contains_key(name) => {
                (&self.tokens[start..start + 1], self.next(start + 1))
            }
            _ => (self.name_type(name, start, depth)?, start + 1),
        };
        while at < end {
            if self.is(at, &TokenKind::LBracket) {
                ty = argument(ty, &["Vec"])?;
                at = self.next(at);
            } else if self.is(at, &TokenKind::Dot) && self.is(at + 2, &TokenKind::LParen) {
                let method = self.word(at + 1)?;
                if method != "clone" {
                    let class = super::word(ty, 0).filter(|_| ty.len() == 1)?;
                    ty = (*self.methods.get(&(class, method))?)?;
                }
                at = self.next(at + 2);
            } else if self.is(at, &TokenKind::Dot) {
                ty = self.field(ty, self.word(at + 1)?)?;
                at += 2;
            } else {
                return None;
            }
        }
        (at == end).then_some(ty)
    }

    /// The type of `row` in `for row in list { … }`, where its block holds `at`.
    pub(super) fn row_type(&self, row: usize, at: usize, depth: usize) -> Option<&'a [Token]> {
        let mut open = row + 2;
        while !self.is(open, &TokenKind::LBrace) {
            open = self.next(open);
            if open >= at {
                return None;
            }
        }
        if self.layout.partner[open]? < at {
            return None;
        }
        argument(self.typed(row + 2, open, depth)?, &["Vec"])
    }

    /// Whether `start..end` is a name with fields and rows behind it, whose
    /// indexes run nothing.
    pub(super) fn place(&self, start: usize, end: usize) -> bool {
        let mut at = start + 1;
        while at < end {
            if self.is(at, &TokenKind::LBracket) && at + 2 < end {
                let index = matches!(
                    self.tokens[at + 1].kind,
                    TokenKind::Ident(_) | TokenKind::Int(_) | TokenKind::Usize(_)
                );
                if !index || !self.is(at + 2, &TokenKind::RBracket) {
                    return false;
                }
                at += 3;
            } else if self.is(at, &TokenKind::Dot) && !self.is(at + 2, &TokenKind::LParen) {
                at += 2;
            } else {
                return false;
            }
        }
        at == end && self.word(start).is_some()
    }
}

fn calls(file: &File<'_>, methods: &[Method<'_>]) -> Vec<Call> {
    let names: BTreeSet<&str> = methods.iter().map(|method| method.name).collect();
    let mut found = Vec::new();
    for dot in 1..file.tokens.len() {
        let name = file.word(dot + 1).filter(|name| names.contains(name));
        let Some(name) =
            name.filter(|_| file.is(dot, &TokenKind::Dot) && file.is(dot + 2, &TokenKind::LParen))
        else {
            continue;
        };
        let start = crate::parser::list_chains::value_start(file.tokens, dot);
        let typed = start.and_then(|start| Some((start, file.typed(start, dot, 8)?)));
        let Some((start, ty)) = typed.filter(|(_, ty)| ty.len() == 1) else {
            continue;
        };
        let method = methods
            .iter()
            .position(|method| Some(method.class) == super::word(ty, 0) && method.name == name);
        if let Some(method) = method {
            found.push(Call {
                start,
                dot,
                end: file.next(dot + 2),
                method,
            });
        }
    }
    found
}

/// Set the kind of each method.
fn classify(
    file: &File<'_>,
    methods: &mut [Method<'_>],
    calls: &[Call],
    owning: &BTreeSet<String>,
) {
    // The uses of `self`.
    let uses: Vec<Vec<usize>> = methods
        .iter()
        .map(|method| {
            (method.behind..method.end)
                .filter(|at| file.word(*at) == Some("self") && free_word(file, *at))
                .collect()
        })
        .collect();
    let empty = Vec::new();
    let mut changes: Vec<bool> = Vec::new();
    for (method, uses) in methods.iter().zip(&uses) {
        let fields = file.records.get(method.class).unwrap_or(&empty);
        changes.push(uses.iter().any(|at| {
            let field = (file.word(at + 2)).filter(|_| file.is(at + 1, &TokenKind::Dot));
            let field = field.and_then(|name| fields.iter().find(|field| field.name == name));
            match field {
                Some(field) => change(file, *at, field.ty).is_some(),
                None => file.starts(*at) && file.is(at + 1, &TokenKind::Eq),
            }
        }));
    }
    // A method that calls one that changes `self` or a part of it.
    let first = |at: usize| calls.iter().filter(move |call| call.start == at);
    loop {
        let more = (0..methods.len()).find(|index| {
            !changes[*index]
                && uses[*index].iter().any(|at| {
                    first(*at).any(|call| changes[call.method] && file.place(*at, call.dot))
                })
        });
        let Some(index) = more else {
            break;
        };
        changes[index] = true;
    }
    for (method, changes) in methods.iter_mut().zip(&changes) {
        method.kind = match changes {
            true if passes(file, method) => Kind::Passes,
            true => Kind::Changes,
            false => Kind::Reads(BTreeSet::new()),
        };
    }
    // What the reading ones take: the smallest sets that agree.
    loop {
        let mut more = None;
        for (index, uses) in uses.iter().enumerate() {
            let Kind::Reads(known) = &methods[index].kind else {
                continue;
            };
            let read = reads(file, methods, index, uses, calls, owning);
            if read.as_ref() != Some(known) {
                more = Some((index, read.map_or(Kind::Whole, Kind::Reads)));
                break;
            }
        }
        let Some((index, kind)) = more else {
            return;
        };
        methods[index].kind = kind;
    }
}

/// Whether every value of the method is `self`.
fn passes(file: &File<'_>, method: &Method<'_>) -> bool {
    let own = method
        .result
        .is_some_and(|(from, to)| to == from + 1 && file.word(from) == Some(method.class));
    let ends = |at: usize| {
        [TokenKind::Semicolon, TokenKind::RBrace, TokenKind::Comma]
            .iter()
            .any(|kind| file.is(at, kind))
    };
    let returns = (method.body..method.until)
        .filter(|at| file.word(*at) == Some("return"))
        .all(|at| file.word(at + 1) == Some("self") && ends(at + 2));
    let last = method.until - 1;
    let tail = file.word(last) == Some("self") && file.starts(last)
        || file.is(last, &TokenKind::Semicolon)
            && file.word_before(last) == Some("self")
            && file.word_before(last - 1) == Some("return");
    own && returns && tail
}

/// The fields that the method reads, or `None` where it takes `self` whole.
fn reads(
    file: &File<'_>,
    methods: &[Method<'_>],
    index: usize,
    uses: &[usize],
    calls: &[Call],
    owning: &BTreeSet<String>,
) -> Option<BTreeSet<usize>> {
    let method = &methods[index];
    let fields = file.records.get(method.class)?;
    let gives =
        |(from, to): (usize, usize)| (from..to).any(|at| file.word(at) == Some(method.class));
    if method.mode == Some("own") || method.result.is_some_and(gives) {
        return None;
    }
    let mut found = BTreeSet::new();
    for &at in uses {
        if !file.is(at + 1, &TokenKind::Dot) {
            return None;
        }
        if let Some(call) = calls
            .iter()
            .find(|call| call.start == at && call.dot == at + 1)
        {
            match &methods[call.method].kind {
                Kind::Reads(more) => found.extend(more.iter().copied()),
                _ => return None,
            }
            continue;
        }
        let name = file.word(at + 2)?;
        let field = fields.iter().position(|field| field.name == name)?;
        let ty = fields[field].ty;
        let owned = borrowed(file, ty, owning)?;
        // The field itself is given away.
        let alone = !matches!(
            file.tokens[at + 3].kind,
            TokenKind::Dot | TokenKind::LBracket
        );
        let argument =
            file.layout.enclosing[at].is_some_and(|open| file.is(open, &TokenKind::LParen));
        if owned && alone && file.word_before(at) != Some("in") && !argument {
            return None;
        }
        found.insert(field);
    }
    Some(found)
}

/// Whether a parameter of `ty` borrows; `None` where the body has to decide.
fn borrowed(file: &File<'_>, ty: &[Token], owning: &BTreeSet<String>) -> Option<bool> {
    if collection(ty) {
        return Some(true);
    }
    let name = super::word(ty, 0)?;
    if ty.len() == 1 {
        return match owning.contains(name) {
            true => file.owns(name).then_some(true),
            false => Some(false),
        };
    }
    let data = (0..ty.len()).any(|at| {
        super::word(ty, at).is_some_and(|word| {
            owning.contains(word) || matches!(word, "Vec" | "Map" | "Set" | "string" | "Bytes")
        })
    });
    (!data).then_some(false)
}
