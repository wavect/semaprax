//! `for (i, (a, b)) in pairs.enumerate()` and `for (a, b) in v.zip(w)`, two
//! headers that name more than one value of a step (`docs/RANGE-FOR-V1.md`,
//! other headers).
//!
//! ```text
//! for (i, (a, b)) in pairs.enumerate()   for borrow _r at i in pairs {
//!                                            let a = _r.first; let b = _r.second; … }
//! for (a, b) in v.zip(w)                 let mut c = 0usize; let n = vec_len<T>(v);
//!                                        let m = vec_len<U>(w);
//!                                        while c < n && c < m {
//!                                            let a = v[c]; let b = w[c]; c = c + 1usize; … }
//! for (i, (a, b)) in v.zip(w).enumerate()   … let i = c; …
//! ```
//!
//! `zip` ends with the shorter list, as in Python and Rust; the lists are names
//! of scalars or texts. `zip(v, w)` and `enumerate(zip(v, w))` are the same.

use crate::ast::{BinaryOp, Expr, ExprKind, LetSyntax, Span, Statement, TraversalIndex, Type};
use crate::diagnostic::Diagnostic;
use crate::lexer::TokenKind;
use crate::vec_ops::{string_slot, GET_NAME, LEN_NAME};

use super::super::casts::is_scalar;
use super::super::{tuples, Parser};
use super::binary;
use super::sources::{Form, Item};

const NESTED_HELP: &str =
    "`for (i, (a, b)) in pairs.enumerate() { … }` reads a named `Vec` of tuples, and `for (i, (a, \
     b)) in v.zip(w).enumerate() { … }` two named lists of scalars or texts; for any other source \
     name the step first: `for (i, row) in rows.enumerate() { … }`";

/// What stands behind `in`.
enum Pairs {
    /// `v` of `v.enumerate()`.
    Rows(Expr),
    /// `v` and `w`, and whether positions are counted.
    Zip(Expr, Expr, bool),
}

impl Parser {
    fn pair_token(&self, at: usize) -> Option<&TokenKind> {
        self.tokens.get(at).map(|token| &token.kind)
    }

    /// `(i, (a, b))` or `i, (a, b)`: the position and the names of the step.
    fn nested_names(&self) -> Option<(Item, Vec<Item>, usize)> {
        let name = |at: usize| match self.pair_token(at) {
            Some(TokenKind::Ident(word)) => Some((word.clone(), self.tokens[at].span)),
            _ => None,
        };
        let is = |at: usize, kind: &TokenKind| self.pair_token(at) == Some(kind);
        let closed = self.at(&TokenKind::LParen);
        let mut at = self.cursor + usize::from(closed);
        let index = name(at)?;
        if !is(at + 1, &TokenKind::Comma) || !is(at + 2, &TokenKind::LParen) {
            return None;
        }
        at += 3;
        let mut names = Vec::new();
        loop {
            names.push(name(at)?);
            at += 1;
            if !is(at, &TokenKind::Comma) {
                break;
            }
            at += 1;
        }
        for _ in 0..1 + usize::from(closed) {
            if !is(at, &TokenKind::RParen) {
                return None;
            }
            at += 1;
        }
        Some((index, names, at))
    }

    /// `v` or `v.iter()` at `at`, and the token behind it.
    fn listed_name(&self, at: usize) -> Option<(Expr, usize)> {
        let Some(TokenKind::Ident(word)) = self.pair_token(at) else {
            return None;
        };
        let name = Expr {
            kind: ExprKind::Var(word.clone()),
            span: self.tokens[at].span,
        };
        let end = self.without_arguments(at + 1, "iter").unwrap_or(at + 1);
        Some((name, end))
    }

    /// The token behind `.method()` at `at`.
    fn without_arguments(&self, at: usize, method: &str) -> Option<usize> {
        let called = self.pair_token(at) == Some(&TokenKind::Dot)
            && matches!(self.pair_token(at + 1), Some(TokenKind::Ident(word)) if word == method)
            && self.pair_token(at + 2) == Some(&TokenKind::LParen)
            && self.pair_token(at + 3) == Some(&TokenKind::RParen);
        called.then_some(at + 4)
    }

    /// The token behind `name(` at `at`, a function that the file has not.
    fn foreign_call(&self, at: usize, name: &str) -> Option<usize> {
        let called = matches!(self.pair_token(at), Some(TokenKind::Ident(word)) if word == name)
            && self.pair_token(at + 1) == Some(&TokenKind::LParen)
            && !self.introduces(name);
        called.then_some(at + 2)
    }

