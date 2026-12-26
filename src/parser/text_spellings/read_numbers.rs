//! `i64(text)` and `f64(text)`: the number that a text spells, provided
//! functions of `split` (`docs/TEXT-TOOLKIT-V1.md`, numbers from text).
//!
//! ```text
//! i64(parts[1])                    i64_from_text(parts[1])
//! string_to_f64(word).unwrap()     f64_from_text(word)
//! i64(x)  f64(n)   of a number     i64_from_f64(x)  f64_from_i64(n)
//! ```
//!
//! `string_to_i64` answers with an `Option`. A program that knows its text
//! wrote `.unwrap_or(0)` after it, which turns a broken text into a number. A
//! text without a number fails here, with the contract that names it. `int`
//! and `float` are the same two words from other languages. A function of the
//! file with one of the four names is called as before.

use crate::ast::{Expr, ExprKind, Span, Type};

use super::super::Parser;
use super::split::Function;
use super::At;

const TO_I64: &str = "i64_from_text";
const TO_F64: &str = "f64_from_text";
const CHECK: &str = "text_is_number";

/// The words that a call spells for one of the two.
pub(super) const WORDS: [&str; 4] = ["i64", "int", "f64", "float"];

const TO_I64_SOURCE: &str = r#"
@id("MODULE.i64_from_text")
fn i64_from_text(text: borrow str) -> i64
{
    match string_to_i64(string_from_str(text)) { Some(n) => n, None => text_is_number(false), }
}
"#;

const TO_F64_SOURCE: &str = r#"
@id("MODULE.f64_from_text")
fn f64_from_text(text: borrow str) -> f64
{
    match string_to_f64(text) { Some(n) => n, None => f64_from_i64(text_is_number(false)), }
}
"#;

/// The failure of both: its precondition is what the message prints.
const CHECK_SOURCE: &str = r#"
@id("MODULE.text_is_number")
fn text_is_number(is_number: bool) -> i64
    requires is_number
{
    0
}
"#;

/// Before `string_to_f64`, which one of them calls.
pub(super) const FUNCTIONS: [Function; 3] = [
    (TO_I64, "", TO_I64_SOURCE),
    (TO_F64, "", TO_F64_SOURCE),
    (CHECK, "", CHECK_SOURCE),
];

impl Parser {
    /// `i64(value)` of a text or a number whose type the source shows.
    pub(super) fn number_of(&mut self, word: &str, value: &Expr, span: Span) -> Option<Expr> {
        let to = match word {
            "i64" | "int" => Type::I64,
            _ => Type::F64,
        };
        if self.is_str_text(value) || self.is_string_text(value) {
            return Some(self.number_from_text(&to, value.clone(), span));
        }
        let from = self.scalar_type(value)?;
        super::super::casts::converted(value.clone(), &from, &to, span)
    }

    fn number_from_text(&mut self, to: &Type, text: Expr, span: Span) -> Expr {
        let name = if *to == Type::I64 { TO_I64 } else { TO_F64 };
        self.strings.text_methods.read(name, span);
        self.name_views(At(span).call(name, vec![text]))
    }

    /// `string_to_i64(text).unwrap()`.
    pub(in crate::parser) fn unwrapped_number(&mut self, read: &Expr, span: Span) -> Option<Expr> {
        let ExprKind::Call { name, args, .. } = &read.kind else {
            return None;
        };
        let to = match name.as_str() {
            "string_to_i64" => Type::I64,
            "string_to_f64" => Type::F64,
            _ => return None,
        };
        let [text] = args.as_slice() else {
            return None;
        };
        if self.introduces(name) {
            return None;
        }
        // The copy that `string_to_i64` takes of a view.
        let text = match &text.kind {
            ExprKind::Call { name, args, .. } if name == "string_from_str" && args.len() == 1 => {
                &args[0]
            }
            _ => text,
        };
        Some(self.number_from_text(&to, text.clone(), span))
    }
}
