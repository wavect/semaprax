//! `m[key]`, `m[key] = value` and `for (key, value) in m`: parse-level
//! spellings of the `map_*` functions (`docs/MAP-SYNTAX-V1.md`).
//!
//! ```text
//! m[key]            if map_has<K, V>(m, key) { map_get_or<K, V>(m, key, …) }
//!                   else { map_value_at<K, V>(m, map_len<K, V>(m)) }
//! m[key] = value;   m = map_set<K, V>(m, key, value);
//! for (k, v) in m   the indexed loop over map_key_at and map_value_at
//! ```
//!
//! A missing key therefore fails like an index outside the map: code 2. Only a
//! name whose map type the source spells qualifies. Nothing is inferred from a
//! later use.

use crate::ast::{BinaryOp, Expr, ExprKind, LetSyntax, Span, Statement, Type, UnaryOp};
use crate::diagnostic::Diagnostic;
use crate::lexer::TokenKind;
use crate::map_ops::{by_name, MapOp};

use super::{for_loop::binary, Parser};

mod literals;
mod methods;

/// The key and value types of a `Map`.
pub(super) fn entry(ty: &Type) -> Option<[Type; 2]> {
    match ty {
        Type::StringMap => Some([Type::String, Type::I64]),
        Type::Named { name, arguments } if name == "Map" => match arguments.as_slice() {
            [key, value] => Some([key.clone(), value.clone()]),
            _ => None,
        },
        _ => None,
    }
}

/// The type of the entry that `value` certainly reads.
pub(super) fn read_type(mut value: &Expr) -> Option<&Type> {
    loop {
        value = match &value.kind {
            ExprKind::Block { tail, .. } => tail,
            ExprKind::If { then_branch, .. } => then_branch,
            ExprKind::Call {
                name,
                type_arguments,
                ..
            } => {
                let [key, stored] = type_arguments.as_slice() else {
                    return None;
                };
                return match by_name(name)? {
                    MapOp::GetOr | MapOp::ValueAt => Some(stored),
                    MapOp::KeyAt => Some(key),
                    _ => None,
                };
            }
            _ => return None,
        }
    }
}

/// `map_new()` defaults to 65536 keys. Explicit capacities admit
/// at most 65536 (1048576 in a `Map<string, i64>`).
/// A map takes storage as its entries come.
pub(super) const ROOM: u64 = 65_536;

fn call(op: MapOp, entry: &[Type], args: Vec<Expr>, span: Span) -> Expr {
    Expr {
        kind: ExprKind::Call {
            name: op.name().to_owned(),
            type_arguments: entry.to_vec(),
            args,
        },
        span,
    }
}

fn text_call(name: &str, argument: Expr) -> Expr {
    Expr {
        span: argument.span,
        kind: ExprKind::Call {
            name: name.to_owned(),
            type_arguments: Vec::new(),
            args: vec![argument],
        },
    }
}

fn block(statements: Vec<Statement>, tail: Expr) -> Expr {
    Expr {
        span: tail.span,
        kind: ExprKind::Block {
            statements,
            tail: Box::new(tail),
        },
    }
}

/// The fallback of a lookup that is known to find its key.
fn unused_fallback(ty: &Type) -> ExprKind {
    match ty {
        Type::String => ExprKind::String(String::new()),
        Type::I32 => ExprKind::Int32(0),
        Type::U8 => ExprKind::Uint8(0),
        Type::Usize => ExprKind::Usize(0),
        Type::Char => ExprKind::Char(' '.into()),
        Type::F32 => ExprKind::Float32(0),
        Type::F64 => ExprKind::Float64(0),
        Type::Bool => ExprKind::Bool(false),
        _ => ExprKind::Int(0),
    }
}

fn is_literal(value: &Expr) -> bool {
    match &value.kind {
        ExprKind::Int(_) | ExprKind::Bool(_) | ExprKind::String(_) => true,
        ExprKind::Unary {
            op: UnaryOp::Neg,
            value,
        } => matches!(value.kind, ExprKind::Int(_)),
        _ => false,
    }
}

