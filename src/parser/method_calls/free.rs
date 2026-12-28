//! `max(a, b)`, `min(a, b)`, `abs(x)`, `sum(v)`, `len(v)` and `str(n)` as the
//! methods `a.max(b)`, `v.sum()`, `v.len()` and `n.to_string()`
//! (`docs/METHOD-CALLS-V1.md`, functions of other languages).
//!
//! Each is read only where the source shows the type of its arguments, and a
//! function of the file with that name is called as before. `len` of a text
//! stays refused: languages count bytes, code units or characters.

use crate::ast::{Expr, ExprKind, Span, Type};

use super::super::Parser;
use super::{call, view};
use crate::parser::string_plus::Text;

/// The words that `json_values` leaves to the types of their arguments.
pub(in crate::parser) const JSON_WORDS: [&str; 7] = [
    "json_at",
    "json_key_get",
    "json_key_has",
    "json_must_of",
    "json_name",
    "json_of",
    "json_parse_of",
];

/// The words that may mean a provided function when they are called.
pub(in crate::parser) const WORDS: [&str; 13] = [
    "abs",
    "json_at",
    "json_key_get",
    "json_key_has",
    "json_must_of",
    "json_name",
    "json_of",
    "json_parse_of",
    "len",
    "max",
    "min",
    "str",
    "sum",
];

impl Parser {
    pub(in crate::parser) fn free_function(
        &mut self,
        name: &str,
        args: &[Expr],
        span: Span,
    ) -> Option<Expr> {
        match (name, args) {
            ("abs", [value]) => self.number_method(value, name, &[], span),
            ("sum" | "len", [list]) if super::named(list) => {
                let of_list = self.list_element(list).is_some()
                    || matches!(&list.kind, ExprKind::Var(map) if self.entry_of(map).is_some());
                of_list
                    .then(|| self.known_method(list, name, &[], span))
                    .flatten()
            }
            ("max" | "min", [list]) => self.list_method(list, name, &[], span),
            ("max" | "min", [first, others @ ..]) if !others.is_empty() => {
                let mut value = first.clone();
                for other in others {
                    value = self.number_method(&value, name, std::slice::from_ref(other), span)?;
                }
                Some(value)
            }
            ("str", [value]) => self.shown_scalar(value, span),
            _ if JSON_WORDS.contains(&name) => self.json(name, args, span),
            _ => None,
        }
    }

    fn provided(&self, name: &'static str, args: Vec<Expr>, span: Span) -> Expr {
        self.strings.text_methods.read(name, span);
        call(name, Vec::new(), args, span)
    }