    /// The two lists of a `zip` at `at`, and the token behind it.
    fn zipped(&self, at: usize) -> Option<(Expr, Expr, usize)> {
        if let Some(inner) = self.foreign_call(at, "zip") {
            let (left, comma) = self.listed_name(inner)?;
            if self.pair_token(comma) != Some(&TokenKind::Comma) {
                return None;
            }
            let (right, close) = self.listed_name(comma + 1)?;
            let closes = self.pair_token(close) == Some(&TokenKind::RParen);
            return closes.then_some((left, right, close + 1));
        }
        let (left, dot) = self.listed_name(at)?;
        let method = self.pair_token(dot) == Some(&TokenKind::Dot)
            && matches!(self.pair_token(dot + 1), Some(TokenKind::Ident(word)) if word == "zip")
            && self.pair_token(dot + 2) == Some(&TokenKind::LParen);
        if !method {
            return None;
        }
        let (right, close) = self.listed_name(dot + 3)?;
        let closes = self.pair_token(close) == Some(&TokenKind::RParen);
        closes.then_some((left, right, close + 1))
    }

    /// The source behind `in`, up to the `{` of the body.
    fn paired_source(&self, at: usize) -> Option<(Pairs, usize)> {
        let enumerated = self.foreign_call(at, "enumerate");
        let begin = enumerated.unwrap_or(at);
        let close = |end: usize| match enumerated {
            Some(_) => (self.pair_token(end) == Some(&TokenKind::RParen)).then_some(end + 1),
            None => Some(end),
        };
        if let Some((left, right, end)) = self.zipped(begin) {
            let end = close(end)?;
            let counted = self.without_arguments(end, "enumerate");
            let positions = enumerated.is_some() || counted.is_some();
            return Some((Pairs::Zip(left, right, positions), counted.unwrap_or(end)));
        }
        let (rows, end) = self.listed_name(begin)?;
        let end = close(end)?;
        let end = match enumerated {
            Some(_) => end,
            None => self.without_arguments(end, "enumerate")?,
        };
        Some((Pairs::Rows(rows), end))
    }

    /// The whole loop where its header is one of these, with the cursor behind
    /// `for`; otherwise `false`, and the cursor stays.
    pub(super) fn paired_loop(
        &mut self,
        statements: &mut Vec<Statement>,
        start: Span,
    ) -> Result<bool, Diagnostic> {
        let nested = self.nested_names();
        let refused = self.cursor;
        let (index, names, behind) = match nested {
            Some((index, names, behind)) => (Some(index), names, behind),
            None => {
                let Some((names, behind)) = self.plain_names() else {
                    return Ok(false);
                };
                (None, names, behind)
            }
        };
        let source = match self.pair_token(behind) {
            Some(TokenKind::Ident(word)) if word == "in" => self.paired_source(behind + 1),
            _ => return Ok(false),
        };
        let source = source.filter(|(_, end)| self.pair_token(*end) == Some(&TokenKind::LBrace));
        let done = match source {
            Some((Pairs::Zip(left, right, positions), end))
                if positions == index.is_some() && names.len() == 2 =>
            {
                self.cursor = end;
                self.zip_loop(statements, start, index.as_ref(), &names, [left, right])?
            }
            Some((Pairs::Rows(rows), end)) => match &index {
                Some(index) => {
                    self.cursor = end;
                    self.indexed_rows(statements, start, index, &names, &rows)?
                }
                None => false,
            },
            _ => false,
        };
        if done || index.is_none() {
            if !done {
                self.cursor = refused;
            }
            return Ok(done);
        }
        self.cursor = refused;
        Err(self
            .error_here(
                "SPX-P106",
                "a nested pattern names the parts of a tuple or of a `zip`",
            )
            .with_help(NESTED_HELP))
    }

    /// `(a, b)` or `a, b`.
    fn plain_names(&self) -> Option<(Vec<Item>, usize)> {
        let closed = self.at(&TokenKind::LParen);
        let first = self.cursor + usize::from(closed);
        let name = |at: usize| match self.pair_token(at) {
            Some(TokenKind::Ident(word)) => Some((word.clone(), self.tokens[at].span)),
            _ => None,
        };
        let names = vec![name(first)?, name(first + 2)?];
        let ends = self.pair_token(first + 1) == Some(&TokenKind::Comma)
            && (!closed || self.pair_token(first + 3) == Some(&TokenKind::RParen));
        ends.then_some((names, first + 3 + usize::from(closed)))
    }