/// Whether reading `value` twice is the same as reading it once.
fn is_place(value: &Expr) -> bool {
    match &value.kind {
        ExprKind::Var(_) => true,
        ExprKind::Project { base, .. } => matches!(base.kind, ExprKind::Var(_)),
        _ => is_literal(value),
    }
}

impl Parser {
    pub(super) fn entry_of(&self, name: &str) -> Option<[Type; 2]> {
        entry(self.strings.declared(name, self.cursor)?)
    }

    /// The types of the map that a name or a field of a record holds.
    pub(super) fn held_entry(&mut self, map: &Expr) -> Option<[Type; 2]> {
        match &map.kind {
            ExprKind::Var(name) => self.entry_of(name),
            _ => self.path_map(map).as_ref().and_then(entry),
        }
    }

    /// The type of the keys in the set that a name or a field of a record holds.
    fn held_key(&mut self, set: &Expr) -> Option<Type> {
        let ty = match &set.kind {
            ExprKind::Var(name) => self.strings.declared(name, self.cursor)?.clone(),
            _ => self.path_set(set)?,
        };
        match ty {
            Type::Named {
                name,
                mut arguments,
            } if name == "Set" && arguments.len() == 1 => arguments.pop(),
            _ => None,
        }
    }

    /// `name.len()` on a name or a field whose map type the source spells, as
    /// `map_len<K, V>(name)`.
    pub(super) fn map_length(&mut self, receiver: &Expr, span: Span) -> Option<Expr> {
        let entry = self.held_entry(receiver)?;
        Some(call(MapOp::Len, &entry, vec![receiver.clone()], span))
    }

    /// The map type `value` certainly has, for the name it initializes.
    pub(super) fn map_type(&mut self, value: &Expr) -> Option<Type> {
        match &value.kind {
            ExprKind::Var(name) => {
                let declared = self.strings.declared(name, self.cursor)?;
                entry(declared).map(|_| declared.clone())
            }
            // `{"a": 1}`: the map that the block builds.
            ExprKind::Block { statements, tail } => {
                let ExprKind::Var(built) = &tail.kind else {
                    return None;
                };
                let value = statements.iter().find_map(|statement| match statement {
                    Statement::Let { name, value, .. } if name == built => Some(value),
                    _ => None,
                })?;
                self.map_type(value)
            }
            ExprKind::Call {
                name,
                type_arguments,
                ..
            } => match by_name(name) {
                Some(op) if op.is_set() || !op.returns_collection() => None,
                Some(_) if type_arguments.is_empty() => Some(Type::StringMap),
                Some(op) => op.ast_type(type_arguments),
                None => self
                    .declared_result(name, "Map")
                    .filter(|ty| entry(ty).is_some()),
            },
            _ => None,
        }
    }

    /// A map call with the names other languages use, the type arguments its
    /// map declares, and `str` and `char` operands as the `string` it takes.
    pub(super) fn map_call(
        &mut self,
        name: &mut String,
        type_arguments: &mut Vec<Type>,
        args: &mut Vec<Expr>,
        span: Span,
    ) -> Result<(), Diagnostic> {
        let known = match name.as_str() {
            "map_insert" => MapOp::Set,
            "map_contains" | "map_contains_key" => MapOp::Has,
            other => match by_name(other) {
                Some(op) if !op.is_set() => op,
                _ => return Ok(()),
            },
        };
        if self.introduces(name) {
            return Ok(());
        }
        known.name().clone_into(name);
        if known == MapOp::New && args.is_empty() && self.in_function_body {
            args.push(Expr {
                kind: ExprKind::Usize(ROOM),
                span,
            });
        }
        let declared = match args.first() {
            Some(map) => self.held_entry(map),
            None => None,
        };
        if let Some(entry) = &declared {
            if type_arguments.is_empty() && *entry != [Type::String, Type::I64] {
                *type_arguments = entry.to_vec();
            }
        }
        if known == MapOp::New || !self.in_function_body {
            return Ok(());
        }
        if let Some(entry) = declared {
            for (operand, ty) in args.iter_mut().skip(1).zip(&entry) {
                self.own_entry(operand, ty);
            }
        }
        Ok(())
    }

