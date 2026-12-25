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
//! string_from_f64(x)     f64_shortest_text(x)
//! ```
//!
//! The case functions change the letters `a` to `z` and `A` to `Z` only; every
//! other scalar is copied. `string_from_f64` prints the shortest number that
//! reads back as the same value, by a function that the compiler provides as source
//! (`shortest`), so every backend prints the same bytes. A call is rewritten
//! only where the source spells the type of its argument and the file
//! introduces no such name.

use crate::ast::text_for::TextFor;
use crate::ast::{BinaryOp, Expr, ExprKind, LetSyntax, Span, Statement, Type};

use super::{string_plus::Text, Parser};

mod arithmetic;
mod captured_fields;
pub(super) mod char_classes;
pub(super) mod characters;
mod clash;
mod command_line;
mod decimals;
pub(super) mod filled;
mod first_forms;
mod generated_names;
mod grown;
pub(super) mod joined;
mod laid_out;
pub(super) mod left_out;
pub(super) mod lists;
mod match_forms;
mod method_forms;
mod number;
mod printed_fields;
mod printed_lines;
mod read_numbers;
pub(super) mod replace;
mod roots;
mod short_forms;
mod shortest;
mod small_forms;
pub(super) mod split;
pub(super) mod statistics;
mod text_forms;
mod transcendental;
mod trigonometric;
mod uses_lines;
pub(super) mod words;

const EPRINTLN: &str = "eprintln";
/// A text without the newline of `println`, on either channel.
const PRINT: &str = "print";
const EPRINT: &str = "eprint";
const UPPER: &str = "string_to_upper";
const LOWER: &str = "string_to_lower";
const FROM_F64: &str = "string_from_f64";
const FORMAT: &str = crate::literal_format::NAME;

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
        match name {
            EPRINTLN => return self.println(args, span, "stderr_write"),
            PRINT => return self.printed(args, span, super::println::STDOUT, false),
            EPRINT => return self.printed(args, span, "stderr_write", false),
            _ => {}
        }
        if super::method_calls::free::WORDS.contains(&name) {
            return self.free_function(name, args, span);
        }
        let [argument] = args else {
            return None;
        };
        match name {
            UPPER | LOWER => self.case_text(name == UPPER, argument, span),
            FROM_F64 => self.float_text(argument, span),
            word if read_numbers::WORDS.contains(&word) => self.number_of(word, argument, span),
            // The view of a `str` is that `str`.
            "string_as_str" if self.certain_text(argument) == Some(Text::View) => {
                Some(argument.clone())
            }
            _ => None,
        }
    }

    /// The operands of `string_format` with the `{:…}` fields of its template
    /// (`format_fields`) and each `f64` or `char` value as text.
    pub(super) fn float_values(&mut self, name: &str, args: &mut [Expr]) {
        if name != FORMAT || !self.in_function_body {
            return;
        }
        self.format_fields(args);
        // A list is written as its literal: `[1, 2]`.
        for argument in args.iter_mut().skip(1) {
            let span = argument.span;
            // Also a list in a field, which the function borrows (#3058).
            let field = self.field_type(argument);
            let name = self
                .list_element(argument)
                .or_else(|| {
                    field
                        .as_ref()
                        .and_then(super::list_syntax::vec_element)
                        .cloned()
                })
                .and_then(|element| lists::text(&element));
            if let Some(name) = name {
                let list = std::mem::replace(argument, At(span).int(0));
                *argument = At(span).at(ExprKind::Call {
                    name: name.to_owned(),
                    type_arguments: Vec::new(),
                    args: vec![list],
                });
                self.strings.text_methods.read(name, span);
            }
        }
        if self.introduces(FROM_F64) {
            return;
        }
        for argument in args.iter_mut().skip(1) {
            let span = argument.span;
            let text = self.float_text(argument, span);
            if let Some(text) = text.or_else(|| self.char_text(argument)) {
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

    /// The scalar type of a value that is written as text.
    fn written_scalar(&self, argument: &Expr) -> Option<Type> {
        self.scalar_type(argument)
            .or_else(|| self.noted_scalar(argument))
    }

    /// A `char` as the text that `string_format` writes for it.
    pub(super) fn char_text(&self, argument: &Expr) -> Option<Expr> {
        (self.written_scalar(argument) == Some(Type::Char))
            .then(|| At(argument.span).call("string_from_char", vec![argument.clone()]))
    }

    /// An `f64` as the shortest text that reads back as the same value.
    pub(super) fn float_text(&self, argument: &Expr, span: Span) -> Option<Expr> {
        // Also the `f64` that `Ok(v)` binds from a call of this file (#3058).
        let shown = self
            .written_scalar(argument)
            .or_else(|| self.noted_scalar(argument));
        (shown == Some(Type::F64)).then(|| {
            self.strings.text_methods.read(shortest::SHORTEST, span);
            At(span).call(shortest::SHORTEST, vec![argument.clone()])
        })
    }

    /// An `f64` with `digits` decimals, at most 17: a call of the provided
    /// function, which the file is parsed again with.
    pub(super) fn decimal_text(&self, argument: &Expr, digits: u32, span: Span) -> Expr {
        self.strings.text_methods.read(decimals::FIXED, span);
        let at = At(span);
        let scale = at.float(10_i64.pow(digits) as f64);
        at.call(decimals::FIXED, vec![argument.clone(), scale])
    }
}