    /// Each row of a vector of tuples, lent, with its position.
    fn indexed_rows(
        &mut self,
        statements: &mut Vec<Statement>,
        start: Span,
        index: &Item,
        names: &[Item],
        list: &Expr,
    ) -> Result<bool, Diagnostic> {
        let Some(Type::Named { name, arguments }) = self.list_element(list) else {
            return Ok(false);
        };
        let parts = tuples::parts(&name).filter(|_| arguments.is_empty());
        let Some(parts) = parts.filter(|parts| parts.len() == names.len()) else {
            return Ok(false);
        };
        let row = self.discard_name();
        let position = [(index.0.as_str(), &Type::Usize)];
        self.declare_parameters(position.into_iter());
        let body = self.tuple_row_body(&row, names, &parts)?;
        let span = start.merge(body.span);
        statements.push(Statement::ForBorrow {
            item: row,
            item_span: start,
            index: Some(TraversalIndex {
                name: index.0.clone(),
                span: index.1,
            }),
            values: Box::new(list.clone()),
            body: Box::new(body),
            span,
        });
        Ok(true)
    }

    /// The body at the cursor behind the names of the fields of `row`, a text
    /// as a `str`.
    pub(super) fn tuple_row_body(
        &mut self,
        row: &str,
        names: &[Item],
        parts: &[(&'static str, Type)],
    ) -> Result<Expr, Diagnostic> {
        let shown: Vec<Type> = parts
            .iter()
            .map(|(_, ty)| match ty {
                Type::String => Type::Str,
                ty => ty.clone(),
            })
            .collect();
        let named = names.iter().zip(&shown);
        self.declare_parameters(named.map(|(item, ty)| (item.0.as_str(), ty)));
        let mut body = self.loop_body("`for` body")?;
        let named = names.iter().zip(parts).filter(|(item, _)| item.0 != "_");
        let bound: Vec<Statement> = named
            .map(|(item, (field, _))| Statement::Let {
                syntax: LetSyntax::Authored,
                name: item.0.clone(),
                name_span: item.1,
                mutable: false,
                declared: None,
                value: Expr {
                    kind: ExprKind::Project {
                        base: Box::new(Expr {
                            kind: ExprKind::Var(row.to_owned()),
                            span: item.1,
                        }),
                        field: (*field).to_owned(),
                        field_span: item.1,
                    },
                    span: item.1,
                },
                span: item.1,
            })
            .collect();
        if let ExprKind::Block { statements, .. } = &mut body.kind {
            statements.splice(0..0, bound);
        }
        Ok(body)
    }

    fn zip_loop(
        &mut self,
        statements: &mut Vec<Statement>,
        start: Span,
        index: Option<&Item>,
        names: &[Item],
        lists: [Expr; 2],
    ) -> Result<bool, Diagnostic> {
        let mut elements = Vec::new();
        for list in &lists {
            match self.list_element(list) {
                Some(element) if element == Type::String || is_scalar(&element) => {
                    elements.push(element);
                }
                _ => return Ok(false),
            }
        }
        let counter = self.discard_name();
        let limits = [self.discard_name(), self.discard_name()];
        let shown: Vec<Type> = elements
            .iter()
            .map(|element| match element {
                Type::String => Type::Str,
                element => element.clone(),
            })
            .collect();
        let position = index.map(|index| (index.0.as_str(), &Type::Usize));
        let named = names.iter().zip(&shown);
        let named = named.map(|(item, ty)| (item.0.as_str(), ty));
        self.declare_parameters(position.into_iter().chain(named));
        let body = self.loop_body("`for` body")?;
        for list in &lists {
            self.refuse_changed(&body, list)?;
        }
        let form = Form {
            span: start.merge(body.span),
            at: lists[0].span.merge(lists[1].span),
        };
        let call = |name: &str, type_arguments, args| {
            form.at(ExprKind::Call {
                name: name.to_owned(),
                type_arguments,
                args,
            })
        };
        let mut head = Vec::new();
        if let Some(index) = index.filter(|index| index.0 != "_") {
            head.push(form.bind(&index.0, index.1, false, form.var(&counter)));
        }
        for ((item, list), element) in names.iter().zip(&lists).zip(&elements) {
            if item.0 == "_" {
                continue;
            }
            let place = vec![list.clone(), form.var(&counter)];
            let read = if *element == Type::String {
                call(string_slot::NAME, Vec::new(), place)
            } else {
                call(GET_NAME, vec![element.clone()], place)
            };
            head.push(form.bind(&item.0, item.1, false, read));
        }
        let one = form.at(ExprKind::Usize(1));
        let next = binary(BinaryOp::Add, form.var(&counter), one);
        head.push(form.assign(&counter, next));
        let zero = form.at(ExprKind::Usize(0));
        statements.push(form.bind(&counter, form.at, true, zero));
        for ((limit, list), element) in limits.iter().zip(&lists).zip(&elements) {
            let length = call(LEN_NAME, vec![element.clone()], vec![list.clone()]);
            statements.push(form.bind(limit, list.span, false, length));
        }
        let below = |limit: &str| binary(BinaryOp::Lt, form.var(&counter), form.var(limit));
        let condition = binary(BinaryOp::And, below(&limits[0]), below(&limits[1]));
        statements.push(form.repeat(condition, head, body));
        Ok(true)
    }
}
