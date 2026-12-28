//! `m.get(key)`, `m.get_or(key, fallback)`, `m.contains_key(key)`,
//! `m.is_empty()` and the statements `m.insert(key, value);` and
//! `m.remove(key);` of a named map whose type the source spells. A map in a
//! field of a record is read by the same methods. A set has `len`,
//! `is_empty`, `contains`, `insert` or `add`, and `remove`.

use crate::ast::{BinaryOp, Expr, ExprKind, Span, Statement};
use crate::diagnostic::Diagnostic;
use crate::lexer::TokenKind;
use crate::map_ops::MapOp;

use super::super::prelude_constructor::positional;
use super::super::Parser;
use super::{binary, block, call, is_place, unused_fallback};

impl Parser {
    /// A reading method as the calls it means.
    pub(in crate::parser) fn map_method(
        &mut self,
        receiver: &Expr,
        method: &str,
        args: &[Expr],
        span: Span,
    ) -> Option<Expr> {
        if let Some(read) = self.set_method(receiver, method, args, span) {
            return Some(read);
        }
        let op = match (method, args.len()) {
            ("is_empty", 0) => MapOp::Len,
            ("contains_key" | "contains" | "has", 1) => MapOp::Has,
            ("get_or", 2) => MapOp::GetOr,
            ("get", 1) if self.in_function_body => MapOp::GetOr,
            _ => return None,
        };
        let entry = self.held_entry(receiver)?;
        let mut operands = args.to_vec();
        if self.in_function_body {
            for (operand, ty) in operands.iter_mut().zip(&entry) {
                self.own_entry(operand, ty);
            }
        }
        let with = |operands: Vec<Expr>| {
            let mut all = vec![receiver.clone()];
            all.extend(operands);
            all
        };
        if op == MapOp::Len {
            let zero = Expr {
                kind: ExprKind::Usize(0),
                span,
            };
            let length = call(MapOp::Len, &entry, with(operands), span);
            return Some(binary(BinaryOp::Eq, length, zero));
        }
        if method != "get" {
            return Some(call(op, &entry, with(operands), span));
        }
        // `if map_has(m, key) { Some(map_get_or(m, key, …)) } else { None }`.
        let mut statements = Vec::new();
        let mut key = operands.pop()?;
        if !is_place(&key) {
            key = self.bind(key, &mut statements);
        }
        let unused = Expr {
            kind: unused_fallback(&entry[1]),
            span,
        };
        let has = call(MapOp::Has, &entry, with(vec![key.clone()]), span);
        let stored = call(MapOp::GetOr, &entry, with(vec![key, unused]), span);
        let option = |case: &str, fields| {
            let tail = Expr {
                kind: ExprKind::ConstructVariant {
                    type_name: "Option".to_owned(),
                    type_span: span,
                    type_arguments: vec![entry[1].clone()],
                    case_name: case.to_owned(),
                    case_span: span,
                    fields,
                },
                span,
            };
            Box::new(block(Vec::new(), tail))
        };
        let found = Expr {
            kind: ExprKind::If {
                condition: Box::new(has),
                then_branch: option("Some", vec![positional("value", stored)]),
                else_branch: option("None", Vec::new()),
            },
            span,
        };
        Some(if statements.is_empty() {
            found
        } else {
            block(statements, found)
        })
    }

    /// The same for a set, whose one type argument is the key.
    fn set_method(
        &mut self,
        receiver: &Expr,
        method: &str,
        args: &[Expr],
        span: Span,
    ) -> Option<Expr> {
        let op = match (method, args.len()) {
            ("len" | "is_empty", 0) => MapOp::SetLen,
            ("contains" | "has", 1) => MapOp::SetHas,
            _ => return None,
        };
        let key = [self.held_key(receiver)?];
        let mut operands = vec![receiver.clone()];
        for operand in args {
            let mut operand = operand.clone();
            if self.in_function_body {
                self.own_entry(&mut operand, &key[0]);
            }
            operands.push(operand);
        }
        let read = call(op, &key, operands, span);
        if method != "is_empty" {
            return Some(read);
        }
        let zero = Expr {
            kind: ExprKind::Usize(0),
            span,
        };
        Some(binary(BinaryOp::Eq, read, zero))
    }

