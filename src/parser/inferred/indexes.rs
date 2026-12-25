//! An `i64` index of a vector (`docs/LIST-SYNTAX-V1.md`).
//!
//! ```text
//! v[i]           (an i64 i)    vec_get<i64>(v, usize_from_i64(i))
//! v[i - 1] = x;                v = vec_set<i64>(v, usize_from_i64(i - 1), x);
//! ```
//!
//! The arithmetic of the index stays `i64`, so `i - 1` below zero is the value
//! that the checked conversion refuses; nothing wraps. An index is the one
//! place with such a conversion, because it can fail already. A `usize` that a
//! binding, a parameter or a result declares keeps asking for `as usize`.

use crate::ast::{Expr, ExprKind, Type};
use crate::parser::text_spellings::lists::STRING_AT;

use super::{call, literal_only, take, Pass};

const CONVERSION: &str = "usize_from_i64";

impl Pass<'_> {
    /// Whether `value` is an `i64` that the source computes, not a literal.
    pub(super) fn counts_in_i64(&self, value: &Expr) -> bool {
        !literal_only(value) && self.certain(value) == Some(Type::I64)
    }

    /// `hi = mid;` where the first value of `hi` was a length, and `Some(mid)`
    /// in a function that returns `Option<usize>`: converted as an index is.
    pub(super) fn counted(&self, value: &mut Expr) {
        if self.counts_in_i64(value) && self.builtin(CONVERSION) {
            converted(value);
        }
    }

    /// The indexes among the arguments of the call `name`. A literal keeps the
    /// rule it had: `v[-1]` stays refused.
    pub(super) fn indexes(&self, name: &str, args: &mut [Expr]) {
        let count = match name {
            "vec_get" | "vec_str_at" | "vec_field" | "vec_set" | "vec_update_field"
            | "vec_replace" | "vec_clone_at" | "vec_row_len" | STRING_AT => 1,
            "vec_cell" => 2,
            _ => return,
        };
        // `day.names[i]` calls a function that the parser puts in the file.
        let provided = name == STRING_AT
            && self
                .signature(name)
                .is_some_and(|known| matches!(known.params[..], [_, (_, Type::Usize)]));
        if !(provided || self.builtin(name)) || !self.builtin(CONVERSION) {
            return;
        }
        for index in args.iter_mut().skip(1).take(count) {
            if self.counts_in_i64(index) {
                converted(index);
            }
        }
    }
}

fn converted(value: &mut Expr) {
    // A block that named an owner around the call.
    if let ExprKind::Block { tail, .. } = &mut value.kind {
        return converted(tail);
    }
    *value = call(CONVERSION, take(value));
}
