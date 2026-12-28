//! The functions that stand for the methods, and each call as one of them or as
//! the body of the method.

use std::collections::{BTreeMap, BTreeSet};

use super::{before, free_word, label, listed, Call, File, Kind, Method};
use crate::ast::Span;
use crate::diagnostic::Diagnostic;
use crate::lexer::{Token, TokenKind};

/// The most bodies that stand at calls, and the most tokens of a file with them.
const BODIES: usize = 4_096;
const TOKENS: usize = 1 << 20;

/// Words that name no parameter.
const RESERVED: [&str; 24] = [
    "record", "class", "variant", "match", "own", "borrow", "shared", "module", "use", "result",
    "map", "set", "vec", "string", "type", "test", "law", "protocol", "resource", "permit", "for",
    "loop", "while", "outcome",
];

/// What `self` is in the tokens that are written.
#[derive(Clone, Default)]
enum Own {
    #[default]
    Nothing,
    Place(Vec<Token>),
    /// The parameter for each field.
    Fields(BTreeMap<usize, String>),
}

#[derive(Clone, Default)]
struct Names<'a> {
    own: Own,
    /// The locals of a body that stands at a call.
    renamed: BTreeMap<&'a str, String>,
    /// What `return;` gives in a function for a method without a result.
    gives: Option<String>,
}

/// The first token of a statement in the source, and where its first token
/// stands in the output.
type Line = Option<(usize, usize)>;

struct Writer<'f, 'a> {
    file: &'f File<'a>,
    methods: &'f [Method<'a>],
    calls: &'f [Call],
    /// The calls that start at a token, the inner ones first.
    starts: BTreeMap<usize, Vec<usize>>,
    owning: &'f BTreeSet<String>,
    copies: BTreeSet<&'a str>,
    path: &'f str,
    taken: BTreeSet<String>,
    /// The methods whose bodies are being written.
    within: Vec<usize>,
    /// Whether the body of each method stands at some call.
    stands: Vec<bool>,
    bodies: usize,
}

/// One way through a statement: what stands before its `{`, and the block or
/// the value of an arm.
struct Way {
    head: (usize, usize),
    from: usize,
    to: usize,
    block: bool,
}

/// Whether each method is called from outside the methods, or from one that is
/// or that is a function of its own.
fn standing(methods: &[Method<'_>], calls: &[Call]) -> Vec<bool> {
    let caller = |call: &Call| {
        methods
            .iter()
            .position(|method| method.start <= call.start && call.start < method.end)
    };
    let mut found = vec![false; methods.len()];
    loop {
        let mut more = false;
        for call in calls {
            let from =
                caller(call).is_none_or(|from| found[from] || methods[from].kind != Kind::Changes);
            if from && !std::mem::replace(&mut found[call.method], true) {
                more = true;
            }
        }
        if !more {
            return found;
        }
    }
}

/// Only snapshot types known to copy. Binding an owner just to read it
/// would move it away from the caller. Unknown types keep their old treatment.
fn copies<'a>(ty: &'a [Token], mut known: impl FnMut(&'a str) -> bool) -> bool {
    !ty.is_empty()
        && ty.iter().all(|token| match &token.kind {
            TokenKind::Ident(name) => {
                crate::parser::casts::scalar_word(name).is_some()
                    || matches!(name.as_str(), "Option" | "Result")
                    || known(name)
            }
            TokenKind::Lt
            | TokenKind::Gt
            | TokenKind::Comma
            | TokenKind::LParen
            | TokenKind::RParen => true,
            _ => false,
        })
}

/// At this point tuple cases have not yet become named fields. Inspect
/// both spellings, including cases with no payload and explicit identities.
fn payloads<'a>(file: &File<'a>, open: usize) -> Option<Vec<&'a [Token]>> {
    let close = file.layout.partner[open]?;
    let mut at = open + 1;
    let mut types = Vec::new();
    while at < close {
        if file.is(at, &TokenKind::At)
            && file.word(at + 1) == Some("id")
            && file.is(at + 2, &TokenKind::LParen)
        {
            at = file.next(at + 2);
        }
        file.word(at)?;
        at += 1;
        if file.is(at, &TokenKind::LBrace) {
            if !file.is(at + 1, &TokenKind::RBrace) {
                types.extend(file.fields(at)?.into_iter().map(|field| field.ty));
            }
            at = file.next(at);
        } else if file.is(at, &TokenKind::LParen) {
            let end = file.layout.partner[at]?;
            types.push(&file.tokens[at + 1..end]);
            at = end + 1;
        }
        if at != close && !file.is(at, &TokenKind::Comma) {
            return None;
        }
        at += 1;
    }
    Some(types)
}

/// Each type becomes known once all its field types are known. Notify just
/// the declarations waiting on it. Unknown owners and cycles stay unresolved.
fn copy_types<'a>(file: &File<'a>) -> BTreeSet<&'a str> {
    let records = file.records.iter().map(|(&name, fields)| {
        (
            name,
            fields.iter().map(|field| field.ty).collect::<Vec<_>>(),
        )
    });
    let variants = (0..file.tokens.len()).filter_map(|at| {
        if file.word(at) != Some("variant") || !file.is(at + 2, &TokenKind::LBrace) {
            return None;
        }
        Some((file.word(at + 1)?, payloads(file, at + 2)?))
    });
    let mut waiting = BTreeMap::<&str, Vec<&str>>::new();
    let mut remaining = BTreeMap::new();
    let mut ready = Vec::new();
    for (name, fields) in records.chain(variants) {
        let mut needs = BTreeSet::new();
        if !fields.into_iter().all(|ty| {
            copies(ty, |inner| {
                needs.insert(inner);
                true
            })
        }) {
            continue;
        }
        if needs.is_empty() {
            ready.push(name);
        } else {
            for &inner in &needs {
                waiting.entry(inner).or_default().push(name);
            }
            remaining.insert(name, needs);
        }
    }
    let mut known = BTreeSet::new();
    while let Some(name) = ready.pop() {
        known.insert(name);
        for outer in waiting.remove(name).unwrap_or_default() {
            if let Some(needs) = remaining.get_mut(outer) {
                if needs.remove(name) && needs.is_empty() {
                    ready.push(outer);
                }
            }
        }
    }
    known
}