    /// `m.insert(key, value);` as `m = map_set(m, key, value);` and
    /// `m.remove(key);` as `m = map_remove(m, key);`. On a set, `s.insert(key);`
    /// is `s = set_insert(s, key);`.
    pub(super) fn map_method_statement(
        &mut self,
        value: Expr,
        end: Span,
    ) -> Result<Result<Statement, Expr>, Diagnostic> {
        let ExprKind::MethodCall {
            receiver,
            method,
            type_arguments,
            args,
            ..
        } = &value.kind
        else {
            return Ok(Err(value));
        };
        let (ExprKind::Var(map), []) = (&receiver.kind, type_arguments.as_slice()) else {
            return Ok(Err(value));
        };
        let held = match self.entry_of(map) {
            Some(entry) => Some((false, entry.to_vec())),
            None => self.held_key(receiver).map(|key| (true, vec![key])),
        };
        let Some((set, entry)) = held else {
            return Ok(Err(value));
        };
        let op = match (method.as_str(), args.len(), set) {
            ("insert" | "set" | "put", 2, false) => MapOp::Set,
            ("remove" | "delete", 1, false) => MapOp::Remove,
            ("insert" | "add", 1, true) => MapOp::SetInsert,
            ("remove" | "delete", 1, true) => MapOp::SetRemove,
            _ => return Ok(Err(value)),
        };
        self.refuse_traversed(map, receiver.span)?;
        let mut operands = vec![(**receiver).clone()];
        for (operand, ty) in args.iter().zip(&entry) {
            let mut operand = operand.clone();
            self.own_entry(&mut operand, ty);
            operands.push(operand);
        }
        let prefix = if op == MapOp::Set {
            self.stage_collection_reads(map, &mut operands[1..], &entry)
        } else {
            Vec::new()
        };
        let update = Statement::Assign {
            name: map.clone(),
            name_span: receiver.span,
            field: None,
            value: call(op, &entry, operands, value.span),
            span: value.span.merge(end),
        };
        Ok(Ok(self.staged_update(
            prefix,
            update,
            value.span.merge(end),
        )))
    }

    /// `name[key] += amount;`, with the cursor at the operator and the `[` of
    /// the key at `open`. The help is the statement to write, with the words of
    /// this one where they are single tokens.
    pub(super) fn compound_refused(&self, name: &str, open: usize, adds: bool) -> Diagnostic {
        let spelled = |at: usize| match self.tokens.get(at).map(|token| &token.kind)? {
            TokenKind::Ident(word) => Some(word.clone()),
            TokenKind::Int(value) => Some(value.to_string()),
            TokenKind::String(text) if text.chars().all(char::is_alphanumeric) => {
                Some(format!("\"{text}\""))
            }
            _ => None,
        };
        let key = spelled(open + 1)
            .filter(|_| self.cursor == open + 3)
            .unwrap_or_else(|| "key".to_owned());
        let ends = |at: usize| {
            self.tokens
                .get(at)
                .is_some_and(|token| token.kind == TokenKind::Semicolon)
        };
        let amount = spelled(self.cursor + 2)
            .filter(|_| ends(self.cursor + 3))
            .unwrap_or_else(|| "n".to_owned());
        let (sign, minus) = match self.current().kind {
            TokenKind::Plus => (Some("+"), ""),
            TokenKind::Minus => (Some("-"), "-"),
            _ => (None, ""),
        };
        let counted = if adds && sign.is_some() {
            format!(
                "`{name} = map_add({name}, {key}, {minus}{amount});` adds to the value and \
                 inserts a missing key; "
            )
        } else {
            String::new()
        };
        let sign = sign.unwrap_or(match self.current().kind {
            TokenKind::Star => "*",
            TokenKind::Slash => "/",
            TokenKind::Percent => "%",
            _ => "+",
        });
        self.error_here(
            "SPX-P106",
            "compound assignment does not say what a missing map key means",
        )
        .with_help(format!(
            "{counted}`{name}[{key}] = {name}[{key}] {sign} {amount};` fails when the key is \
             missing"
        ))
    }
}
