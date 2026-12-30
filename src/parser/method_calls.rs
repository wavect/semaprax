//! `text.contains(x)`, `v.len()` and `v.push(x);`: parse-level spellings of the
//! compiler-owned functions (`docs/METHOD-CALLS-V1.md`). `values` has the methods
//! of numbers and the ones that read or order a whole vector.
//!
//! A call is rewritten only where the source spells the receiver's type as
//! `string`, `str` or `Vec<T>`. Those types have no methods of their own, so a
//! class method can never be meant. Names whose meaning differs between
//! languages (`len` of a text, `find`, `trim`, `get`) stay refused by the
//! verifier, which names the functions to choose from. `text.split(separator)`
//! and `text.lines()` are the provided functions of `text_spellings::split`.

use crate::ast::{BinaryOp, Expr, ExprKind, Span, Type};
use crate::vec_ops::LEN_NAME;

pub(super) mod free;
mod growing_push;
pub(super) mod in_place;
mod last;
pub(super) mod ok_or;
mod outcomes;
pub(super) mod taken;

use super::{lazy_run, string_plus::Text, Parser};

mod values;

fn call(name: &str, type_arguments: Vec<Type>, args: Vec<Expr>, span: Span) -> Expr {
    Expr {
        kind: ExprKind::Call {
            name: name.to_owned(),
            type_arguments,
            args,
        },
        span,
    }
}

/// The view of a named `string`.
fn view(name: &Expr) -> Expr {
    call("string_as_str", Vec::new(), vec![name.clone()], name.span)
}

fn named(value: &Expr) -> bool {
    matches!(value.kind, ExprKind::Var(_))
}

impl Parser {
    /// `receiver.method(args)` as the function it means, or `None` where the
    /// verifier decides, including every class method.
    pub(super) fn known_method(
        &mut self,
        receiver: &Expr,
        method: &str,
        args: &[Expr],
        span: Span,
    ) -> Option<Expr> {
        // The text field of a record is read where it is.
        if let Some(view) = self.text_field_view(receiver) {
            return self.known_method(&view, method, args, span);
        }
        if let Some(value) = self.in_place_method(receiver, method, args, span) {
            return Some(value);
        }
        self.open_method(receiver, method, args, span);
        if let Some(value) = self.popped_or(receiver, method, args, span) {
            return Some(value);
        }
        if let ("unwrap", []) = (method, args) {
            if let Some(number) = self.unwrapped_number(receiver, span) {
                return Some(number);
            }
        }
        if let ("unwrap_or", [fallback]) = (method, args) {
            if let Some(value) = self.stored_or(receiver, fallback) {
                return Some(value);
            }
            if let Some(value) = self.unwrapped_or(receiver, fallback, span) {
                return Some(value);
            }
        }
        if args.is_empty() {
            if let Some(value) = self.tested_outcome(receiver, method, span) {
                return Some(value);
            }
        }
        if let ("ok_or", [error]) = (method, args) {
            if let Some(value) = self.ok_or(receiver, error, span) {
                return Some(value);
            }
        }
        if named(receiver) && args.is_empty() && matches!(method, "len" | "is_empty") {
            if let Some(element) = self.list_element(receiver) {
                let length = call(LEN_NAME, vec![element], vec![receiver.clone()], span);
                if method == "len" {
                    return Some(length);
                }
                let zero = Expr {
                    kind: ExprKind::Usize(0),
                    span,
                };
                return Some(lazy_run::pair(length, BinaryOp::Eq, zero));
            }
        }
        // A map has the same `len`, also in a field.
        if args.is_empty() && method == "len" {
            if let Some(length) = self.map_length(receiver, span) {
                return Some(length);
            }
        }
        if named(receiver) && args.is_empty() && method == "last" {
            if let Some(last) = self.last_method(receiver, span) {
                return Some(last);
            }
        }
        if named(receiver) && args.is_empty() && method == "first" {
            if let Some(first) = self.first_method(receiver, span) {
                return Some(first);
            }
        }
        if named(receiver) && args.is_empty() && method == "pop" {
            return self.pop_value(receiver, span);
        }
        if let Some(value) = self.field_vector_method(receiver, method, args, span) {
            return Some(value);
        }
        if let Some(read) = self.map_method(receiver, method, args, span) {
            return Some(read);
        }
        if args.is_empty() && self.is_char(receiver) {
            if let Some(name) = super::text_spellings::char_classes::function(method) {
                self.strings.text_methods.read(name, span);
                return Some(call(name, Vec::new(), vec![receiver.clone()], span));
            }
        }
        // `names.join(sep)` on a `Vec<string>` the source spells.
        if let (true, "join", [separator]) = (named(receiver), method, args) {
            if self.list_element(receiver) == Some(Type::String) {
                let name = super::text_spellings::joined::JOIN;
                self.strings.text_methods.read(name, span);
                let args = vec![receiver.clone(), separator.clone()];
                return Some(call(name, Vec::new(), args, span));
            }
        }
        if let Some(known) = self
            .number_method(receiver, method, args, span)
            .or_else(|| self.list_method(receiver, method, args, span))
        {
            return Some(known);
        }
        if let ("to_string", []) = (method, args) {
            if let Some(text) = self.shown_scalar(receiver, span) {
                return Some(text);
            }
        }
        let owned = match self.certain_text(receiver) {
            Some(text) => text == Text::Owned,
            None if self.is_string_text(receiver) => true,
            None => return None,
        };
        let one = |name: &str, value: Expr| Some(call(name, Vec::new(), vec![value], span));
        match (method, args) {
            ("is_empty", []) if owned => one("string_is_empty", receiver.clone()),
            ("is_empty", []) => one("str_is_empty", receiver.clone()),
            ("as_str", []) if owned && named(receiver) => one("string_as_str", receiver.clone()),
            // A literal or call result is an owned text of its own already.
            ("to_string", []) if owned && !named(receiver) => Some(receiver.clone()),
            ("to_string", []) if owned => one("string_from_str", view(receiver)),
            ("to_string", []) => one("string_from_str", receiver.clone()),
            // Only a text receiver reaches this match, so a class method of
            // the same name never brings the function in.
            (
                "split" | "ends_with" | "count" | "trim_chars" | "trim_start" | "trim_end"
                | "strip_prefix" | "strip_suffix",
                [other],
            ) => {
                let name = match method {
                    "split" => super::text_spellings::split::SPLIT,
                    "count" => super::text_spellings::words::COUNT,
                    "ends_with" => super::text_spellings::joined::ENDS_WITH,
                    "strip_prefix" => super::text_spellings::joined::STRIP_PREFIX,
                    "strip_suffix" => super::text_spellings::joined::STRIP_SUFFIX,
                    "trim_chars" => "string_trim_chars",
                    "trim_start" => "string_trim_start",
                    _ => "string_trim_end",
                };
                self.strings.text_methods.read(name, span);
                let args = vec![receiver.clone(), other.clone()];
                Some(call(name, Vec::new(), args, span))
            }
            (method, [from, to]) if super::text_spellings::replace::is_method(method) => {
                let name = super::text_spellings::replace::REPLACE;
                self.strings.text_methods.read(name, span);
                let args = vec![receiver.clone(), from.clone(), to.clone()];
                Some(call(name, Vec::new(), args, span))
            }
            ("scalar_at" | "byte_offset", [ordinal]) => {
                let name = match method {
                    "scalar_at" => super::text_spellings::ordinals::SCALAR_AT,
                    _ => super::text_spellings::ordinals::BYTE_OFFSET,
                };
                self.strings.text_methods.read(name, span);
                let args = vec![receiver.clone(), ordinal.clone()];
                Some(call(name, Vec::new(), args, span))
            }
            ("find_scalar" | "substring" | "char_at_or", [first, second]) => {
                let name = match method {
                    "substring" => super::text_spellings::ordinals::SUBSTRING,
                    "char_at_or" => super::text_spellings::ordinals::CHAR_AT_OR,
                    _ => super::text_spellings::ordinals::FIND_SCALAR,
                };
                self.strings.text_methods.read(name, span);
                let args = vec![receiver.clone(), first.clone(), second.clone()];
                Some(call(name, Vec::new(), args, span))
            }
            ("repeat", [count]) => {
                let name = super::text_spellings::joined::REPEAT;
                self.strings.text_methods.read(name, span);
                let count = match self.scalar_type(count) {
                    Some(Type::Usize) => call(
                        "i64_from_usize",
                        Vec::new(),
                        vec![count.clone()],
                        count.span,
                    ),
                    _ => count.clone(),
                };
                let args = vec![receiver.clone(), count];
                Some(call(name, Vec::new(), args, span))
            }
            ("lines", []) => {
                let name = super::text_spellings::split::LINES;
                self.strings.text_methods.read(name, span);
                one(name, receiver.clone())
            }
            ("split_whitespace" | "words", []) => {
                let name = super::text_spellings::words::WORDS;
                self.strings.text_methods.read(name, span);
                one(name, receiver.clone())
            }
            // `for c in text.chars() {` visits the text itself.
            ("chars", []) if self.is_visited(receiver) => Some(receiver.clone()),
            ("chars", []) => {
                let name = super::text_spellings::characters::CHARS;
                self.strings.text_methods.read(name, span);
                one(name, receiver.clone())
            }
            ("contains", [other]) => self.text_test("contains", receiver, owned, other, span),
            ("starts_with", [other]) => self.text_test("starts_with", receiver, owned, other, span),
            _ => None,
        }
    }

