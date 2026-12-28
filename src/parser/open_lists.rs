//! `let mut v = [];` and `let mut m = map_new(8);` take their type from the
//! first later use that shows one (`docs/LIST-SYNTAX-V1.md`, an empty list).
//!
//! ```text
//! let mut v = [];          let mut v: Vec<i64> = [];
//! v.push(3);               v.push(3);
//! ```
//!
//! The use is `v.push(x)` or `vec_push(v, x)` with a value whose type the source
//! shows, `m.insert(k, x)`, `m[k] = x`, a call of a function of the file that
//! takes the name, or the result of the function. The parser then reads the
//! file again with that type written behind the name, so the program is the
//! one with the declaration. An empty `[]` was a byte array and `map_new(8)` a
//! `Map<string, i64>`: a use of this kind was refused on the first and a key or
//! value of another type on the second, so no accepted program changes.

use std::sync::{Arc, Mutex};

use crate::ast::{Expr, ExprKind, LexicalExitKind, Span, Type};
use crate::diagnostic::Diagnostic;
use crate::lexer::{self, Token, TokenKind};

use super::list_syntax::vec_element;
use super::map_syntax::entry;
use super::Parser;

/// The most readings of one file. One finds every type that its uses show in
/// order; a type that only another one shows takes the next.
pub(super) const READINGS: usize = 8;

/// The types that one reading found, each with the source offset of its name.
#[derive(Clone, Default)]
pub(super) struct Found(Arc<Mutex<Vec<(usize, Type)>>>);

struct Open {
    name: String,
    span: Span,
    /// The tokens that see the name.
    from: usize,
    until: usize,
    map: bool,
    known: bool,
    /// The first use that needs the type and does not show it.
    asked: Option<Span>,
}

#[derive(Default)]
pub(super) struct OpenLists {
    /// The tokens of a file that has such a `let`.
    pub(super) file: Option<Vec<Token>>,
    pub(super) found: Found,
    names: Vec<Open>,
}

fn word(token: Option<&Token>) -> Option<&str> {
    match token.map(|token| &token.kind) {
        Some(TokenKind::Ident(word)) => Some(word),
        _ => None,
    }
}

impl OpenLists {
    pub(super) fn of(tokens: &[Token]) -> Self {
        let open = tokens
            .windows(4)
            .any(|part| part[0].kind == TokenKind::Eq && opens(&part[1..]));
        Self {
            file: open.then(|| tokens.to_vec()),
            ..Self::default()
        }
    }
}

/// Whether `value` begins with `[]` or `map_new(`.
fn opens(value: &[Token]) -> bool {
    let is = |at: usize, kind| value.get(at).is_some_and(|token| token.kind == kind);
    is(0, TokenKind::LBracket) && is(1, TokenKind::RBracket)
        || word(value.first()) == Some("map_new") && is(1, TokenKind::LParen)
}

/// Write the types of `found` behind their names; `false` when none is new.
pub(super) fn declare(tokens: &mut Vec<Token>, found: &Found, path: &str) -> bool {
    let Ok(found) = found.0.lock() else {
        return false;
    };
    let mut written = false;
    for (start, ty) in found.iter() {
        // The body of a method stands at each of its calls, so one `let` of the
        // source may be several here.
        let places: Vec<usize> = (0..tokens.len())
            .filter(|at| {
                tokens[*at].span.start == *start
                    && word(tokens.get(*at)).is_some()
                    && tokens.get(at + 1).map(|token| &token.kind) == Some(&TokenKind::Eq)
                    && opens(tokens.get(at + 2..).unwrap_or_default())
            })
            .collect();
        let (Some(first), Ok(spelled)) = (places.first(), lexer::lex(&format!(": {ty}"), path))
        else {
            continue;
        };
        let name = tokens[*first].span;
        let place = Span {
            start: name.end,
            end: name.end,
            line: name.line,
            column: name.column + (name.end - name.start),
        };
        let spelled = spelled
            .into_iter()
            .filter(|token| token.kind != TokenKind::Eof);
        let spelled: Vec<Token> = spelled
            .map(|token| Token {
                kind: token.kind,
                span: place,
            })
            .collect();
        for at in places.into_iter().rev() {
            tokens.splice(at + 1..at + 1, spelled.iter().cloned());
        }
        written = true;
    }
    written
}

