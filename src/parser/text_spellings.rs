//! Everyday text calls that are parse-level spellings of operations every
//! backend already lowers (`docs/SOURCE-SPELLINGS-V1.md`).
//!
//! ```text
//! eprintln(text)         println(text) through `stderr_write`
//! string_to_upper(text)  { let mut out = "";
//!                          for ch in text {
//!                              let code = i64_from_char(ch);
//!                              out = string_concat(out, string_from_char(char_from_i64(
//!                                  if code < 97 { code } else { if code > 122 { code } else { code - 32 } })));
//!                          }
//!                          string_concat(out, "") }
//! string_from_f64(x)     { let value = x;
//!                          let size = f64_abs(value);
//!                          let whole = f64_floor(size);
//!                          let scaled = f64_floor((size - whole) * 1000000.0 + 0.5);
//!                          let carry = scaled >= 1000000.0;
//!                          let units = i64_from_f64(if carry { whole + 1.0 } else { whole });
//!                          let millionths = i64_from_f64(if carry { 0.0 } else { scaled });
//!                          sign + string_from_i64(units) + point and zeros + string_from_i64(millionths) }
//! ```
//!
//! The case functions change the letters `a` to `z` and `A` to `Z` only; every
//! other scalar is copied. `string_from_f64` prints six decimals, rounded half
//! up in `f64` arithmetic, so every backend prints the same bytes; NaN and a
//! magnitude of 2^63 or more fail exactly as `i64_from_f64` does. A call is
//! rewritten only where the source spells the type of its argument and the
//! file introduces no such name.

use crate::ast::text_for::TextFor;
use crate::ast::{BinaryOp, Expr, ExprKind, LetSyntax, Span, Statement, Type};

use super::{string_plus::Text, Parser};

mod arithmetic;
pub(super) mod char_classes;
pub(super) mod characters;
mod clash;
mod command_line;
mod grown;
pub(super) mod joined;
mod laid_out;
pub(super) mod left_out;
pub(super) mod lists;
mod number;
mod printed_fields;
mod printed_lines;
pub(super) mod replace;
mod short_forms;
mod small_forms;
mod roots;
pub(super) mod split;
pub(super) mod statistics;
mod transcendental;
mod trigonometric;

const EPRINTLN: &str = "eprintln";
/// A text without the newline of `println`, on either channel.
const PRINT: &str = "print";
const EPRINT: &str = "eprint";
const UPPER: &str = "string_to_upper";
const LOWER: &str = "string_to_lower";
const FROM_F64: &str = "string_from_f64";
const FORMAT: &str = crate::literal_format::NAME;
/// The digits after the decimal point of `string_from_f64`.
const DIGITS: u32 = 6;

/// Builds the generated nodes of one call at its span.
#[derive(Clone, Copy)]
pub(super) struct At(pub(super) Span);

impl At {
    pub(super) fn at(self, kind: ExprKind) -> Expr {
        Expr { kind, span: self.0 }
    }

    pub(super) fn var(self, name: &str) -> Expr {
        self.at(ExprKind::Var(name.to_owned()))
    }

    pub(super) fn int(self, value: i64) -> Expr {
        self.at(ExprKind::Int(value))
    }

    pub(super) fn float(self, value: f64) -> Expr {
        self.at(ExprKind::Float64(value.to_bits()))
    }

    pub(super) fn text(self, value: &str) -> Expr {
        self.at(ExprKind::String(value.to_owned()))
    }

    pub(super) fn call(self, name: &str, args: Vec<Expr>) -> Expr {
        self.at(ExprKind::Call {
            name: name.to_owned(),
            type_arguments: Vec::new(),
            args,
        })
    }

    pub(super) fn binary(self, op: BinaryOp, left: Expr, right: Expr) -> Expr {
        self.at(ExprKind::Binary {
            op,
            left: Box::new(left),
            right: Box::new(right),
        })
    }

