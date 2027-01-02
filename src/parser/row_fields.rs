//! The fields of a record that this file declares, or imports from its Project:
//! where a loop lends its rows, a line prints one (`docs/STRING-PLUS-V1.md`) or
//! an index names a row (`docs/LIST-SYNTAX-V1.md`).
//!
//! ```text
//! rows[i].count          vec_field<Sale>(rows, i, "count")
//! rows[i].item           vec_field<Sale>(rows, i, "item")     a `str`
//! day.rows[i].count      vec_field<Sale>(day.rows, i, "count")
//! for borrow row in rows { println(row.item); }    row.item is a `str`
//! println(sale.item);                              println(string_as_str(sale.item));
//! ```
//!
//! While a loop over `rows` is parsed, `row.item` is a name of its own, with a
//! space that no identifier of the source has and the scope of the loop body.
//!
//! `rows[i].item` is the authored `vec_field` in every respect: the verifiers
//! lend `rows` to it while the index runs and for as long as the view is used.
//! A record of Copy scalars keeps `vec_get<Sale>(rows, i).count`.

use crate::ast::{Expr, ExprKind, Span, Type};
use crate::diagnostic::Diagnostic;
use crate::lexer::TokenKind;
use crate::vec_field::NAME as FIELD_NAME;
use crate::vec_ops::GET_NAME;

use super::Parser;

/// The scope name of the view `row.field`.
pub(super) fn view_name(row: &str, field: &str) -> String {
    format!("{row} {field}")
}

impl Parser {
    fn ident_at(&self, index: usize) -> Option<&str> {
        match self.tokens.get(index).map(|token| &token.kind) {
            Some(TokenKind::Ident(word)) => Some(word),
            _ => None,
        }
    }

    /// The `{` of `record name { … }` in this file.
    pub(super) fn record_opens(&self, name: &str) -> Option<usize> {
        self.strings.record(name)
    }

    /// The fields that the record `name` of this file, or one it imports from
    /// its Project, declares with one word as their type, and that word.
    pub(super) fn record_fields(&self, name: &str) -> Vec<(&str, &str)> {
        let Some(open) = self.record_opens(name) else {
            return self.strings.imported.words(name).collect();
        };
        let body = open + 1..self.strings.closing(open).min(self.tokens.len());
        body.filter(|index| {
            self.tokens[*index].kind == TokenKind::Colon
                && matches!(
                    self.tokens.get(index + 2).map(|token| &token.kind),
                    Some(TokenKind::Comma | TokenKind::RBrace)
                )
        })
        .filter_map(|index| Some((self.ident_at(index - 1)?, self.ident_at(index + 1)?)))
        .collect()
    }

    /// The type of the `Vec` in `field` of the record `name`.
    fn list_field(&mut self, name: &str, field: &str) -> Option<Type> {
        if self.record_opens(name).is_none() {
            return self.strings.imported.list(name, field).cloned();
        }
        self.held_field(name, field, &["Vec"])
    }

    /// The type of `field` in the record `name` of this file, where it starts
    /// with one of `words`.
    fn held_field(&mut self, name: &str, field: &str, words: &[&str]) -> Option<Type> {
        let open = self.record_opens(name)?;
        let mut body = open + 1..self.strings.closing(open).min(self.tokens.len());
        let at = body.find(|index| {
            self.tokens[*index].kind == TokenKind::Colon
                && self.ident_at(index - 1) == Some(field)
                && self
                    .ident_at(index + 1)
                    .is_some_and(|word| words.contains(&word))
        })?;
        let cursor = std::mem::replace(&mut self.cursor, at + 1);
        let ty = self.ty().ok();
        self.cursor = cursor;
        ty
    }

    /// Whether the record `name` has no type parameters.
    fn plain_record(&self, name: &str) -> bool {
        match self.record_opens(name) {
            Some(open) => open
                .checked_sub(1)
                .is_some_and(|before| self.ident_at(before) == Some(name)),
            None => true,
        }
    }

    /// [`Self::list_field`] of a record without type parameters.
    pub(super) fn plain_list_field(&mut self, name: &str, field: &str) -> Option<Type> {
        (self.plain_record(name))
            .then(|| self.list_field(name, field))
            .flatten()
    }

    /// The type of the `Map` in `field` of the record `name` of this file,
    /// which has no type parameters.
    pub(super) fn plain_map_field(&mut self, name: &str, field: &str) -> Option<Type> {
        (self.plain_record(name))
            .then(|| self.held_field(name, field, &["Map"]))
            .flatten()
    }