/// Leave the tokens of the source: a written type has no width.
pub(super) fn strip(tokens: &mut Vec<Token>) {
    tokens.retain(|token| token.kind == TokenKind::Eof || token.span.start < token.span.end);
}

impl Parser {
    /// Remember `let name = value;`, just parsed, when its type is open.
    pub(super) fn open_list(&mut self, name: &str, span: Span, value: &Expr) {
        let map = match &value.kind {
            ExprKind::ArrayU8(bytes) if bytes.is_empty() => false,
            ExprKind::Call {
                name: callee,
                type_arguments,
                ..
            } if callee == "map_new" && type_arguments.is_empty() && !self.introduces(callee) => {
                true
            }
            _ => return,
        };
        if !self.in_function_body {
            return;
        }
        let open = Open {
            name: name.to_owned(),
            span,
            from: self.cursor,
            until: self.strings.closing(self.cursor - 1),
            map,
            known: false,
            asked: None,
        };
        // A body that is parsed twice declares its names again.
        let names = &mut self.lists.open.names;
        names.retain(|known| known.span.start != span.start);
        names.push(open);
    }

    /// Whether a list before the cursor has no type yet.
    pub(super) fn awaits_element(&self) -> bool {
        let mut names = self.lists.open.names.iter();
        names.any(|open| !open.map && !open.known && self.cursor <= open.until)
    }

    fn open_name(&self, value: &Expr) -> Option<usize> {
        let ExprKind::Var(name) = &value.kind else {
            return None;
        };
        let names = &self.lists.open.names;
        let at = names.iter().rposition(|open| {
            open.name == *name && open.from <= self.cursor && self.cursor <= open.until
        })?;
        (!names[at].known && !self.rebound(name, names[at].from)).then_some(at)
    }

    /// Whether a token from `from` to the cursor may bind `name` again.
    fn rebound(&self, name: &str, from: usize) -> bool {
        let kind = |at: usize| self.tokens.get(at).map(|token| &token.kind);
        (from..self.cursor.min(self.tokens.len())).any(|at| {
            if word(self.tokens.get(at)) != Some(name) {
                return false;
            }
            let before = at.checked_sub(1).and_then(kind);
            let after = kind(at + 1);
            let binder = matches!(before, Some(TokenKind::Ident(word))
                if matches!(word.as_str(), "let" | "mut" | "for" | "own" | "borrow" | "fn"));
            if binder
                || matches!(before, Some(TokenKind::Colon | TokenKind::Pipe))
                || matches!(
                    after,
                    Some(TokenKind::Colon | TokenKind::Pipe | TokenKind::FatArrow)
                )
            {
                return true;
            }
            let listed = matches!(
                before,
                Some(TokenKind::LParen | TokenKind::Comma | TokenKind::LBrace)
            ) && matches!(
                after,
                Some(TokenKind::RParen | TokenKind::Comma | TokenKind::RBrace)
            );
            listed && self.pattern_closes(at + 1)
        })
    }

    /// Whether the bracket around the token before `at` closes a pattern.
    fn pattern_closes(&self, at: usize) -> bool {
        let mut depth = 0usize;
        for at in at..self.tokens.len() {
            match &self.tokens[at].kind {
                TokenKind::LParen | TokenKind::LBracket | TokenKind::LBrace => depth += 1,
                TokenKind::RParen | TokenKind::RBracket if depth > 0 => depth -= 1,
                TokenKind::RBrace if depth > 0 => depth -= 1,
                TokenKind::RParen => {
                    return match self.tokens.get(at + 1).map(|token| &token.kind) {
                        Some(TokenKind::FatArrow | TokenKind::Eq | TokenKind::Colon) => true,
                        Some(TokenKind::Ident(word)) => matches!(word.as_str(), "in" | "if"),
                        _ => false,
                    }
                }
                TokenKind::RBrace => return true,
                TokenKind::RBracket | TokenKind::Semicolon | TokenKind::Eof => return false,
                _ => {}
            }
        }
        false
    }