    /// `json_of(x)` is the `Json` of `x`, `json_at(text, nodes, node, key)` a member
    /// or an element, two ask for a member, `json_name(x)` is a key as a text of
    /// its own, and `json_parse_of(x)` reads a text that has no name (`json_values`).
    fn json(&mut self, name: &str, args: &[Expr], span: Span) -> Option<Expr> {
        if let ("json_of", [value]) = (name, args) {
            if let Some(text) = self.certain_text(value) {
                return Some(self.with_view(value, text, span, |parser, value| {
                    parser.provided("json_string", vec![value], span)
                }));
            }
            let widened = |name: &str| call(name, Vec::new(), vec![value.clone()], span);
            let (name, value) = match self.scalar_type(value) {
                Some(Type::I64) => ("json_i64", value.clone()),
                Some(Type::Usize) => ("json_i64", widened("i64_from_usize")),
                Some(Type::Char) => {
                    let text = widened("string_from_char");
                    return Some(self.with_view(&text, Text::Owned, span, |parser, value| {
                        parser.provided("json_string", vec![value], span)
                    }));
                }
                Some(Type::F64) => ("json_f64", value.clone()),
                Some(Type::Bool) => ("json_bool", value.clone()),
                None if tests(value) => ("json_bool", value.clone()),
                // Its parameter is a `Json`, so another type is refused there.
                _ => ("json_value", value.clone()),
            };
            return Some(self.provided(name, vec![value], span));
        }
        if let ("json_parse_of" | "json_must_of", [text]) = (name, args) {
            let function = if name == "json_parse_of" {
                "json_parse"
            } else {
                "json_must"
            };
            let kind = if self.is_str_text(text) {
                Text::View
            } else {
                Text::Owned
            };
            return Some(self.with_view(text, kind, span, |parser, text| {
                parser.provided(function, vec![text], span)
            }));
        }
        if let ("json_name", [key]) = (name, args) {
            let copied = |key: Expr| call("string_from_str", Vec::new(), vec![key], span);
            let named = matches!(key.kind, ExprKind::Var(_) | ExprKind::Project { .. });
            return Some(match self.certain_text(key) {
                Some(Text::View) => copied(key.clone()),
                Some(Text::Owned) if named => copied(view(key)),
                _ => key.clone(),
            });
        }
        let [text, nodes, node, key] = args else {
            return None;
        };
        let place = [text.clone(), nodes.clone(), node.clone()];
        let function = match name {
            "json_key_get" => "json_get",
            "json_key_has" => "json_has",
            _ => "json_field",
        };
        let kind = match self.certain_text(key) {
            Some(kind) => kind,
            // A name that a later round knows is a text by its call then.
            None if name != "json_at" => Text::View,
            None => {
                let index = match self.scalar_type(key) {
                    Some(Type::Usize) => {
                        call("i64_from_usize", Vec::new(), vec![key.clone()], key.span)
                    }
                    _ => key.clone(),
                };
                let args = place.into_iter().chain([index]).collect();
                return Some(self.provided("json_item", args, span));
            }
        };
        Some(self.with_view(key, kind, span, |parser, key| {
            let args = place.into_iter().chain([key]).collect();
            parser.provided(function, args, span)
        }))
    }

    /// `build` of `value` as a `str`: a literal and a name as they are, and every
    /// other owned text under a name, as only a name is lent.
    fn with_view(
        &mut self,
        value: &Expr,
        kind: Text,
        span: Span,
        build: impl FnOnce(&Self, Expr) -> Expr,
    ) -> Expr {
        if let ExprKind::String(text) = &value.kind {
            let literal = Expr {
                kind: ExprKind::BorrowedUtf8Literal(text.clone()),
                span: value.span,
            };
            return build(self, literal);
        }
        if kind == Text::View {
            return build(self, value.clone());
        }
        if super::named(value) {
            return build(self, view(value));
        }
        let mut statements = Vec::new();
        let name = self.bind(value.clone(), &mut statements);
        let tail = build(self, view(&name));
        Expr {
            kind: ExprKind::Block {
                statements,
                tail: Box::new(tail),
            },
            span,
        }
    }

    /// A number or a `char` whose type the source shows, as its text.
    pub(in crate::parser) fn shown_scalar(&self, value: &Expr, span: Span) -> Option<Expr> {
        let name = match self.scalar_type(value)? {
            Type::I64 => "string_from_i64",
            Type::Usize => "string_from_usize",
            Type::Char => "string_from_char",
            Type::F64 if !self.introduces("string_from_f64") => {
                return self.float_text(value, span);
            }
            _ => return None,
        };
        (!self.introduces(name)).then(|| call(name, Vec::new(), vec![value.clone()], span))
    }
}

/// Whether `value` is a comparison or a test, so a `bool`.
fn tests(value: &Expr) -> bool {
    use crate::ast::{BinaryOp, UnaryOp};
    match &value.kind {
        ExprKind::Binary { op, .. } => matches!(
            op,
            BinaryOp::Eq
                | BinaryOp::Ne
                | BinaryOp::Lt
                | BinaryOp::Le
                | BinaryOp::Gt
                | BinaryOp::Ge
                | BinaryOp::And
                | BinaryOp::Or
        ),
        ExprKind::Unary { op, .. } => matches!(op, UnaryOp::Not),
        _ => false,
    }
}
