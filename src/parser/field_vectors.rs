//! A vector that a record holds, where a name of a vector could stand
//! (`docs/LIST-SYNTAX-V1.md`, a vector in a field).
//!
//! ```text
//! Team { scores: [] }          Team { scores: vec_of<i64>() }
//! t.scores.len()               vec_len<i64>(t.scores)
//! t.names.join(", ")           string_join(t.names, ", ")
//! for x in t.scores { … }      let mut c = 0usize; let n = vec_len<i64>(t.scores);
//!                              while c < n { let x = vec_get<i64>(t.scores, c); c = c + 1usize; … }
//! ```
//!
//! The field and its type come from the declaration of the record, so each
//! form is the authored one in every respect. A view of a text lends a vector
//! that a name holds: a loop over the texts of a field copies each of them and
//! lends the copy. A loop over the records of a field reads each with
//! `vec_get<T>`, or copies it with `vec_clone_at<T>` where it owns data.

use crate::ast::{BinaryOp, Expr, ExprKind, Span, Type};
use crate::diagnostic::Diagnostic;
use crate::lexer::TokenKind;
use crate::vec_ops::LEN_NAME;

use super::list_syntax::vec_element;
use super::{casts::is_scalar, lazy_run, text_spellings::joined, Parser};

/// The name that a path of fields starts at.
pub(super) fn root(value: &Expr) -> Option<&str> {
    match &value.kind {
        ExprKind::Var(name) => Some(name),
        ExprKind::Project { base, .. } => root(base),
        _ => None,
    }
}

impl Parser {
    /// The value of `field` in a literal of `record`, with the cursor behind
    /// its `:`. A list in a `Vec` field takes the element type of the field, and
    /// an empty map the types of its `Map` field.
    pub(super) fn field_value(
        &mut self,
        record: &str,
        types: &[Type],
        field: &str,
    ) -> Result<Expr, Diagnostic> {
        let declared = if types.is_empty() && self.in_function_body {
            match self.plain_list_field(record, field) {
                None => self.plain_map_field(record, field),
                list => list,
            }
        } else {
            None
        };
        let Some(declared) = declared else {
            return self.expression(0);
        };
        if let Some(empty) = self.empty_field(&declared)? {
            return Ok(empty);
        }
        let outer = self.expect_list_type(Some(&declared));
        let value = self.expression(0);
        self.restore_list_type(outer);
        let mut value = value?;
        self.expect_constructors(&mut value, &declared)?;
        Ok(value)
    }

    /// `[]` as the whole value of a field declared as `declared`.
    fn empty_field(&mut self, declared: &Type) -> Result<Option<Expr>, Diagnostic> {
        let kind = |ahead: usize| {
            self.tokens
                .get(self.cursor + ahead)
                .map(|token| &token.kind)
        };
        let empty = kind(0) == Some(&TokenKind::LBracket)
            && kind(1) == Some(&TokenKind::RBracket)
            && matches!(kind(2), Some(TokenKind::Comma | TokenKind::RBrace));
        let Some(element) = vec_element(declared).filter(|_| empty).cloned() else {
            return Ok(None);
        };
        let start = self.bump().span;
        let end = self.bump().span;
        self.vec_constructor(vec![element], Vec::new(), start.merge(end))
            .map(Some)
    }

    /// The element type of the vector in a field that a loop reads by its
    /// positions: a scalar, a text, or a record whose fields the source shows.
    pub(super) fn read_field_element(&mut self, value: &Expr) -> Option<Type> {
        let element = self.path_element(value)?;
        let known = element == Type::String
            || is_scalar(&element)
            || self.record_element(&element) && self.element_owns(&element).is_some();
        known.then_some(element)
    }

    /// Whether `element` names a type, not a vector or a scalar.
    pub(super) fn record_element(&self, element: &Type) -> bool {
        matches!(element, Type::Named { arguments, .. } if arguments.is_empty())
            && !is_scalar(element)
    }

    /// `path.len()`, `path.is_empty()` and `path.join(separator)` where the
    /// path of fields ends in a vector.
    pub(super) fn field_vector_method(
        &mut self,
        receiver: &Expr,
        method: &str,
        args: &[Expr],
        span: Span,
    ) -> Option<Expr> {
        let known = matches!((method, args.len()), ("len" | "is_empty", 0) | ("join", 1));
        if !known {
            return None;
        }
        let element = self.path_element(receiver)?;
        let call = |name: &str, type_arguments, args| Expr {
            kind: ExprKind::Call {
                name: name.to_owned(),
                type_arguments,
                args,
            },
            span,
        };
        if let ("join", [separator]) = (method, args) {
            if element != Type::String {
                return None;
            }
            self.strings.text_methods.read(joined::JOIN, span);
            let args = vec![receiver.clone(), separator.clone()];
            return Some(call(joined::JOIN, Vec::new(), args));
        }
        let length = call(LEN_NAME, vec![element], vec![receiver.clone()]);
        if method == "len" {
            return Some(length);
        }
        let zero = Expr {
            kind: ExprKind::Usize(0),
            span,
        };
        Some(lazy_run::pair(length, BinaryOp::Eq, zero))
    }
}