    fn type_open(&mut self, at: usize, ty: Type) {
        let open = &mut self.lists.open.names[at];
        open.known = true;
        let (name, until, start) = (open.name.clone(), open.until, open.span.start);
        if let Ok(mut found) = self.lists.open.found.0.lock() {
            if found.iter().all(|(known, _)| *known != start) {
                found.push((start, ty.clone()));
            }
        }
        self.strings.learn(&name, self.cursor, until, ty);
    }

    /// `list` takes an element `value`, or needs its type for something else.
    fn fill_list(&mut self, list: &Expr, value: Option<&Expr>, span: Span) {
        let Some(at) = self
            .open_name(list)
            .filter(|at| !self.lists.open.names[*at].map)
        else {
            return;
        };
        match value.and_then(|value| self.shown_value(value)) {
            Some(element) => self.type_open(
                at,
                Type::Named {
                    name: "Vec".to_owned(),
                    arguments: vec![element],
                },
            ),
            None => {
                self.lists.open.names[at].asked.get_or_insert(span);
            }
        }
    }

    /// `map` takes `value` for `key`. A `usize` is widened into the `i64` that
    /// a map without a written type holds, and a `char` key is its text.
    pub(super) fn fill_map(&mut self, map: &Expr, key: &Expr, value: &Expr) {
        let Some(at) = self
            .open_name(map)
            .filter(|at| self.lists.open.names[*at].map)
        else {
            return;
        };
        let counted = |ty: Type| if ty == Type::Usize { Type::I64 } else { ty };
        let (Some(key), Some(value)) = (self.shown_value(key), self.shown_value(value)) else {
            return;
        };
        let key = if key == Type::Char {
            Type::String
        } else {
            counted(key)
        };
        let value = counted(value);
        if (&key, &value) == (&Type::String, &Type::I64) {
            self.lists.open.names[at].known = true;
            return;
        }
        self.type_open(
            at,
            Type::Named {
                name: "Map".to_owned(),
                arguments: vec![key, value],
            },
        );
    }

    /// A method call on a name whose type may be open.
    pub(super) fn open_method(&mut self, receiver: &Expr, method: &str, args: &[Expr], span: Span) {
        if self.lists.open.names.is_empty() {
            return;
        }
        match (method, args) {
            ("push", [value]) => self.fill_list(receiver, Some(value), span),
            ("insert" | "set" | "put", [key, value]) => self.fill_map(receiver, key, value),
            ("len" | "is_empty" | "pop" | "last" | "first", []) => {
                self.fill_list(receiver, None, span)
            }
            _ => {}
        }
    }

    /// A call that takes names whose types may be open.
    pub(super) fn open_call(&mut self, name: &str, types: &[Type], args: &[Expr], span: Span) {
        if self.lists.open.names.is_empty() || !self.in_function_body {
            return;
        }
        if self.introduces(name) {
            for (index, argument) in args.iter().enumerate() {
                let Some(at) = self.open_name(argument) else {
                    continue;
                };
                let Some(ty) = self.parameter_type(name, index) else {
                    continue;
                };
                self.take_type(at, ty);
            }
            return;
        }
        match (name, types, args) {
            ("vec_push", [], [list, value]) => self.fill_list(list, Some(value), span),
            ("vec_push", [element], [list, _]) => {
                if let Some(at) = self.open_name(list) {
                    let arguments = vec![element.clone()];
                    let name = "Vec".to_owned();
                    self.take_type(at, Type::Named { name, arguments });
                }
            }
            ("map_set" | "map_insert" | "map_add", [], [map, key, value]) => {
                self.fill_map(map, key, value)
            }
            _ => {}
        }
    }

    /// The name at `at` stands where the source declares `ty`.
    fn take_type(&mut self, at: usize, ty: Type) {
        let map = self.lists.open.names[at].map;
        if !map && vec_element(&ty).is_some() {
            self.type_open(at, ty);
        } else if map {
            match entry(&ty) {
                Some([Type::String, Type::I64]) => self.lists.open.names[at].known = true,
                Some(_) => self.type_open(at, ty),
                None => {}
            }
        }
    }