    pub(super) fn choose(self, condition: Expr, then: Expr, otherwise: Expr) -> Expr {
        let block = |tail| {
            Box::new(self.at(ExprKind::Block {
                statements: Vec::new(),
                tail: Box::new(tail),
            }))
        };
        self.at(ExprKind::If {
            condition: Box::new(condition),
            then_branch: block(then),
            else_branch: block(otherwise),
        })
    }

    pub(super) fn bind(self, name: &str, mutable: bool, value: Expr) -> Statement {
        Statement::Let {
            syntax: LetSyntax::Authored,
            name: name.to_owned(),
            name_span: self.0,
            mutable,
            declared: None,
            value,
            span: self.0,
        }
    }

    pub(super) fn block(self, statements: Vec<Statement>, tail: Expr) -> Expr {
        self.at(ExprKind::Block {
            statements,
            tail: Box::new(tail),
        })
    }
}

impl Parser {
    /// The operations `name(args)` spells, or `None` where it is an ordinary
    /// call.
    pub(super) fn spelled_call(&mut self, name: &str, args: &[Expr], span: Span) -> Option<Expr> {
        if name == super::println::NAME {
            return self.println(args, span, super::println::STDOUT);
        }
        if !self.in_function_body || self.introduces(name) {
            return None;
        }
        if name == super::env_text::NAME {
            return self.env_get_or(args, span);
        }
        let [argument] = args else {
            return None;
        };
        match name {
            EPRINTLN => self.println(args, span, "stderr_write"),
            PRINT => self.printed(args, span, super::println::STDOUT, false),
            EPRINT => self.printed(args, span, "stderr_write", false),
            UPPER | LOWER => self.case_text(name == UPPER, argument, span),
            FROM_F64 => self.float_text(argument, span),
            _ => None,
        }
    }

    /// The operands of `string_format` with the `{:…}` fields of its template
    /// (`format_fields`) and each `f64` value as text.
    pub(super) fn float_values(&mut self, name: &str, args: &mut [Expr]) {
        if name != FORMAT || !self.in_function_body {
            return;
        }
        self.format_fields(args);
        if self.introduces(FROM_F64) {
            return;
        }
        for argument in args.iter_mut().skip(1) {
            let span = argument.span;
            if let Some(text) = self.float_text(argument, span) {
                *argument = text;
            }
        }
    }

    fn case_text(&mut self, upper: bool, argument: &Expr, span: Span) -> Option<Expr> {
        // The loop this becomes reads a text that `for` reads.
        let owned = match (&argument.kind, self.certain_text(argument)?) {
            (ExprKind::Block { .. }, _) => return None,
            (_, text) => text == Text::Owned,
        };
        let at = At(span);
        let named = matches!(argument.kind, ExprKind::Var(_));
        let out = self.discard_name();
        let code = self.discard_name();
        let form = TextFor {
            item: self.discard_name(),
            item_span: span,
            source: argument.clone(),
            owner: (owned && !named).then(|| self.discard_name()),
            view: (owned || !named).then(|| self.discard_name()),
            owned,
            limit: self.discard_name(),
            offset: self.discard_name(),
            span,
        };
        // `a` to `z` become upper case, `A` to `Z` lower case.
        let (first, last, shift) = if upper {
            (97, 122, BinaryOp::Sub)
        } else {
            (65, 90, BinaryOp::Add)
        };
        let shifted = at.binary(shift, at.var(&code), at.int(32));
        let cased = at.choose(
            at.binary(BinaryOp::Lt, at.var(&code), at.int(first)),
            at.var(&code),
            at.choose(
                at.binary(BinaryOp::Gt, at.var(&code), at.int(last)),
                at.var(&code),
                shifted,
            ),
        );
        let scalar = at.call("char_from_i64", vec![cased]);
        let piece = at.call("string_from_char", vec![scalar]);
        let mut body = Vec::from(form.head());
        body.push(at.bind(
            &code,
            false,
            at.call("i64_from_char", vec![at.var(&form.item)]),
        ));
        body.push(Statement::Assign {
            name: out.clone(),
            name_span: span,
            field: None,
            value: at.call(super::string_plus::CONCAT, vec![at.var(&out), piece]),
            span,
        });
        let mut items = form.prologue();
        items.push(Statement::While {
            condition: Box::new(form.condition()),
            body: Box::new(at.block(body, super::statement_if::zero_at_end(span))),
            span,
        });
        let mut statements = vec![at.bind(&out, true, at.text(""))];
        if form.view.is_some() {
            statements.push(self.lexical_scope(items, span));
        } else {
            statements.extend(items);
        }
        // The value is a call, so the canonical text spells a `string` too.
        let whole = at.call(super::string_plus::CONCAT, vec![at.var(&out), at.text("")]);
        Some(at.block(statements, whole))
    }