    /// Copy a `str` view that stands where the map takes a `string`, and make a
    /// `char` there the text of that one character. A `+` is left alone: its
    /// other side may be a text whose type is not read yet.
    pub(super) fn own_entry(&mut self, operand: &mut Expr, ty: &Type) {
        if *ty != Type::String {
            return;
        }
        if !matches!(operand.kind, ExprKind::Binary { .. })
            && self.scalar_type(operand) == Some(Type::Char)
        {
            if let Some(text) = self.shown_scalar(operand, operand.span) {
                *operand = text;
                return;
            }
        }
        self.own_text(operand);
    }

    /// `[key]` after a map name.
    fn bracket_key(&mut self, ty: &Type) -> Result<(Expr, Span), Diagnostic> {
        self.bump();
        let mut key = self.expression(0)?;
        let end = self.expect(&TokenKind::RBracket, "`]` after map key")?.span;
        self.own_entry(&mut key, ty);
        Ok((key, end))
    }

    /// `name[key]` where `name` is a map of a declared type, or a field that is
    /// one.
    pub(super) fn map_read(&mut self, base: &Expr) -> Result<Option<Expr>, Diagnostic> {
        let Some(entry) = self.held_entry(base) else {
            return Ok(None);
        };
        if !self.in_function_body {
            let name = crate::format::expr(base, 0);
            return Err(self
                .error_here("SPX-P106", "a contract does not read a map by key")
                .with_help(format!(
                    "state both cases: `map_has({name}, key)` and `map_get_or({name}, key, default)`"
                )));
        }
        let (key, end) = self.bracket_key(&entry[0])?;
        let span = base.span.merge(end);
        let mut statements = Vec::new();
        let key = if is_place(&key) {
            key
        } else {
            self.bind(key, &mut statements)
        };
        let of = |op, args| call(op, &entry, args, span);
        let fallback = Expr {
            kind: unused_fallback(&entry[1]),
            span,
        };
        let found = of(MapOp::GetOr, vec![base.clone(), key.clone(), fallback]);
        let length = of(MapOp::Len, vec![base.clone()]);
        let missing = of(MapOp::ValueAt, vec![base.clone(), length]);
        let read = Expr {
            kind: ExprKind::If {
                condition: Box::new(of(MapOp::Has, vec![base.clone(), key])),
                then_branch: Box::new(block(Vec::new(), found)),
                else_branch: Box::new(block(Vec::new(), missing)),
            },
            span,
        };
        Ok(Some(if statements.is_empty() {
            read
        } else {
            block(statements, read)
        }))
    }

    /// Whether tokens `from..` up to the cursor use `name`, or assign it.
    pub(super) fn uses(&self, from: usize, name: &str, assigned: bool) -> bool {
        (from..self.cursor).any(|index| {
            matches!(&self.tokens[index].kind, TokenKind::Ident(word) if word == name)
                && (!assigned || self.tokens[index + 1].kind == TokenKind::Eq)
        })
    }