    /// `f([])` and `f(map_new())`: the parameter of a function of this file
    /// shows the element, or the key and the value.
    pub(super) fn list_argument(
        &mut self,
        name: &str,
        ordinal: usize,
        mut argument: Expr,
    ) -> Result<Expr, Diagnostic> {
        if matches!(&argument.kind, ExprKind::ArrayU8(bytes) if bytes.is_empty()) {
            let expected = self.parameter_type(name, ordinal);
            self.empty_list_as(&mut argument, expected.as_ref())?;
        }
        let map = matches!(&argument.kind, ExprKind::Call { name, type_arguments, .. }
            if name == "map_new" && type_arguments.is_empty());
        if map && !self.introduces("map_new") {
            let expected = self.parameter_type(name, ordinal);
            if let Some(expected) = expected.filter(|ty| entry(ty).is_some()) {
                self.expect_constructors(&mut argument, &expected)?;
            }
        }
        Ok(argument)
    }

    /// The type of a parameter of the only function `name` of this file.
    fn parameter_type(&mut self, name: &str, ordinal: usize) -> Option<Type> {
        let open = self.strings.declaration(name)?;
        if self.tokens.get(open)?.kind != TokenKind::LParen {
            return None;
        }
        let (mut depth, mut angle, mut seen) = (0usize, 0usize, 0usize);
        for at in open..self.tokens.len() {
            match &self.tokens[at].kind {
                TokenKind::LParen | TokenKind::LBracket => depth += 1,
                TokenKind::RParen | TokenKind::RBracket => {
                    depth = depth.checked_sub(1)?;
                    if depth == 0 {
                        return None;
                    }
                }
                TokenKind::Lt => angle += 1,
                TokenKind::Gt => angle = angle.saturating_sub(1),
                TokenKind::Comma if depth == 1 && angle == 0 => seen += 1,
                TokenKind::Colon if depth == 1 && angle == 0 && seen == ordinal => {
                    let moded = matches!(word(self.tokens.get(at + 1)), Some("own" | "borrow"));
                    let start = at + 1 + usize::from(moded);
                    let cursor = std::mem::replace(&mut self.cursor, start);
                    let ty = self.ty().ok();
                    self.cursor = cursor;
                    return ty;
                }
                TokenKind::LBrace | TokenKind::Eof => return None,
                _ => {}
            }
        }
        None
    }

    /// The names that the finished body returns take the declared result. A
    /// name that some use needs and none shows is refused.
    pub(super) fn settle_open_lists(
        &mut self,
        body: &Expr,
        result: &Type,
    ) -> Result<(), Diagnostic> {
        if self.lists.open.names.is_empty() {
            return Ok(());
        }
        let mut returned: Vec<(String, usize)> = Vec::new();
        let mut ends = vec![body];
        body.visit_all_nodes(&mut |node| {
            if let ExprKind::LexicalExit {
                kind: LexicalExitKind::Return,
                value: Some(value),
            } = &node.kind
            {
                if let ExprKind::Var(name) = &value.kind {
                    returned.push((name.clone(), value.span.start));
                }
            }
        });
        while let Some(end) = ends.pop() {
            match &end.kind {
                ExprKind::Var(name) => returned.push((name.clone(), end.span.start)),
                ExprKind::Block { tail, .. } => ends.push(tail),
                ExprKind::If {
                    then_branch,
                    else_branch,
                    ..
                } => ends.extend([then_branch.as_ref(), else_branch.as_ref()]),
                _ => {}
            }
        }
        for (name, start) in returned {
            let seen = |open: &Open| {
                let until = self.tokens.get(open.until);
                open.name == name
                    && open.span.start < start
                    && until.is_none_or(|token| start < token.span.start)
            };
            let Some(at) = self.lists.open.names.iter().rposition(seen) else {
                continue;
            };
            let open = &self.lists.open.names[at];
            if !open.known && !self.rebound(&name, open.from) {
                self.take_type(at, result.clone());
            }
        }
        for open in std::mem::take(&mut self.lists.open.names) {
            if let (false, Some(asked)) = (open.known, open.asked) {
                let name = open.name;
                return Err(Diagnostic::error(
                    "SPX-T262",
                    format!("nothing shows what the empty list `{name}` holds"),
                    asked,
                )
                .at_path(&self.path)
                .with_help(format!(
                    "write its type: `let mut {name}: Vec<i64> = [];`. Without one it is that of \
                     the first `{name}.push(x)` whose value has a type the source shows, of a \
                     parameter that takes `{name}`, or of the result that returns it"
                )));
            }
        }
        Ok(())
    }
}
