//! `text.contains(x)`, `v.len()` and `v.push(x);`: parse-level spellings of the
//! compiler-owned functions (`docs/METHOD-CALLS-V1.md`).
//!
//! A call is rewritten only where the source spells the receiver's type as
//! `string`, `str` or `Vec<T>`. Those types have no methods of their own, so a
//! class method can never be meant. Names whose meaning differs between
//! languages (`len` of a text, `find`, `trim`, `get`) stay refused by the
//! verifier, which names the functions to choose from. `text.split(separator)`
//! and `text.lines()` are the provided functions of `text_spellings::split`.

use crate::ast::{BinaryOp, Expr, ExprKind, Span, Statement, Type};
use crate::vec_ops::{LEN_NAME, PUSH_NAME};

mod growing_push;

use super::{lazy_run, string_plus::Text, Parser};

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
            // A map has the same `len`.
            if method == "len" {
                if let Some(length) = self.map_length(receiver, span) {
                    return Some(length);
                }
            }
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
            ("split", [separator]) => {
                let name = super::text_spellings::split::SPLIT;
                self.strings.text_methods.read(name, span);
                let args = vec![receiver.clone(), separator.clone()];
                Some(call(name, Vec::new(), args, span))
            }
            (method, [from, to]) if super::text_spellings::replace::is_method(method) => {
                let name = super::text_spellings::replace::REPLACE;
                self.strings.text_methods.read(name, span);
                let args = vec![receiver.clone(), from.clone(), to.clone()];
                Some(call(name, Vec::new(), args, span))
            }
            ("lines", []) => {
                let name = super::text_spellings::split::LINES;
                self.strings.text_methods.read(name, span);
                one(name, receiver.clone())
            }
            ("ends_with", [suffix]) => {
                let name = super::text_spellings::joined::ENDS_WITH;
                self.strings.text_methods.read(name, span);
                let args = vec![receiver.clone(), suffix.clone()];
                Some(call(name, Vec::new(), args, span))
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

    /// The statement `name.push(value);` as `name = vec_push<T>(name, value);`.
    /// Any other value, and any other receiver, is returned unchanged.
    pub(super) fn push_statement(&mut self, value: Expr, end: Span) -> Result<Statement, Expr> {
        let ExprKind::MethodCall {
            receiver,
            method,
            type_arguments,
            args,
            ..
        } = &value.kind
        else {
            return Err(value);
        };
        let (ExprKind::Var(name), "push", [], [item]) = (
            &receiver.kind,
            method.as_str(),
            type_arguments.as_slice(),
            args.as_slice(),
        ) else {
            return Err(value);
        };
        let Some(element) = self.list_element(receiver) else {
            return Err(value);
        };
        let args = vec![(**receiver).clone(), item.clone()];
        let push = Statement::Assign {
            name: name.clone(),
            name_span: receiver.span,
            field: None,
            value: call(PUSH_NAME, vec![element.clone()], args, value.span),
            span: value.span.merge(end),
        };
        let reserve = self
            .reserve_of(&element)
            .filter(|_| self.is_mutable_local(name));
        Ok(match reserve {
            Some(reserve) => self.growing_push(name, receiver, &element, reserve, push),
            None => push,
        })
    }
}