    /// Whether a field of the record `name` is a `Vec`, which the record owns.
    pub(super) fn holds_list(&self, name: &str) -> bool {
        let Some(open) = self.record_opens(name) else {
            return self.strings.imported.holds_list(name);
        };
        let mut body = open + 1..self.strings.closing(open).min(self.tokens.len());
        body.any(|index| {
            self.tokens[index].kind == TokenKind::Colon && self.ident_at(index + 1) == Some("Vec")
        })
    }

    /// The name of the record that a name or a path of record fields holds.
    fn path_record(&self, value: &Expr) -> Option<String> {
        match &value.kind {
            ExprKind::Var(name) => match self.strings.declared(name, self.cursor)? {
                Type::Named { name, arguments } if arguments.is_empty() => Some(name.clone()),
                _ => None,
            },
            ExprKind::Project { base, field, .. } => {
                let record = self.path_record(base)?;
                let fields = self.record_fields(&record).into_iter();
                let mut named = fields.filter(|(name, _)| name == field);
                named.next().map(|(_, word)| word.to_owned())
            }
            _ => None,
        }
    }

    /// The element type of the vector in `name.field` or a longer path of
    /// record fields.
    pub(super) fn path_element(&mut self, value: &Expr) -> Option<Type> {
        let ExprKind::Project { base, field, .. } = &value.kind else {
            return None;
        };
        let record = self.path_record(base)?;
        let list = self.list_field(&record, field)?;
        super::list_syntax::vec_element(&list).cloned()
    }

    /// The type of the map in `name.field` or a longer path of record fields.
    pub(super) fn path_map(&mut self, value: &Expr) -> Option<Type> {
        self.path_held(value, &["Map", "StringMap"])
    }

    /// The type of the set at such a place.
    pub(super) fn path_set(&mut self, value: &Expr) -> Option<Type> {
        self.path_held(value, &["Set"])
    }

    fn path_held(&mut self, value: &Expr, words: &[&str]) -> Option<Type> {
        let ExprKind::Project { base, field, .. } = &value.kind else {
            return None;
        };
        let record = self.path_record(base)?;
        self.held_field(&record, field, words)
    }

    /// The fields that the record `name` declares as `string`.
    fn record_texts(&self, name: &str) -> Vec<&str> {
        let fields = self.record_fields(name).into_iter();
        fields
            .filter(|(_, ty)| *ty == "string")
            .map(|(field, _)| field)
            .collect()
    }

    /// The type of `field` in the record `record` of this file, where one word
    /// spells it.
    pub(super) fn record_field(&self, record: &Type, field: &str) -> Option<Type> {
        let Type::Named { name, arguments } = record else {
            return None;
        };
        let fields = self.record_fields(name).into_iter();
        let mut fields = fields.filter(|_| arguments.is_empty());
        let (_, word) = fields.find(|(known, _)| *known == field)?;
        Some(match word {
            "Bytes" => Type::Bytes,
            _ => super::string_plus::word_type(word),
        })
    }

    /// The type of `value`, a field of a name whose record this file declares,
    /// a field of such a field, or a field of `rows[index]`.
    pub(super) fn field_type(&self, value: &Expr) -> Option<Type> {
        let ExprKind::Project { base, field, .. } = &value.kind else {
            return None;
        };
        let record = match &base.kind {
            ExprKind::Var(name) if self.strings.lends_field(name, field, self.cursor) => {
                return Some(Type::Str)
            }
            ExprKind::Var(name) => self.strings.declared(name, self.cursor)?.clone(),
            ExprKind::Project { .. } => self.field_type(base)?,
            ExprKind::Call {
                name,
                type_arguments,
                ..
            } if name == GET_NAME => type_arguments.first()?.clone(),
            _ => return None,
        };
        self.record_field(&record, field)
    }

