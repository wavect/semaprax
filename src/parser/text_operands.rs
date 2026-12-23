//! A `str` view where a text operation takes a `string`: parse-level spelling
//! of the copy or of the `str` function (`docs/STRING-PLUS-V1.md`).
//!
//! ```text
//! name + "!"                 string_concat(string_from_str(name), "!")
//! string_slice(name, 0, 1)   string_slice(string_from_str(name), 0, 1)
//! string_len(name)           str_len_bytes(name)
//! name == "ann"              name == str"ann"
//! ```
//!
//! The view is copied only where the operation needs an owned value and no
//! `str` function gives the same result. Copying one text again in every pass
//! of a loop is refused, because its cost would not show in the source.

use crate::ast::{BinaryOp, Expr, ExprKind, Span, Statement, Type};
use crate::diagnostic::Diagnostic;

use super::{string_plus::CONCAT, Parser};

/// Operations over owned texts without an equal `str` function.
const COPYING: [&str; 7] = [
    CONCAT,
    "string_compare",
    "string_find",
    "string_len_chars",
    "string_slice",
    "string_to_i64",
    "string_trim",
];

/// Operations whose `str` function returns the same value.
const SAME: [(&str, &str); 2] = [
    ("string_len", "str_len_bytes"),
    ("string_is_empty", "str_is_empty"),
];

/// Host operations that return a `str` which no name of the program owns. A
/// borrowed argument must be read through a name.
const HOST_VIEWS: [&str; 3] = ["arg_utf8", "env_name_utf8", "env_value_utf8"];

/// The bytes of a `str`, as a view of the same storage.
const BYTES: &str = "str_as_bytes";

fn call(name: &str, argument: Expr) -> Expr {
    Expr {
        span: argument.span,
        kind: ExprKind::Call {
            name: name.to_owned(),
            type_arguments: Vec::new(),
            args: vec![argument],
        },
    }
}

/// The view that the parser copied: unlike a written call, the copy has the span
/// of its operand.
fn copied(value: &Expr) -> Option<&Expr> {
    match &value.kind {
        ExprKind::Call { name, args, .. } if name == "string_from_str" => args
            .first()
            .filter(|view| view.span == value.span && args.len() == 1),
        _ => None,
    }
}

/// The name a view was written as, and whether that name owns its text.
fn viewed(value: &Expr) -> Option<(&str, bool)> {
    match &value.kind {
        ExprKind::Var(name) => Some((name, false)),
        ExprKind::Call { name, args, .. } if name == "string_as_str" => match args.as_slice() {
            [Expr {
                kind: ExprKind::Var(owner),
                ..
            }] => Some((owner, true)),
            _ => None,
        },
        _ => None,
    }
}

fn is_host_view(value: &Expr) -> bool {
    matches!(&value.kind, ExprKind::Call { name, .. } if HOST_VIEWS.contains(&name.as_str()))
}

/// Whether evaluating `value` later cannot be observed.
fn cannot_fail(value: &Expr) -> bool {
    match &value.kind {
        ExprKind::Var(_)
        | ExprKind::Int(_)
        | ExprKind::Usize(_)
        | ExprKind::Bool(_)
        | ExprKind::Char(_)
        | ExprKind::String(_)
        | ExprKind::BorrowedUtf8Literal(_) => true,
        ExprKind::Call { name, args, .. } => {
            name == "string_as_str" && args.iter().all(cannot_fail)
        }
        _ => false,
    }
}

impl Parser {
    /// `f(arg_utf8(i))` as `{ let view = arg_utf8(i); f(view) }`. Naming a view
    /// moves it before the operands in front of it, so every one of those must
    /// be free of effects and failure. Otherwise the call keeps its refusal,
    /// which names the `let`.
    pub(super) fn name_views(&mut self, mut value: Expr) -> Expr {
        let mut statements = Vec::new();
        if self.in_function_body {
            let operands = match &mut value.kind {
                // Its result borrows the view, so the call around it needs the
                // name to outlive this one.
                ExprKind::Call { name, .. } if name == BYTES => return value,
                ExprKind::Call { args, .. } => (None, args),
                ExprKind::MethodCall { receiver, args, .. } => (Some(receiver.as_mut()), args),
                _ => return value,
            };
            for operand in operands.0.into_iter().chain(operands.1) {
                let operand = match &mut operand.kind {
                    ExprKind::Call { name, args, .. } if name == BYTES && args.len() == 1 => {
                        &mut args[0]
                    }
                    _ => operand,
                };
                if is_host_view(operand) {
                    *operand = self.bind(operand.clone(), &mut statements);
                } else if !cannot_fail(operand) {
                    break;
                }
            }
        }
        if statements.is_empty() {
            return value;
        }
        let span = value.span;
        Expr {
            kind: ExprKind::Block {
                statements,
                tail: Box::new(value),
            },
            span,
        }
    }

    /// `value` as an owned `string`: a view is copied, any other value stays.
    pub(super) fn owned_text(&mut self, value: Expr) -> Expr {
        if !self.is_str_text(&value) {
            return value;
        }
        let span = value.span;
        if let ExprKind::BorrowedUtf8Literal(text) = value.kind {
            return Expr {
                kind: ExprKind::String(text),
                span,
            };
        }
        let direct = viewed(&value).is_some()
            || matches!(&value.kind, ExprKind::Call { name, .. } if name == "vec_str_at");
        if direct {
            return call("string_from_str", value);
        }
        // Any other computed view needs a name to be read through.
        let mut statements = Vec::new();
        let view = self.bind(value, &mut statements);
        Expr {
            kind: ExprKind::Block {
                statements,
                tail: Box::new(call("string_from_str", view)),
            },
            span,
        }
    }

