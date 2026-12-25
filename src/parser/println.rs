//! `println(text)`: parse-level spelling of one `stdout_write` of a text and a
//! final newline.
//!
//! ```text
//! println(name)    { let line = string_concat(string_from_str(string_as_str(name)), "\n");
//!                    let view = string_as_str(line);
//!                    stdout_write(str_as_bytes(view)) }
//! ```
//!
//! `print(text)` and `eprint(text)` are the same write without the newline:
//! the block binds the text itself, a copy where it is a name. An `if` or
//! `match` of texts is one text (`branch_texts`).
//!
//! `println("{} of {}", a, b)`, and so the other three, is the line
//! `string_format("{} of {}", a, b)`. A template is a literal with a field and
//! at least one value after it, so one argument alone keeps its text. A field
//! that holds its value, `{a}`, has it after the template already (`captured`).
//!
//! `println(n)` of a value whose text type the file does not spell, such as a
//! number or a `bool`, is `println("{}", n)`; a value that `{}` refuses keeps
//! the refusal of `string_format`.
//!
//! The rewrite adds no authority: `stdout_write` keeps requiring the
//! `process.stdout.write` effect and permit. A name is copied, not consumed.
//! The value is the byte count of `stdout_write`, so discarding it hides
//! nothing: the operation has no failing result, and a failed physical flush
//! fails the process adapter.

use crate::ast::{Expr, ExprKind, LetSyntax, Span, Statement};

use super::{string_plus::Text, Parser};

pub(super) const NAME: &str = "println";
/// The write of `println`; `eprintln` is the same line through `stderr_write`
/// (`text_spellings`).
pub(super) const STDOUT: &str = "stdout_write";
const FORMAT: &str = crate::literal_format::NAME;
/// Compiler functions that return a `str`.
pub(super) const STR_CALLS: [&str; 5] = [
    "arg_utf8",
    "env_name_utf8",
    "env_value_utf8",
    "string_as_str",
    "vec_str_at",
];

fn call(name: &str, argument: Expr, rest: Option<Expr>) -> Expr {
    Expr {
        span: argument.span,
        kind: ExprKind::Call {
            name: name.to_owned(),
            type_arguments: Vec::new(),
            args: std::iter::once(argument).chain(rest).collect(),
        },
    }
}

fn text(value: String, span: Span) -> Expr {
    Expr {
        kind: ExprKind::String(value),
        span,
    }
}

impl Parser {
    /// `println(argument)` as the `write` it means, or `None` where the file
    /// declares its own `println` or the source does not spell a text type.
    pub(super) fn println(&mut self, args: &[Expr], span: Span, write: &str) -> Option<Expr> {
        if write == STDOUT && self.strings.declares_println {
            return None;
        }
        self.printed(args, span, write, true)
    }

    /// `print(argument)` or, with `newline`, `println(argument)` as the
    /// `write` it means, or `None` where the source does not spell a text
    /// type.
    pub(super) fn printed(
        &mut self,
        args: &[Expr],
        span: Span,
        write: &str,
        newline: bool,
    ) -> Option<Expr> {
        if !self.in_function_body {
            return None;
        }
        let line = self.template_line(args, span);
        let argument = match (&line, args) {
            (Some(line), _) => line,
            (None, [argument]) => argument,
            _ => return None,
        };
        // The text field of a record is read, not moved out.
        let field = self.text_field_view(argument);
        let branches = self.printed_branches(argument);
        let argument = field.as_ref().or(branches.as_ref()).unwrap_or(argument);
        let string = branches.is_some()
            || self.is_string_text(argument)
            || self.certain_text(argument).is_none() && self.noted_text(argument);
        if !string && !self.is_str_text(argument) {
            // A value that is no text prints as in `println("{}", value)`.
            let [value] = args else { return None };
            if self.introduces(FORMAT) {
                return None;
            }
            let template = text("{}".to_owned(), value.span);
            return self.printed(&[template, value.clone()], span, write, newline);
        }
        let mut statements = Vec::new();
        let line = match &argument.kind {
            ExprKind::String(value) | ExprKind::BorrowedUtf8Literal(value) => {
                let end = if newline { "\n" } else { "" };
                text(format!("{value}{end}"), argument.span)
            }
            kind => {
                let owned = match (string, kind) {
                    (true, ExprKind::Var(_)) => {
                        let view = call("string_as_str", argument.clone(), None);
                        call("string_from_str", view, None)
                    }
                    (true, _) => argument.clone(),
                    (false, ExprKind::Var(_)) => call("string_from_str", argument.clone(), None),
                    // A computed view needs a name to be read through.
                    (false, _) => {
                        let view = self.bind(argument.clone(), &mut statements);
                        call("string_from_str", view, None)
                    }
                };
                if newline {
                    let end = text("\n".to_owned(), argument.span);
                    call("string_concat", owned, Some(end))
                } else {
                    owned
                }
            }
        };
        let line = self.bind(line, &mut statements);
        let view = self.bind(call("string_as_str", line, None), &mut statements);
        let mut write = call(write, call("str_as_bytes", view, None), None);
        write.span = span;
        self.strings.printed.insert((span.start, span.end));
        Some(Expr {
            span,
            kind: ExprKind::Block {
                statements,
                tail: Box::new(write),
            },
        })
    }

    /// `string_format(template, values…)` for the arguments of a line with a
    /// template.
    fn template_line(&mut self, args: &[Expr], span: Span) -> Option<Expr> {
        let [template, values @ ..] = args else {
            return None;
        };
        let fields = matches!(&template.kind, ExprKind::String(text) if text.contains('{'));
        if !fields || values.is_empty() || self.introduces(FORMAT) {
            return None;
        }
        let mut args = vec![template.clone()];
        for value in values {
            let value = self.line_value(value);
            args.push(value);
        }
        self.float_values(FORMAT, &mut args);
        Some(self.name_views(Expr {
            kind: ExprKind::Call {
                name: FORMAT.to_owned(),
                type_arguments: Vec::new(),
                args,
            },
            span,
        }))
    }

    /// A value of a template. A name and the text field of a record are copied,
    /// as in a line of their own.
    fn line_value(&mut self, value: &Expr) -> Expr {
        if let Some(view) = self.text_field_view(value) {
            let mut statements = Vec::new();
            let view = self.bind(view, &mut statements);
            return Expr {
                span: value.span,
                kind: ExprKind::Block {
                    statements,
                    tail: Box::new(call("string_from_str", view, None)),
                },
            };
        }
        if matches!(value.kind, ExprKind::Var(_)) && self.is_string_text(value) {
            let view = call("string_as_str", value.clone(), None);
            return call("string_from_str", view, None);
        }
        value.clone()
    }

    /// Bind `value` to a fresh name and return a use of that name.
    pub(super) fn bind(&mut self, value: Expr, statements: &mut Vec<Statement>) -> Expr {
        let name = self.discard_name();
        let span = value.span;
        statements.push(Statement::Let {
            syntax: LetSyntax::Authored,
            name: name.clone(),
            name_span: span,
            mutable: false,
            declared: None,
            value,
            span,
        });
        Expr {
            kind: ExprKind::Var(name),
            span,
        }
    }

    /// Whether `value` is certainly an owned `string`.
    pub(super) fn is_string_text(&self, value: &Expr) -> bool {
        self.certainly_string(value)
    }

    /// Whether `value` is certainly a borrowed `str`.
    pub(super) fn is_str_text(&self, value: &Expr) -> bool {
        self.certain_text(value) == Some(Text::View)
            || matches!(&value.kind, ExprKind::Call { name, .. }
                if STR_CALLS.contains(&name.as_str()))
    }
}