pub(super) fn write(
    file: &File<'_>,
    methods: &[Method<'_>],
    calls: &[Call],
    owning: &BTreeSet<String>,
    path: &str,
) -> Result<Vec<Token>, Diagnostic> {
    let mut starts: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (index, call) in calls.iter().enumerate() {
        starts.entry(call.start).or_default().push(index);
    }
    let taken = (0..file.tokens.len())
        .filter_map(|at| file.word(at).map(str::to_owned))
        .collect();
    let mut writer = Writer {
        file,
        methods,
        calls,
        starts,
        owning,
        copies: copy_types(file),
        path,
        taken,
        within: Vec::new(),
        stands: standing(methods, calls),
        bodies: 0,
    };
    let mut output = Vec::with_capacity(file.tokens.len() * 2);
    let mut from = 0;
    for (index, method) in methods.iter().enumerate() {
        writer.emit(from, method.start, &Names::default(), &mut output)?;
        writer.function(index, &mut output)?;
        from = method.end;
    }
    writer.emit(from, file.tokens.len(), &Names::default(), &mut output)?;
    Ok(output)
}

fn push(kind: TokenKind, span: Span, output: &mut Vec<Token>) {
    output.push(Token { kind, span });
}

fn ident(name: &str, span: Span, output: &mut Vec<Token>) {
    push(TokenKind::Ident(name.to_owned()), span, output);
}

/// `LruCache` as `lru_cache`.
fn lower_case(class: &str) -> String {
    let mut name = String::new();
    for c in class.chars() {
        if c.is_uppercase() && !name.is_empty() && !name.ends_with('_') {
            name.push('_');
        }
        name.extend(c.to_lowercase());
    }
    name
}

impl<'a> Writer<'_, 'a> {
    fn refuse(&self, at: usize, message: String, help: String) -> Diagnostic {
        Diagnostic::error("SPX-P106", message, self.file.tokens[at].span)
            .at_path(self.path)
            .with_help(help)
    }

    fn fresh(&mut self, base: &str) -> String {
        let mut name = base.to_owned();
        let mut number = 2usize;
        while !self.taken.insert(name.clone()) {
            name = format!("{base}_{number}");
            number += 1;
        }
        name
    }

    /// `name`, or another one where the method has it as a name of its own.
    fn parameter(&mut self, name: &str, other: &str, method: &Method<'a>) -> String {
        let file = self.file;
        let used = (method.keyword..method.end)
            .any(|at| file.word(at) == Some(name) && free_word(file, at) && !label(file, at));
        if used || RESERVED.contains(&name) {
            self.fresh(other)
        } else {
            name.to_owned()
        }
    }

    /// The function that stands for the method `index`.
    fn function(&mut self, index: usize, output: &mut Vec<Token>) -> Result<(), Diagnostic> {
        let file = self.file;
        let methods = self.methods;
        let method = &methods[index];
        let own = method.open + 1;
        let span = before(file.tokens[own].span);
        let snake = lower_case(method.class);
        if matches!(method.kind, Kind::Changes | Kind::Passes) {
            let clause = (method.close..method.body)
                .find(|at| matches!(file.word(*at), Some("requires" | "ensures")));
            if let Some(at) = clause {
                return Err(self.refuse(
                    at,
                    format!("`{}` changes `self` and states a condition", method.name),
                    "a method that changes `self` stands where it is called: check the condition \
                     in its body, `assert(condition);`, or on a method that only reads"
                        .to_owned(),
                ));
            }
        }
        // Without a call its body stands here, so that it is checked.
        if method.kind == Kind::Changes && self.stands[index] {
            return Ok(());
        }
        output.extend_from_slice(&file.tokens[method.start..=method.open]);
        let rest = method.behind + usize::from(file.is(method.behind, &TokenKind::Comma));
        let mut names = Names::default();
        let mut first = None;
        let mut gives = None;
        match &method.kind {
            Kind::Reads(fields) => {
                let mut known = BTreeMap::new();
                for &field in fields {
                    let declared = &file.records[method.class][field];
                    let name = self.parameter(
                        declared.name,
                        &format!("{snake}_{}", declared.name),
                        method,
                    );
                    ident(&name, span, output);
                    push(TokenKind::Colon, span, output);
                    if super::borrowed(file, declared.ty, self.owning) == Some(true) {
                        ident("borrow", span, output);
                    }
                    for token in declared.ty {
                        push(token.kind.clone(), span, output);
                    }
                    push(TokenKind::Comma, span, output);
                    known.insert(field, name);
                }
                names.own = Own::Fields(known);
            }
            kind => {
                let name = self.parameter(&snake, &format!("{snake}_value"), method);
                ident(&name, file.tokens[own].span, output);
                push(TokenKind::Colon, span, output);
                let owned = self.owning.contains(method.class);
                let changes = *kind != Kind::Whole;
                if changes && owned {
                    ident("own", span, output);
                } else if let Some(mode) = method.mode.filter(|_| !changes) {
                    // Of no width where a parse before chose it.
                    ident(mode, file.tokens[own + 2].span, output);
                }
                ident(method.class, span, output);
                push(TokenKind::Comma, span, output);
                let mut held = name.clone();
                if changes && !owned {
                    held = self.fresh(&format!("{name}_next"));
                    first = Some((held.clone(), name));
                }
                if *kind == Kind::Changes && method.result.is_none() {
                    gives = Some(held.clone());
                }
                names.own = Own::Place(vec![Token {
                    kind: TokenKind::Ident(held),
                    span,
                }]);
            }
        }
        // `f(a, )` is `f(a)`.
        if rest >= method.close
            && matches!(output.last(), Some(token) if token.kind == TokenKind::Comma)
        {
            output.pop();
        }
        names.gives.clone_from(&gives);
        self.within.push(index);
        self.emit(rest, method.close + 1, &names, output)?;
        if gives.is_some() {
            push(TokenKind::Arrow, span, output);
            ident(method.class, span, output);
        }
        self.emit(method.close + 1, method.body + 1, &names, output)?;
        if let Some((held, name)) = first {
            for word in ["let", "mut", held.as_str()] {
                ident(word, span, output);
            }
            push(TokenKind::Eq, span, output);
            ident(&name, span, output);
            push(TokenKind::Semicolon, span, output);
        }
        self.emit(method.body + 1, method.until, &names, output)?;
        if let Some(held) = gives {
            let place = before(file.tokens[method.until].span);
            self.finish(method.until, output);
            ident(&held, place, output);
        }
        self.within.pop();
        self.emit(method.until, method.end, &names, output)
    }

    /// The `;` that the last statement before `end` leaves out.
    fn finish(&self, end: usize, output: &mut Vec<Token>) {
        let file = self.file;
        let ended = [TokenKind::LBrace, TokenKind::RBrace, TokenKind::Semicolon]
            .iter()
            .any(|kind| file.is_before(end, kind));
        if !ended {
            push(TokenKind::Semicolon, before(file.tokens[end].span), output);
        }
    }

    /// The outermost call that starts at `at` and ends in the range.
    fn outer(&self, at: usize, end: usize) -> Option<usize> {
        let calls = self.starts.get(&at)?;
        let within = |index: &&usize| self.calls[**index].end <= end;
        calls.iter().filter(within).copied().last()
    }

    fn emit(
        &mut self,
        start: usize,
        end: usize,
        names: &Names<'a>,
        output: &mut Vec<Token>,
    ) -> Result<(), Diagnostic> {
        let file = self.file;
        let mut line = None;
        let mut at = start;
        while at < end {
            if file.starts(at) {
                line = Some((at, output.len()));
                if let Some(after) = self.statement(at, end, names, output)? {
                    at = after;
                    continue;
                }
            }
            if let Some(index) = self.outer(at, end) {
                self.value(index, names, line, output)?;
                at = self.calls[index].end;
                continue;
            }
            at = self.token(at, names, output);
        }
        if output.len() > TOKENS {
            return Err(self.large(start));
        }
        Ok(())
    }

    fn large(&self, at: usize) -> Diagnostic {
        self.refuse(
            at,
            "the bodies of the methods that change `self` are too many".to_owned(),
            "a method that changes `self` stands at each call: call it in a loop, or in fewer \
             places"
                .to_owned(),
        )
    }

    /// One token that starts no call; the token behind it.
    fn token(&self, at: usize, names: &Names<'a>, output: &mut Vec<Token>) -> usize {
        let file = self.file;
        let token = &file.tokens[at];
        let Some(word) = file.word(at).filter(|_| free_word(file, at)) else {
            output.push(token.clone());
            return at + 1;
        };
        if word == "self" {
            match &names.own {
                Own::Nothing => {}
                Own::Place(place) => {
                    // The place that the call names, where `self` stands.
                    output.extend(place.iter().map(|part| Token {
                        kind: part.kind.clone(),
                        span: token.span,
                    }));
                    return at + 1;
                }
                Own::Fields(known) => {
                    let field = file.word(at + 2).and_then(|name| self.field(name, known));
                    if let Some(name) = field {
                        ident(name, token.span.merge(file.tokens[at + 2].span), output);
                        return at + 3;
                    }
                }
            }
        }
        if word == "return" {
            output.push(token.clone());
            if let Some(gives) = names.gives.as_ref().filter(|_| {
                file.is(at + 1, &TokenKind::Semicolon) || file.is(at + 1, &TokenKind::RBrace)
            }) {
                ident(gives, before(file.tokens[at + 1].span), output);
            }
            return at + 1;
        }
        let Some(name) = names.renamed.get(word).filter(|_| !label(file, at)) else {
            output.push(token.clone());
            return at + 1;
        };
        // `Point { x }` names the field and the value.
        if listed(file, at)
            && (file.is(at + 1, &TokenKind::Comma) || file.is(at + 1, &TokenKind::RBrace))
        {
            ident(word, before(token.span), output);
            push(TokenKind::Colon, before(token.span), output);
        }
        ident(name, token.span, output);
        at + 1
    }

    /// The parameter for the field `name` of the class that is written.
    fn field<'k>(&self, name: &str, known: &'k BTreeMap<usize, String>) -> Option<&'k String> {
        let class = self.methods[*self.within.last()?].class;
        let fields = self.file.records.get(class)?;
        known.get(&fields.iter().position(|field| field.name == name)?)
    }

    /// A statement that is a call which changes what it is called on, or a chain
    /// of those: `cache.put(k, v);`, `b.add(x).add(y);` and `b = b.add(x);`. The
    /// token behind it.
    fn statement(
        &mut self,
        at: usize,
        end: usize,
        names: &Names<'a>,
        output: &mut Vec<Token>,
    ) -> Result<Option<usize>, Diagnostic> {
        let file = self.file;
        let mut start = at;
        let mut assigned = false;
        if self.outer(at, end).is_none() {
            // `b = b.add(x);`
            let equals = (at..end.min(at + 16)).find(|index| file.is(*index, &TokenKind::Eq));
            let Some(equals) = equals.filter(|equals| {
                let same = |index: usize| {
                    let other = equals + 1 + index - at;
                    (file.tokens.get(other))
                        .is_some_and(|token| token.kind == file.tokens[index].kind)
                };
                file.place(at, *equals) && (at..*equals).all(same)
            }) else {
                return Ok(None);
            };
            start = equals + 1;
            assigned = true;
        }
        let Some(outer) = self.outer(start, end) else {
            return Ok(None);
        };
        let after = self.calls[outer].end;
        // The value of an arm gets a block.
        let arm = file.is_before(at, &TokenKind::FatArrow);
        let ending = &self.methods[self.calls[outer].method];
        let silent = ending.kind == Kind::Changes && ending.result.is_none();
        let ends = file.is(after, &TokenKind::Semicolon)
            || silent && file.is(after, &TokenKind::RBrace)
            || arm && (file.is(after, &TokenKind::Comma) || file.is(after, &TokenKind::RBrace));
        let chain: Vec<usize> = (self.starts[&start].iter().copied())
            .filter(|index| self.calls[*index].end <= after)
            .collect();
        let first = &self.calls[chain[0]];
        let joined = chain
            .windows(2)
            .all(|pair| self.calls[pair[1]].dot == self.calls[pair[0]].end);
        if !ends || !joined || !file.place(start, first.dot) {
            return Ok(None);
        }
        if assigned && start + (start - 1 - at) != first.dot {
            return Ok(None);
        }
        let methods = self.methods;
        let kind = |index: &usize| &methods[self.calls[*index].method].kind;
        let (last, rest) = (&chain[chain.len() - 1], &chain[..chain.len() - 1]);
        let last_fits = *kind(last) == Kind::Passes || !assigned && *kind(last) == Kind::Changes;
        if !last_fits || rest.iter().any(|index| *kind(index) != Kind::Passes) {
            return Ok(None);
        }
        // The value of an arm that has one.
        let result = methods[self.calls[*last].method].result.is_some();
        if arm && *kind(last) == Kind::Changes && result && !file.is(after, &TokenKind::Semicolon) {
            return Ok(None);
        }
        let receiver = (start, first.dot);
        let span = before(file.tokens[at].span);
        if arm {
            push(TokenKind::LBrace, span, output);
        }
        for index in chain {
            let method = &methods[self.calls[index].method];
            if method.kind == Kind::Changes && method.result.is_some() {
                let name = self.fresh(&format!("_{}", method.name));
                ident("let", span, output);
                ident(&name, span, output);
                push(TokenKind::Eq, span, output);
                push(TokenKind::LBrace, span, output);
                self.inline(index, receiver, names, output)?;
                push(TokenKind::RBrace, span, output);
                push(TokenKind::Semicolon, span, output);
            } else {
                self.inline(index, receiver, names, output)?;
            }
        }
        if arm {
            push(TokenKind::RBrace, span, output);
        }
        Ok(Some(
            after + usize::from(file.is(after, &TokenKind::Semicolon)),
        ))
    }

    /// A call as a value.
    fn value(
        &mut self,
        index: usize,
        names: &Names<'a>,
        line: Line,
        output: &mut Vec<Token>,
    ) -> Result<(), Diagnostic> {
        let file = self.file;
        let calls = self.calls;
        let methods = self.methods;
        let call = &calls[index];
        let method = &methods[call.method];
        let span = file.tokens[call.dot + 1].span;
        let empty = before(span);
        let place = file.place(call.start, call.dot);
        let arguments = (call.dot + 3, call.end - 1);
        let none = arguments.0 == arguments.1;
        match &method.kind {
            Kind::Reads(fields) => {
                let mut receiver = Vec::new();
                let whole = place && call.dot == call.start + 1;
                let known = match &names.own {
                    Own::Fields(known) if whole && file.word(call.start) == Some("self") => {
                        Some(known)
                    }
                    _ => None,
                };
                if place && known.is_none() {
                    self.emit(call.start, call.dot, names, &mut receiver)?;
                } else if !place {
                    // `made().size()`
                    let made = self.fresh(&format!("{}_value", lower_case(method.class)));
                    push(TokenKind::LBrace, empty, output);
                    ident("let", empty, output);
                    ident(&made, empty, output);
                    push(TokenKind::Eq, empty, output);
                    self.emit(call.start, call.dot, names, output)?;
                    push(TokenKind::Semicolon, empty, output);
                    receiver.push(Token {
                        kind: TokenKind::Ident(made),
                        span: empty,
                    });
                }
                ident(method.free, span, output);
                output.push(file.tokens[call.dot + 2].clone());
                for (count, field) in fields.iter().enumerate() {
                    if count > 0 {
                        push(TokenKind::Comma, empty, output);
                    }
                    match known.and_then(|known| known.get(field)) {
                        Some(name) => ident(name, empty, output),
                        None => {
                            output.extend(receiver.iter().cloned());
                            push(TokenKind::Dot, empty, output);
                            ident(file.records[method.class][*field].name, empty, output);
                        }
                    }
                }
                if !none && !fields.is_empty() {
                    push(TokenKind::Comma, empty, output);
                }
                self.emit(arguments.0, call.end, names, output)?;
                if !place {
                    push(TokenKind::RBrace, empty, output);
                }
                Ok(())
            }
            kind @ (Kind::Whole | Kind::Passes) => {
                if *kind == Kind::Passes && place {
                    self.unused(call, method)?;
                }
                ident(method.free, span, output);
                output.push(file.tokens[call.dot + 2].clone());
                self.emit(call.start, call.dot, names, output)?;
                if !none {
                    push(TokenKind::Comma, empty, output);
                }
                self.emit(arguments.0, call.end, names, output)
            }
            Kind::Changes => self.changed(index, names, line, output),
        }
    }

    /// The value of a call that changes what it is called on: a block with the
    /// body.
    fn changed(
        &mut self,
        index: usize,
        names: &Names<'a>,
        line: Line,
        output: &mut Vec<Token>,
    ) -> Result<(), Diagnostic> {
        let file = self.file;
        let calls = self.calls;
        let methods = self.methods;
        let call = &calls[index];
        let method = &methods[call.method];
        let empty = before(file.tokens[call.dot + 1].span);
        if !file.place(call.start, call.dot) {
            return Err(self.refuse(
                call.dot + 1,
                format!("`{}` changes a value that has no name", method.name),
                format!(
                    "the change would be lost: `let mut value = …;` and then \
                     `value.{}(…)`",
                    method.name
                ),
            ));
        }
        let ty = method.result.map(|(from, to)| &file.tokens[from..to]);
        let mut block = Vec::new();
        push(TokenKind::LBrace, empty, &mut block);
        self.inline(index, (call.start, call.dot), names, &mut block)?;
        push(TokenKind::RBrace, empty, &mut block);
        let goes_on = [TokenKind::Dot, TokenKind::Question, TokenKind::LBracket]
            .iter()
            .any(|kind| file.is(call.end, kind))
            || file.word(call.end) == Some("as");
        let typed = |name: &str, block: Vec<Token>, output: &mut Vec<Token>| {
            ident(name, empty, output);
            for (count, token) in ty.unwrap_or_default().iter().enumerate() {
                if count == 0 {
                    push(TokenKind::Colon, empty, output);
                }
                push(token.kind.clone(), empty, output);
            }
            push(TokenKind::Eq, empty, output);
            output.extend(block);
        };
        if goes_on {
            // A block has no methods: its value gets a name before the statement,
            // where nothing of the statement runs before it.
            let place = line.filter(|(from, _)| self.leads(*from, call.start));
            let Some((_, place)) = place else {
                return Err(self.refuse(
                    call.dot + 1,
                    format!("`{}` changes `self` in the middle of a value", method.name),
                    format!(
                        "give the result a name first: `let value = {}.{}(…);`",
                        file.word(call.start).unwrap_or("value"),
                        method.name
                    ),
                ));
            };
            let name = self.fresh(&format!("{}_value", method.name));
            let mut named = Vec::new();
            ident("let", empty, &mut named);
            typed(&name, block, &mut named);
            push(TokenKind::Semicolon, empty, &mut named);
            let behind = output.split_off(place);
            output.extend(named);
            output.extend(behind);
            ident(&name, file.tokens[call.dot + 1].span, output);
            return Ok(());
        }
        // `let v = cache.take();` spells the type.
        let bound = file.is(call.end, &TokenKind::Semicolon)
            && file.is_before(call.start, &TokenKind::Eq)
            && matches!(file.word(call.start.saturating_sub(3)), Some("let" | "mut"));
        if bound && ty.is_some() {
            output.pop();
            if let Some(Token {
                kind: TokenKind::Ident(name),
                span,
            }) = output.pop()
            {
                typed(&name, block, output);
                let first = output.iter().rposition(|token| {
                    token.span == empty && token.kind == TokenKind::Ident(name.clone())
                });
                if let Some(first) = first {
                    output[first].span = span;
                }
                return Ok(());
            }
        }
        // `if let Some(x) = stack.pop()`: `None` and `Some(x)` alone show no
        // type, so the value gets a name with one.
        let outcome =
            ty.is_some_and(|ty| matches!(super::super::word(ty, 0), Some("Option" | "Result")));
        if outcome {
            let name = self.fresh(&format!("{}_value", method.name));
            push(TokenKind::LBrace, empty, output);
            ident("let", empty, output);
            typed(&name, block, output);
            push(TokenKind::Semicolon, empty, output);
            ident(&name, empty, output);
            push(TokenKind::RBrace, empty, output);
            return Ok(());
        }
        output.extend(block);
        Ok(())
    }

    /// Whether nothing that can change anything stands in `from..to`, the start
    /// of a statement that runs once.
    fn leads(&self, from: usize, to: usize) -> bool {
        let file = self.file;
        !file.is(from.saturating_sub(1), &TokenKind::FatArrow)
            && (from..to).all(|at| match &file.tokens[at].kind {
                TokenKind::Ident(word) => {
                    !matches!(word.as_str(), "while" | "else" | "loop" | "self")
                }
                TokenKind::LParen
                | TokenKind::Eq
                | TokenKind::Colon
                | TokenKind::Comma
                | TokenKind::Lt
                | TokenKind::Gt
                | TokenKind::Int(_)
                | TokenKind::String(_) => true,
                // `total += queue.next().cost;`
                TokenKind::Plus
                | TokenKind::Minus
                | TokenKind::Star
                | TokenKind::Slash
                | TokenKind::Percent => file.is(at + 1, &TokenKind::Eq),
                _ => false,
            })
    }

    /// `let more = builder.add(x);` gives `builder` away: a later use would see
    /// the value of before, so there is none.
    fn unused(&self, call: &Call, method: &Method<'a>) -> Result<(), Diagnostic> {
        let file = self.file;
        let root = file.word(call.start).unwrap_or_default();
        let mut later = call.dot != call.start + 1 || root == "self";
        // Out to the body of the function.
        let mut inside = call.start;
        while let Some(open) = file.layout.enclosing[inside] {
            inside = open;
            if !file.is(open, &TokenKind::LBrace) {
                continue;
            }
            let until = file.layout.partner[open].unwrap_or(open);
            later |= (call.end..until).any(|at| file.word(at) == Some(root) && free_word(file, at));
            // The block that binds the name.
            let bound = (open..call.start).any(|at| {
                file.word(at) == Some(root) && matches!(file.word_before(at), Some("let" | "mut"))
            });
            if bound {
                break;
            }
            // A loop comes back to the call.
            let mut head = open;
            while head > 0 && !file.starts(head) {
                head -= 1;
            }
            later |= matches!(file.word(head), Some("while" | "for" | "loop"));
        }
        if !later {
            return Ok(());
        }
        Err(self.refuse(
            call.dot + 1,
            format!(
                "`{}` changes `{root}` and returns it, and `{root}` is used again",
                method.name
            ),
            format!(
                "keep the change under the name, `{root}.{}(…);`, and then use `{root}`",
                method.name
            ),
        ))
    }

    /// Whether the name at `at` can be changed there.
    fn changeable(&self, at: usize, method: &Method<'a>) -> Result<(), Diagnostic> {
        let file = self.file;
        let name = file.word(at).unwrap_or_default();
        if name == "self" {
            return Ok(());
        }
        for found in (1..at).rev() {
            if file.word(found) == Some("fn") {
                break;
            }
            if file.word(found) != Some(name) || !free_word(file, found) {
                continue;
            }
            // A binding of a block that ended before.
            let over = file.layout.enclosing[found]
                .filter(|open| file.is(*open, &TokenKind::LBrace))
                .and_then(|open| file.layout.partner[open])
                .is_some_and(|close| close < at);
            if over {
                continue;
            }
            let help = match file.word_before(found) {
                Some("mut") => return Ok(()),
                Some("let") => format!("declare it with `let mut {name} = …;`"),
                Some("for") => format!(
                    "the loop lends `{name}`: count the rows, `for i in 0..list.len()`, and call \
                     `list[i].{}(…);`",
                    method.name
                ),
                _ => {
                    let parameter = file.is(found + 1, &TokenKind::Colon)
                        && (file.is_before(found, &TokenKind::LParen)
                            || file.is_before(found, &TokenKind::Comma));
                    if !parameter {
                        continue;
                    }
                    if self.owning.contains(method.class) {
                        return Ok(());
                    }
                    format!(
                        "a parameter is a copy: `let mut changed = {name};`, then \
                         `changed.{}(…);`, and return `changed`",
                        method.name
                    )
                }
            };
            return Err(self.refuse(
                at,
                format!("`{}` changes `{name}`, which is not `let mut`", method.name),
                help,
            ));
        }
        Ok(())
    }

    /// The body of a method that changes `self`, for the call `index` on the
    /// place `receiver`.
    fn inline(
        &mut self,
        index: usize,
        receiver: (usize, usize),
        names: &Names<'a>,
        output: &mut Vec<Token>,
    ) -> Result<(), Diagnostic> {
        let file = self.file;
        let methods = self.methods;
        let (dot, end, called) = {
            let call = &self.calls[index];
            (call.dot, call.end, call.method)
        };
        let method = &methods[called];
        let name = dot + 1;
        self.changeable(receiver.0, method)?;
        if self.within.contains(&called) {
            return Err(self.refuse(
                name,
                format!("`{}` changes `self` and calls itself", method.name),
                "a method that changes `self` stands where it is called: write the repetition as a \
                 loop"
                    .to_owned(),
            ));
        }
        self.bodies += 1;
        if self.bodies > BODIES || output.len() > TOKENS {
            return Err(self.large(name));
        }
        let question = (method.body..method.until).find(|at| file.is(*at, &TokenKind::Question));
        if let Some(at) = question {
            return Err(self.refuse(
                at,
                format!("`?` leaves `{}`, which changes `self`", method.name),
                "a method that changes `self` stands where it is called: use `match`, \
                 `unwrap_or` or `if let` in it"
                    .to_owned(),
            ));
        }
        let arguments = self.arguments(dot + 3, end - 1);
        if arguments.len() != method.params.len() {
            return Err(self.refuse(
                name,
                format!(
                    "`{}` takes {} values, not {}",
                    method.name,
                    method.params.len(),
                    arguments.len()
                ),
                format!("`{}` is declared in `{}`", method.name, method.class),
            ));
        }
        let mut place = Vec::new();
        self.emit(receiver.0, receiver.1, names, &mut place)?;
        let span = before(file.tokens[name].span);
        let mut inner = Names::default();
        // A later call or block may change a name before the method body
        // reads it. Keep the earlier Copy value at its argument position.
        let last_expression = arguments.iter().rfind(|&&(from, to)| to > from + 1);
        let last_expression = last_expression.map_or(0, |&(from, _)| from);
        for (param, (from, to)) in method.params.iter().zip(arguments) {
            let ty = &file.tokens[param.ty.0..param.ty.1];
            let mut argument = Vec::new();
            self.emit(from, to, names, &mut argument)?;
            if let [Token {
                kind: TokenKind::Ident(given),
                ..
            }] = argument.as_slice()
            {
                let root = matches!(&place[0].kind, TokenKind::Ident(root) if root == given);
                let value = given.starts_with(|first: char| first.is_lowercase() || first == '_')
                    && given != "true"
                    && given != "false";
                let snapshot =
                    from < last_expression && copies(ty, |name| self.copies.contains(name));
                if value && !root && !param.changed && !snapshot {
                    inner.renamed.insert(param.name, given.clone());
                    continue;
                }
            }
            let bound = self.fresh(&format!("{}_{}", method.name, param.name));
            ident("let", span, output);
            if param.changed {
                ident("mut", span, output);
            }
            ident(&bound, span, output);
            if super::super::word(ty, 0).is_some_and(|word| word != "str") {
                push(TokenKind::Colon, span, output);
                for token in ty {
                    push(token.kind.clone(), span, output);
                }
            }
            push(TokenKind::Eq, span, output);
            output.extend(argument);
            push(TokenKind::Semicolon, span, output);
            inner.renamed.insert(param.name, bound);
        }
        for local in &method.locals {
            if method.param(local).is_none() {
                let base = match local.strip_prefix('_') {
                    Some(rest) => format!("_{}_{rest}", method.name),
                    None => format!("{}_{local}", method.name),
                };
                let fresh = self.fresh(&base);
                inner.renamed.insert(local, fresh);
            }
        }
        inner.own = Own::Place(place);
        let mut statements = self.statements(method.body, method.until);
        let passes = method.kind == Kind::Passes;
        if passes {
            statements.pop();
        }
        self.within.push(called);
        let value = method.result.is_some() && !passes;
        self.lower(&statements, &inner, value, output)?;
        self.within.pop();
        Ok(())
    }

    /// The arguments in `start..end`.
    fn arguments(&self, start: usize, end: usize) -> Vec<(usize, usize)> {
        let file = self.file;
        let mut found = Vec::new();
        let (mut from, mut at) = (start, start);
        while at < end {
            if file.is(at, &TokenKind::Comma) {
                found.push((from, at));
                from = at + 1;
            }
            // `map_new<string, i64>()` and `|a, b| a + b`.
            let generic = (file.is(at, &TokenKind::Lt) && at > start)
                .then(|| file.type_end(at - 1))
                .flatten()
                .filter(|after| {
                    [TokenKind::LParen, TokenKind::LBrace, TokenKind::ColonColon]
                        .iter()
                        .any(|kind| file.is(*after, kind))
                });
            let closure = (file.is(at, &TokenKind::Pipe) && at == from)
                .then(|| (at + 1..end).find(|index| file.is(*index, &TokenKind::Pipe)))
                .flatten();
            at = generic
                .or(closure.map(|close| close + 1))
                .unwrap_or_else(|| file.next(at));
        }
        if from < end {
            found.push((from, end));
        }
        found
    }

    fn statements(&self, open: usize, close: usize) -> Vec<(usize, usize)> {
        let mut found = Vec::new();
        let mut at = open + 1;
        while at < close {
            let end = self.file.statement(at, close);
            found.push((at, end));
            at = end;
        }
        found
    }

    /// The ways of an `if` or a `match`, and whether one of them is always
    /// taken.
    fn ways(&self, start: usize, end: usize) -> Option<(Vec<Way>, bool)> {
        let file = self.file;
        let mut found = Vec::new();
        if file.word(start) == Some("match") {
            let mut open = start + 1;
            let arms = |open: usize| {
                file.is(open, &TokenKind::LBrace)
                    && file.arms(open, file.layout.partner[open].unwrap_or(open))
            };
            while open < end && !arms(open) {
                open = file.next(open);
            }
            let close = file.layout.partner[open].filter(|_| open < end)?;
            let mut head = open + 1;
            while head < close {
                if file.is(head, &TokenKind::Comma) {
                    head += 1;
                    continue;
                }
                let mut arrow = head;
                while arrow < close && !file.is(arrow, &TokenKind::FatArrow) {
                    arrow = file.next(arrow);
                }
                let from = arrow + 1;
                let block = file.is(from, &TokenKind::LBrace) && file.block(from);
                let mut to = file.next(from);
                while !block && to < close && !file.is(to, &TokenKind::Comma) {
                    to = file.next(to);
                }
                found.push(Way {
                    head: (head, from),
                    from,
                    to,
                    block,
                });
                head = to;
            }
            return Some((found, true));
        }
        if file.word(start) != Some("if") {
            return None;
        }
        let mut head = start;
        loop {
            let mut open = head;
            while open < end && !(file.is(open, &TokenKind::LBrace) && file.block(open)) {
                open = file.next(open);
            }
            let close = file.layout.partner[open].filter(|_| open < end)?;
            let last = file.word(head) == Some("else") && head + 1 == open;
            found.push(Way {
                head: (head, open),
                from: open,
                to: close + 1,
                block: true,
            });
            if last || file.word(close + 1) != Some("else") {
                return Some((found, last));
            }
            head = close + 1;
        }
    }

    fn inner(&self, way: &Way) -> Vec<(usize, usize)> {
        match way.block {
            true => self.statements(way.from, way.to - 1),
            false => vec![(way.from, way.to)],
        }
    }

    /// Whether the statements always end in `return`.
    fn gone(&self, statements: &[(usize, usize)]) -> bool {
        statements.last().is_some_and(|(start, end)| {
            self.file.word(*start) == Some("return")
                || self.returns(*start, *end)
                    && self.ways(*start, *end).is_some_and(|(ways, all)| {
                        all && ways.iter().all(|way| self.gone(&self.inner(way)))
                    })
        })
    }

    fn returns(&self, start: usize, end: usize) -> bool {
        (start..end).any(|at| self.file.word(at) == Some("return") && free_word(self.file, at))
    }

    /// The statements of a body at a call, where a `return` ends the body and not
    /// the function around the call: what follows an `if` that returns stands in
    /// its other branch.
    fn lower(
        &mut self,
        statements: &[(usize, usize)],
        names: &Names<'a>,
        value: bool,
        output: &mut Vec<Token>,
    ) -> Result<(), Diagnostic> {
        let file = self.file;
        for (index, &(start, end)) in statements.iter().enumerate() {
            let rest = &statements[index + 1..];
            if !self.returns(start, end) {
                self.emit(start, end, names, output)?;
                if rest.is_empty() && !value {
                    self.finish(end, output);
                }
                continue;
            }
            let span = before(file.tokens[start].span);
            if file.word(start) == Some("return") {
                if value {
                    let semicolon = file.is_before(end, &TokenKind::Semicolon);
                    self.emit(start + 1, end - usize::from(semicolon), names, output)?;
                }
                return Ok(());
            }
            if let Some((ways, all)) = self.ways(start, end) {
                let on = ways.iter().filter(|way| !self.gone(&self.inner(way)));
                if on.count() + usize::from(!all) > 1 && !rest.is_empty() {
                    break;
                }
                let first = ways.first().map_or(start, |way| way.head.0);
                self.emit(start, first, names, output)?;
                for way in &ways {
                    self.emit(way.head.0, way.head.1, names, output)?;
                    let mut inner = self.inner(way);
                    if !self.gone(&inner) {
                        inner.extend_from_slice(rest);
                    }
                    push(TokenKind::LBrace, span, output);
                    self.lower(&inner, names, value, output)?;
                    push(TokenKind::RBrace, span, output);
                }
                let last = ways.last().map_or(end, |way| way.to);
                if file.word(start) == Some("match") {
                    // The `}` of the arms, and no `;` behind them.
                    let close = (last..end).find(|at| file.is(*at, &TokenKind::RBrace));
                    if let Some(close) = close {
                        output.push(file.tokens[close].clone());
                    }
                }
                if !all && (value || !rest.is_empty()) {
                    ident("else", span, output);
                    push(TokenKind::LBrace, span, output);
                    self.lower(rest, names, value, output)?;
                    push(TokenKind::RBrace, span, output);
                }
                return Ok(());
            }
            // `let Some(x) = found else { return 0; };`
            let otherwise = (start..end)
                .find(|at| file.word(*at) == Some("else") && file.is(at + 1, &TokenKind::LBrace));
            let close = otherwise.and_then(|at| file.layout.partner[at + 1]);
            if let (Some("let"), Some(otherwise), Some(close)) =
                (file.word(start), otherwise, close)
            {
                if !self.returns(start, otherwise) && file.is(close + 1, &TokenKind::Semicolon) {
                    ident("if", span, output);
                    self.emit(start, otherwise, names, output)?;
                    push(TokenKind::LBrace, span, output);
                    self.lower(rest, names, value, output)?;
                    push(TokenKind::RBrace, span, output);
                    ident("else", span, output);
                    push(TokenKind::LBrace, span, output);
                    let inner = self.statements(otherwise + 1, close);
                    self.lower(&inner, names, value, output)?;
                    push(TokenKind::RBrace, span, output);
                    return Ok(());
                }
            }
            break;
        }
        // What is left has a `return` with no place of its own.
        let left = statements
            .iter()
            .find(|(start, end)| self.returns(*start, *end) && file.word(*start) != Some("return"));
        let Some(&(start, end)) = left else {
            return Ok(());
        };
        let at = (start..end)
            .find(|at| file.word(*at) == Some("return"))
            .unwrap_or(start);
        let method = self
            .within
            .last()
            .map_or("", |index| self.methods[*index].name);
        Err(self.refuse(
            at,
            format!("`return` leaves a loop or a value in `{method}`, which changes `self`"),
            "a method that changes `self` stands where it is called: keep the value in a `let mut` \
             and leave the loop with `break`, or return at the end of an `if` branch"
                .to_owned(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copy_types_require_every_variant_payload_to_copy() {
        let tokens = crate::lexer::lex(
            r#"record Wrapper { shape: Shape }
variant Shape { Empty, @id("shape.a") A { @id("shape.a.n") n: i64 }, B(i64, bool) }
variant NamedOwner { A { n: i64 }, B { name: string } }
variant TupleOwner { A(i64), B(i64, Vec<i64>) }
variant NestedOwner { Pair((i64, string)) }
record HoldsOwner { shape: TupleOwner }
variant Unknown { A { value: Imported } }
variant Recursive { End, Next { tail: Recursive } }
"#,
            "copies.spx",
        )
        .unwrap();
        let file = File::of(&tokens).unwrap();
        assert_eq!(copy_types(&file), BTreeSet::from(["Shape", "Wrapper"]));
    }
}