    /// `name[key] = value;` as `name = map_set<K, V>(name, key, value);`.
    /// `map_set` takes the map first, so operands that read it are bound
    /// before the call, still left to right.
    pub(super) fn map_assignment(
        &mut self,
        statements: &mut Vec<Statement>,
    ) -> Result<bool, Diagnostic> {
        let TokenKind::Ident(name) = &self.current().kind else {
            return Ok(false);
        };
        let Some(entry) = self.entry_of(name).filter(|_| self.at_index_assignment()) else {
            return Ok(false);
        };
        let (name, name_span) = self.ident("assignable binding name")?;
        self.refuse_traversed(&name, name_span)?;
        let first = self.cursor;
        let (mut key, _) = self.bracket_key(&entry[0])?;
        let key_reads = self.uses(first, &name, false);
        if self.compound_operator(self.cursor).is_some() {
            return Err(self.compound_refused(&name, first, entry[1] == Type::I64));
        }
        self.expect(&TokenKind::Eq, "`=` in assignment")?;
        let second = self.cursor;
        let mut value = self.expression(0)?;
        let map = Expr {
            kind: ExprKind::Var(name.clone()),
            span: name_span,
        };
        self.fill_map(&map, &key, &value);
        self.own_entry(&mut value, &entry[1]);
        let value_reads = self.uses(second, &name, false);
        let end = self
            .expect(&TokenKind::Semicolon, "`;` after assignment")?
            .span;
        if key_reads || value_reads {
            let direct = match &key.kind {
                ExprKind::Var(word) if entry[0] == Type::String => {
                    let changes = self.uses(second, word, true);
                    if changes {
                        key = text_call("string_from_str", text_call("string_as_str", key));
                    }
                    !changes
                }
                ExprKind::Var(word) => !self.uses(second, word, false),
                ExprKind::Project { .. } => entry[0] == Type::String && is_place(&key),
                _ => is_literal(&key),
            };
            if !direct {
                key = self.bind(key, statements);
            }
        }
        if value_reads {
            value = self.bind(value, statements);
        }
        let span = name_span.merge(end);
        statements.push(Statement::Assign {
            value: call(MapOp::Set, &entry, vec![map, key, value], span),
            name,
            name_span,
            field: None,
            span,
        });
        Ok(true)
    }

    /// `map_set(m, key, value);`, which `map_insert` also spells, and
    /// `map_remove(m, key);` as `m = …;`. The verifier then refuses a map that
    /// is not `let mut`. Any other value is returned unchanged.
    pub(super) fn map_update_statement(
        &mut self,
        value: Expr,
        end: Span,
    ) -> Result<Result<Statement, Expr>, Diagnostic> {
        if matches!(value.kind, ExprKind::MethodCall { .. }) {
            return self.map_method_statement(value, end);
        }
        let ExprKind::Call { name, args, .. } = &value.kind else {
            return Ok(Err(value));
        };
        let Some((ExprKind::Var(map), name_span)) = args.first().map(|map| (&map.kind, map.span))
        else {
            return Ok(Err(value));
        };
        if !matches!(by_name(name), Some(MapOp::Set | MapOp::Remove))
            || self.introduces(name)
            || self.entry_of(map).is_none()
        {
            return Ok(Err(value));
        }
        self.refuse_traversed(map, name_span)?;
        Ok(Ok(Statement::Assign {
            name: map.clone(),
            name_span,
            field: None,
            span: value.span.merge(end),
            value,
        }))
    }

    /// A map keeps its entries while a loop visits them.
    pub(super) fn refuse_traversed(&self, name: &str, span: Span) -> Result<(), Diagnostic> {
        if !self.lists.traversed.iter().any(|one| one == name) {
            return Ok(());
        }
        Err(self.traversal_changed(name, "map", span))
    }

    /// A loop over a vector that the parser rewrites as a `while` keeps the
    /// rule the verifier has for `for x in v`: the body does not assign `v`.
    pub(super) fn refuse_changed(&self, body: &Expr, list: &Expr) -> Result<(), Diagnostic> {
        match &list.kind {
            ExprKind::Var(name) if crate::loop_calls::body_assigns(body, name) => {
                Err(self.traversal_changed(name, "vector", list.span))
            }
            ExprKind::Project { .. } => match super::field_vectors::root(list) {
                Some(name) if crate::loop_calls::body_assigns(body, name) => {
                    Err(self.traversal_changed(name, "record", list.span))
                }
                _ => Ok(()),
            },
            _ => Ok(()),
        }
    }

