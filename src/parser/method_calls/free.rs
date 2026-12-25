//! `max(a, b)`, `min(a, b)`, `abs(x)`, `sum(v)`, `len(v)` and `str(n)` as the
//! methods `a.max(b)`, `v.sum()`, `v.len()` and `n.to_string()`
//! (`docs/METHOD-CALLS-V1.md`, functions of other languages).
//!
//! Each is read only where the source shows the type of its arguments, and a
//! function of the file with that name is called as before. `len` of a text
//! stays refused: languages count bytes, code units or characters.

use crate::ast::{Expr, ExprKind, Span, Type};

use super::super::Parser;
use super::call;

/// The words that may mean a provided function when they are called.
pub(in crate::parser) const WORDS: [&str; 6] = ["abs", "len", "max", "min", "str", "sum"];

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
            _ => None,
        }
    }

    /// An integer or a `char` whose type the source shows, as its text. The
    /// digits of an `f64` differ between languages, so `x.to_string()` of one
    /// stays refused and names `string_format("{:.2}", x)`.
    pub(in crate::parser) fn shown_scalar(&self, value: &Expr, span: Span) -> Option<Expr> {
        let name = match self.scalar_type(value)? {
            Type::I64 => "string_from_i64",
            Type::Usize => "string_from_usize",
            Type::Char => "string_from_char",
            _ => return None,
        };
        (!self.introduces(name)).then(|| call(name, Vec::new(), vec![value.clone()], span))
    }
}