    /// The record that `value` gives, also a call, a branch or a field of one:
    /// `solve(a).spread`. Only `noted_scalar` and the notes it reads ask, so no
    /// other spelling changes for such a value.
    pub(super) fn printed_record(&self, value: &Expr) -> Option<Type> {
        let record = match &value.kind {
            // A note is newer than the declaration it is read before.
            ExprKind::Var(name) => (self.strings.noted(name, self.cursor))
                .or_else(|| self.strings.declared(name, self.cursor))?
                .clone(),
            ExprKind::Project { base, field, .. } => {
                self.record_field(&self.printed_record(base)?, field)?
            }
            ExprKind::Call {
                name,
                type_arguments,
                ..
            } if name == GET_NAME || name == crate::vec_ops::CLONE_AT_NAME => {
                type_arguments.first()?.clone()
            }
            ExprKind::Call {
                name,
                type_arguments,
                ..
            } if type_arguments.is_empty() => {
                let word = self.known_call(name);
                let word = word.or_else(|| self.strings.imported.result(name).map(str::to_owned));
                super::string_plus::word_type(&word?)
            }
            ExprKind::Block { tail, .. } => return self.printed_record(tail),
            ExprKind::If {
                then_branch,
                else_branch,
                ..
            } => {
                let then = self.printed_record(then_branch);
                return then.or_else(|| self.printed_record(else_branch));
            }
            ExprKind::Match { arms, .. } => {
                return arms.iter().find_map(|arm| self.printed_record(&arm.value));
            }
            _ => return None,
        };
        matches!(&record, Type::Named { arguments, .. } if arguments.is_empty()).then_some(record)
    }

    /// The `Vec<T>` that `value` is, a field of a name whose record declares
    /// it as `Vec` of one word. [`Self::field_type`] knows the fields of one
    /// word only.
    pub(super) fn field_list(&self, value: &Expr) -> Option<Type> {
        let ExprKind::Project { base, field, .. } = &value.kind else {
            return None;
        };
        let record = match &base.kind {
            ExprKind::Var(name) => self.strings.declared(name, self.cursor)?.clone(),
            ExprKind::Project { .. } => self.field_type(base)?,
            _ => return None,
        };
        let Type::Named { name, arguments } = &record else {
            return None;
        };
        if !arguments.is_empty() {
            return None;
        }
        let Some(open) = self.record_opens(name) else {
            return self.strings.imported.list(name, field).cloned();
        };
        let kind = |index: usize| self.tokens.get(index).map(|token| &token.kind);
        let mut body = open + 1..self.strings.closing(open).min(self.tokens.len());
        let at = body.find(|index| {
            kind(*index) == Some(&TokenKind::Colon)
                && self.ident_at(index - 1) == Some(field.as_str())
                && self.ident_at(index + 1) == Some("Vec")
                && kind(index + 2) == Some(&TokenKind::Lt)
                && kind(index + 4) == Some(&TokenKind::Gt)
                && matches!(kind(index + 5), Some(TokenKind::Comma | TokenKind::RBrace))
        })?;
        let element = match self.ident_at(at + 3)? {
            "Bytes" => Type::Bytes,
            word => super::string_plus::word_type(word),
        };
        Some(Type::Named {
            name: "Vec".to_owned(),
            arguments: vec![element],
        })
    }

    /// The type of the item of a loop over `values`: a scalar, or a record.
    pub(super) fn item_type(&self, values: &Expr) -> Option<Type> {
        let ExprKind::Var(name) = &values.kind else {
            return None;
        };
        let element = self.strings.element(name, self.cursor)?;
        let known = super::casts::is_scalar(element)
            || matches!(element, Type::Named { arguments, .. } if arguments.is_empty());
        known.then(|| element.clone())
    }

    /// The type word of `field` in the rows of a `Vec` of `element`, when those
    /// rows own a text, bytes or a vector, so that no read copies a row out.
    pub(super) fn owned_row_field(&self, element: &Type, field: &str) -> Option<&str> {
        let Type::Named { name, arguments } = element else {
            return None;
        };
        if !arguments.is_empty() {
            return None;
        }
        let mut fields = self.record_fields(name);
        if fields.is_empty() {
            fields = super::tuples::words(name);
        }
        let (mut owns, mut found) = (self.holds_list(name), None);
        for (known, ty) in fields {
            owns |= matches!(ty, "string" | "Bytes");
            if known == field {
                found = Some(ty);
            }
        }
        found.filter(|_| owns)
    }