    /// The refusal of `source_verify::diagnostics::mutable_traversal_refusal`
    /// for a loop that the parser rewrites.
    pub(super) fn traversal_changed(&self, name: &str, kind: &str, span: Span) -> Diagnostic {
        Diagnostic::error(
            "SPX-T284",
            format!("for traversal source `{name}` is assigned in the loop body"),
            span,
        )
        .at_path(&self.path)
        .with_help(format!(
            "the loop reads `{name}` until it ends; collect the changes in a second {kind} and \
             use that one after the loop"
        ))
    }

    /// `(key, value)` or `key, value` after `for`, and up to four names for the
    /// parts of a tuple.
    pub(super) fn entry_pattern(&mut self) -> Result<Vec<(String, Span)>, Diagnostic> {
        let closed = self.take(&TokenKind::LParen);
        let key = self.ident("map key binding")?;
        self.expect(&TokenKind::Comma, "`,` after map key binding")?;
        let mut names = vec![key, self.ident("map value binding")?];
        while names.len() < 4 && self.take(&TokenKind::Comma) {
            names.push(self.ident("tuple element binding")?);
        }
        if closed {
            self.expect(&TokenKind::RParen, "`)` after map value binding")?;
        }
        Ok(names)
    }

    /// The map a `for` visits: a name whose map type the source declares.
    pub(super) fn traversed_map(&self, values: &Expr) -> Option<(String, [Type; 2])> {
        let ExprKind::Var(name) = &values.kind else {
            return None;
        };
        Some((name.clone(), self.entry_of(name)?))
    }

    /// ```text
    /// let mut _if1 = 0usize;
    /// let _if2 = map_len<K, V>(m);
    /// while _if1 < _if2 {
    ///     let key = map_key_at<K, V>(m, _if1);
    ///     let value = map_value_at<K, V>(m, _if1);
    ///     _if1 = _if1 + 1usize;
    ///     body
    /// }
    /// ```
    ///
    /// Keys and values are copies, so the body may consume them.
    pub(super) fn map_for(
        &mut self,
        statements: &mut Vec<Statement>,
        start: Span,
        items: &[(String, Span)],
        (name, entry): (String, [Type; 2]),
        values: &Expr,
    ) -> Result<(), Diagnostic> {
        let counter = self.discard_name();
        let limit = self.discard_name();
        self.declare_parameters(items.iter().map(|(item, _)| item.as_str()).zip(&entry));
        let outer = self.lists.traversed.len();
        self.lists.traversed.push(name);
        let body = self.loop_body("`for` body");
        self.lists.traversed.truncate(outer);
        let mut body = body?;
        let span = start.merge(body.span);
        let at = |kind| Expr {
            kind,
            span: values.span,
        };
        let var = |name: &str| at(ExprKind::Var(name.to_owned()));
        let bind = |name: &str, name_span, mutable, value| Statement::Let {
            syntax: LetSyntax::RangeFor,
            name: name.to_owned(),
            name_span,
            mutable,
            declared: None,
            value,
            span,
        };
        let ExprKind::Block {
            statements: authored,
            ..
        } = &mut body.kind
        else {
            unreachable!("loop bodies always parse as blocks");
        };
        let reads = items.iter().zip([MapOp::KeyAt, MapOp::ValueAt]);
        let mut head: Vec<_> = reads
            .filter(|((item, _), _)| item != "_")
            .map(|((item, item_span), op)| {
                let args = vec![values.clone(), var(&counter)];
                bind(item, *item_span, false, call(op, &entry, args, values.span))
            })
            .collect();
        head.push(Statement::Assign {
            name: counter.clone(),
            name_span: values.span,
            field: None,
            value: binary(BinaryOp::Add, var(&counter), at(ExprKind::Usize(1))),
            span,
        });
        authored.splice(0..0, head);
        let length = call(MapOp::Len, &entry, vec![values.clone()], values.span);
        statements.push(bind(&counter, values.span, true, at(ExprKind::Usize(0))));
        statements.push(bind(&limit, values.span, false, length));
        statements.push(Statement::While {
            condition: Box::new(binary(BinaryOp::Lt, var(&counter), var(&limit))),
            body: Box::new(body),
            span,
        });
        Ok(())
    }
}