    /// Whether the source spells `value` as a `char`: a literal, or a name
    /// declared with that type.
    fn is_char(&self, value: &Expr) -> bool {
        match &value.kind {
            ExprKind::Char(_) => true,
            ExprKind::Var(name) => self.strings.declared(name, self.cursor) == Some(&Type::Char),
            _ => false,
        }
    }

    /// `string_<test>` over two owned texts, `str_<test>` where one is a view.
    /// Neither consumes a name.
    pub(super) fn text_test(
        &mut self,
        test: &str,
        receiver: &Expr,
        owned: bool,
        other: &Expr,
        span: Span,
    ) -> Option<Expr> {
        let borrowed = self.is_str_text(other);
        let views = |receiver, other| {
            let name = format!("str_{test}");
            Some(call(&name, Vec::new(), vec![receiver, other], span))
        };
        if owned && !borrowed {
            let args = vec![receiver.clone(), other.clone()];
            return Some(call(&format!("string_{test}"), Vec::new(), args, span));
        }
        if owned {
            return named(receiver)
                .then(|| views(view(receiver), other.clone()))
                .flatten();
        }
        if !self.is_string_text(other) {
            return views(receiver.clone(), other.clone());
        }
        if named(other) {
            return views(receiver.clone(), view(other));
        }
        // An owned value needs a name to be borrowed. It is evaluated first, so
        // one of the two must be free of effects and failure.
        if !named(receiver) && !matches!(other.kind, ExprKind::String(_)) {
            return None;
        }
        let mut statements = Vec::new();
        let other = self.bind(other.clone(), &mut statements);
        let tail = views(receiver.clone(), view(&other))?;
        Some(Expr {
            kind: ExprKind::Block {
                statements,
                tail: Box::new(tail),
            },
            span,
        })
    }
}