    /// `base.field`, or the read of one field where `base` is `rows[index]`.
    pub(super) fn field_read(&self, base: Expr, field: String, field_span: Span) -> Expr {
        let span = base.span.merge(field_span);
        let row = matches!(&base.kind, ExprKind::Call { name, type_arguments, .. }
            if name == GET_NAME
                && !self.introduces(FIELD_NAME)
                && matches!(type_arguments.as_slice(), [element]
                    if self.owned_row_field(element, &field).is_some()));
        match base.kind {
            ExprKind::Call {
                type_arguments,
                mut args,
                ..
            } if row => {
                args.push(Expr {
                    kind: ExprKind::String(field),
                    span: field_span,
                });
                Expr {
                    kind: ExprKind::Call {
                        name: FIELD_NAME.to_owned(),
                        type_arguments,
                        args,
                    },
                    span,
                }
            }
            kind => Expr {
                kind: ExprKind::Project {
                    base: Box::new(Expr {
                        kind,
                        span: base.span,
                    }),
                    field,
                    field_span,
                },
                span,
            },
        }
    }

    /// What `vec_field<Sale>(rows, i, "item")` gives, when the fields of `Sale`
    /// are known: the scalar, or a `str`. A `Bytes` field is a slice, which no
    /// spelling asks for.
    pub(super) fn row_field_type(&self, value: &Expr) -> Option<Type> {
        let ExprKind::Call {
            name,
            type_arguments,
            args,
        } = &value.kind
        else {
            return None;
        };
        let ([element], [_, _, selector]) = (type_arguments.as_slice(), args.as_slice()) else {
            return None;
        };
        let ExprKind::String(field) = &selector.kind else {
            return None;
        };
        if name != FIELD_NAME || self.introduces(FIELD_NAME) {
            return None;
        }
        match self.owned_row_field(element, field)? {
            "string" => Some(Type::Str),
            word => super::casts::scalar_word(word),
        }
    }

    /// `rows[index].field = value;`: a field of a row has no place of its own.
    /// The cursor is on the `.`.
    pub(super) fn row_field_assignment(&self, rows: &str, element: &Type) -> Diagnostic {
        let field = self.ident_at(self.cursor + 1).unwrap_or("field");
        let lists = matches!(element, Type::Named { name, .. } if self.holds_list(name));
        let help = match self.owned_row_field(element, field) {
            // No operation writes one field of a row that owns a vector.
            _ if lists => format!(
                "replace the row: `let row = vec_clone_at<{element}>({rows}, index);` then \
                 `{rows} = vec_replace<{element}>({rows}, index, {element} {{ … }});`"
            ),
            Some("string" | "Bytes") => format!(
                "replace the row: `{rows} = vec_replace<{element}>({rows}, index, \
                 {element} {{ … }});`"
            ),
            Some(_) => format!(
                "write `{rows} = vec_update_field<{element}>({rows}, index, value, \
                 \"{field}\");`, where `record {element}` and each of its fields have an \
                 `@id`; read a value from `{rows}` in a `let` before it"
            ),
            None => format!(
                "replace the row: `let row = {rows}[index];` then \
                 `{rows}[index] = row with {{ {field}: value }};`"
            ),
        };
        self.error_here("SPX-P106", "an assignment does not reach a field of a row")
            .with_help(help)
    }

    /// The views that a loop over `values` lends as `item.field`, by their
    /// scope names.
    pub(super) fn lent_texts(&self, item: &str, values: &Expr) -> Vec<String> {
        let ExprKind::Var(rows) = &values.kind else {
            return Vec::new();
        };
        match self.strings.element(rows, self.cursor) {
            Some(Type::Named { name, arguments }) if arguments.is_empty() => self
                .record_texts(name)
                .into_iter()
                .map(|field| view_name(item, field))
                .collect(),
            _ => Vec::new(),
        }
    }

    /// `string_as_str(name.field)` where `value` is the `string` field of a
    /// record that a name owns or borrows: a line reads it and moves nothing.
    pub(super) fn text_field_view(&self, value: &Expr) -> Option<Expr> {
        let ExprKind::Project { base, field, .. } = &value.kind else {
            return None;
        };
        let ExprKind::Var(name) = &base.kind else {
            return None;
        };
        if self.strings.lends_field(name, field, self.cursor) {
            return None;
        }
        let record = match self.strings.declared(name, self.cursor)? {
            Type::Named { name, arguments } if arguments.is_empty() => name,
            _ => return None,
        };
        self.record_texts(record)
            .contains(&field.as_str())
            .then(|| Expr {
                span: value.span,
                kind: ExprKind::Call {
                    name: "string_as_str".to_owned(),
                    type_arguments: Vec::new(),
                    args: vec![value.clone()],
                },
            })
    }
}
