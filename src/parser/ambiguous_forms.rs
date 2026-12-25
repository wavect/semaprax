//! Forms that other languages read in different ways, refused with the forms
//! to choose from: `text[1]` and `0 <= r < 4`.

use crate::ast::{BinaryOp, Expr, ExprKind};
use crate::diagnostic::Diagnostic;

use super::Parser;

const TEXT_INDEX_HELP: &str =
    "`s[1]` is a byte in some languages and a character in others, so write the one you mean: \
     `let chars = s.chars();` and then `chars[1]` is the character; `string_byte_at(s, 1)` on a \
     `string` is the byte, an `i64`; `string_slice(s, 1, 3)` is the text from byte 1 up to byte \
     3; `for c in s { … }` visits every character";

fn orders(op: BinaryOp) -> bool {
    matches!(
        op,
        BinaryOp::Lt | BinaryOp::Le | BinaryOp::Gt | BinaryOp::Ge
    )
}

/// The source of a name, a field or a whole number, for a help line.
fn spelled(value: &Expr) -> Option<String> {
    match &value.kind {
        ExprKind::Var(name) => Some(name.clone()),
        ExprKind::Int(number) => Some(number.to_string()),
        ExprKind::Project { base, field, .. } => Some(format!("{}.{field}", spelled(base)?)),
        _ => None,
    }
}

impl Parser {
    /// `text[index]` with the cursor on its `[`.
    pub(super) fn text_index(&self, text: &Expr) -> Result<(), Diagnostic> {
        if !self.in_function_body || self.certain_text(text).is_none() {
            return Ok(());
        }
        Err(self
            .error_here("SPX-P106", "an index does not read a text")
            .with_help(TEXT_INDEX_HELP))
    }

    /// `a <= b < c` where `left` is `a <= b`: a `bool`, which has no order.
    pub(super) fn chained_comparison(
        &self,
        left: &Expr,
        op: BinaryOp,
        right: &Expr,
    ) -> Result<(), Diagnostic> {
        let ExprKind::Binary {
            op: first,
            left: low,
            right: middle,
        } = &left.kind
        else {
            return Ok(());
        };
        // `(a < b) < c` compares a `bool`, which the verifier names.
        let grouped = left.span != low.span.merge(middle.span);
        if grouped || !orders(op) || !orders(*first) {
            return Ok(());
        }
        let help = match (spelled(low), spelled(middle), spelled(right)) {
            (Some(low), Some(middle), Some(high)) => {
                let (first, op) = (first.text(), op.text());
                format!("write `{low} {first} {middle} && {middle} {op} {high}`")
            }
            _ => "bind the value in the middle and compare it twice: `let at = …;` and then \
                  `0 <= at && at < 4`"
                .to_owned(),
        };
        Err(Diagnostic::error(
            "SPX-P106",
            "a comparison compares two values, and this one is chained",
            left.span.merge(right.span),
        )
        .at_path(&self.path)
        .with_help(help))
    }
}