    pub(super) fn float_text(&mut self, argument: &Expr, span: Span) -> Option<Expr> {
        (self.scalar_type(argument) == Some(Type::F64))
            .then(|| self.decimal_text(argument, DIGITS, span))
    }

    /// An `f64` with `digits` decimals, at most nine, rounded half up in `f64`
    /// arithmetic.
    pub(super) fn decimal_text(&mut self, argument: &Expr, digits: u32, span: Span) -> Expr {
        let scale = 10_i64.pow(digits) as f64;
        let at = At(span);
        let [value, size, whole, scaled, carry, units, fraction_units] =
            std::array::from_fn(|_| self.discard_name());
        let fraction = at.binary(BinaryOp::Sub, at.var(&size), at.var(&whole));
        let rounded = at.binary(
            BinaryOp::Add,
            at.binary(BinaryOp::Mul, fraction, at.float(scale)),
            at.float(0.5),
        );
        let next = at.binary(BinaryOp::Add, at.var(&whole), at.float(1.0));
        let statements = vec![
            at.bind(&value, false, argument.clone()),
            at.bind(&size, false, at.call("f64_abs", vec![at.var(&value)])),
            at.bind(&whole, false, at.call("f64_floor", vec![at.var(&size)])),
            at.bind(&scaled, false, at.call("f64_floor", vec![rounded])),
            at.bind(
                &carry,
                false,
                at.binary(BinaryOp::Ge, at.var(&scaled), at.float(scale)),
            ),
            at.bind(
                &units,
                false,
                at.call(
                    "i64_from_f64",
                    vec![at.choose(at.var(&carry), next, at.var(&whole))],
                ),
            ),
            at.bind(
                &fraction_units,
                false,
                at.call(
                    "i64_from_f64",
                    vec![at.choose(at.var(&carry), at.float(0.0), at.var(&scaled))],
                ),
            ),
        ];
        // A negative value that rounds to zero prints without a sign.
        let printed = at.binary(BinaryOp::Add, at.var(&units), at.var(&fraction_units));
        let sign = at.choose(
            at.binary(BinaryOp::Lt, at.var(&value), at.float(0.0)),
            at.choose(
                at.binary(BinaryOp::Gt, printed, at.int(0)),
                at.text("-"),
                at.text(""),
            ),
            at.text(""),
        );
        // The point and the zeros before a fraction below each power of ten.
        let pad = (1..digits).rev().fold(at.text("."), |wider, power| {
            let limit = at.int(10_i64.pow(power));
            let below = at.binary(BinaryOp::Lt, at.var(&fraction_units), limit);
            let zeros = "0".repeat((digits - power) as usize);
            at.choose(below, at.text(&format!(".{zeros}")), wider)
        });
        let concat = |left, right| at.call(super::string_plus::CONCAT, vec![left, right]);
        let number = |name: &str| at.call("string_from_i64", vec![at.var(name)]);
        let mut text = concat(sign, number(&units));
        if digits > 0 {
            text = concat(concat(text, pad), number(&fraction_units));
        }
        at.block(statements, text)
    }
}