    /// Whether `left + right` joins texts.
    pub(super) fn joins(&self, left: &Expr, right: &Expr) -> bool {
        self.in_function_body
            && [left, right]
                .iter()
                .any(|side| self.certainly_string(side) || self.is_str_text(side))
    }

    /// `view == text` over two views: a literal or a named `string` beside a
    /// view is read as a view. Nothing is copied.
    pub(super) fn compared(&self, left: Expr, op: BinaryOp, right: Expr) -> (Expr, Expr) {
        if !matches!(op, BinaryOp::Eq | BinaryOp::Ne) {
            return (left, right);
        }
        match (self.is_str_text(&left), self.is_str_text(&right)) {
            (true, false) => (left, self.lent_text(right)),
            (false, true) => (self.lent_text(left), right),
            _ => (left, right),
        }
    }

    fn lent_text(&self, value: Expr) -> Expr {
        let span = value.span;
        match value.kind {
            ExprKind::String(text) => Expr {
                kind: ExprKind::BorrowedUtf8Literal(text),
                span,
            },
            ExprKind::Var(_) if self.certainly_string(&value) => call("string_as_str", value),
            _ => value,
        }
    }

    /// A `string_*` call that received a `str` view. `None` keeps the call,
    /// whose name and operands may have changed.
    pub(super) fn text_operands(
        &mut self,
        name: &mut String,
        args: &mut [Expr],
        span: Span,
    ) -> Result<Option<Expr>, Diagnostic> {
        if !name.starts_with("string_") || !args.iter().any(|value| self.is_str_text(value)) {
            return Ok(None);
        }
        if let Some((_, same)) = SAME.iter().find(|(owned, _)| owned == name) {
            (*same).clone_into(name);
            return Ok(None);
        }
        let test = match name.as_str() {
            "string_contains" => Some("contains"),
            "string_starts_with" => Some("starts_with"),
            _ => None,
        };
        if let (Some(test), [text, other]) = (test, &*args) {
            let owned = !self.is_str_text(text);
            if let Some(tested) = self.text_test(test, text, owned, other, span) {
                return Ok(Some(tested));
            }
        }
        if !self.in_function_body || test.is_none() && !COPYING.contains(&name.as_str()) {
            return Ok(None);
        }
        // A joined piece is part of the result, and a needle is short. Every
        // other first operand is read again in full.
        if name != CONCAT {
            self.refuse_repeated_copy(name, &args[0])?;
        }
        for value in args.iter_mut() {
            self.own_text(value);
        }
        if name == CONCAT {
            return Ok(None);
        }
        Ok(self.lend_copies(name, &[], args, span))
    }

    /// Replace a view by its copy; any other value stays.
    pub(super) fn own_text(&mut self, value: &mut Expr) {
        let kind = std::mem::replace(&mut value.kind, ExprKind::Bool(false));
        *value = self.owned_text(Expr {
            kind,
            span: value.span,
        });
    }

    /// The call `name(args)` with its copies bound first, or `None` where none
    /// needs a name.
    pub(super) fn lend_copies(
        &mut self,
        name: &str,
        type_arguments: &[Type],
        args: &mut [Expr],
        span: Span,
    ) -> Option<Expr> {
        let mut statements = Vec::new();
        self.bind_copies(args, &mut statements);
        (!statements.is_empty()).then(|| Expr {
            kind: ExprKind::Block {
                statements,
                tail: Box::new(Expr {
                    kind: ExprKind::Call {
                        name: name.to_owned(),
                        type_arguments: type_arguments.to_vec(),
                        args: args.to_vec(),
                    },
                    span,
                }),
            },
            span,
        })
    }

    /// Name the copies among operands that a call only borrows. A loop pass
    /// that ends early must release them, and `continue` and `break` release
    /// names, not unnamed operands. A copy moves only before operands that
    /// cannot fail or act, or when it cannot fail itself.
    pub(super) fn bind_copies(&mut self, operands: &mut [Expr], statements: &mut Vec<Statement>) {
        if self.strings.loop_start.is_none() {
            return;
        }
        let mut inert = true;
        for value in operands {
            if copied(value).is_some_and(|view| inert || viewed(view).is_some()) {
                *value = self.bind(value.clone(), statements);
            } else {
                inert &= matches!(
                    value.kind,
                    ExprKind::Var(_) | ExprKind::Int(_) | ExprKind::Bool(_) | ExprKind::String(_)
                );
            }
        }
    }

    fn refuse_repeated_copy(&self, operation: &str, text: &Expr) -> Result<(), Diagnostic> {
        let Some((name, owner)) = viewed(text).filter(|_| self.is_str_text(text)) else {
            return Ok(());
        };
        if !self.strings.outlives_pass(name, self.cursor) {
            return Ok(());
        }
        let fix = if owner {
            format!("pass the `string` itself: `{operation}({name}, …)`")
        } else {
            format!(
                "copy it once before the loop, `let text = string_from_str({name});`, and use \
                 `text` in the loop"
            )
        };
        Err(Diagnostic::error(
            "SPX-T205",
            format!("`{operation}` would copy all of `{name}` in every pass of the loop"),
            text.span,
        )
        .at_path(&self.path)
        .with_help(fix))
    }
}
