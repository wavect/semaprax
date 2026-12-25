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
//! `str` function gives the same result. `check --lint` reports a copy of one
//! text that a loop repeats in every pass.

use crate::ast::{BinaryOp, Expr, ExprKind, Span, Statement, Type};
use crate::lexer::TokenKind;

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

/// Whether `value` is a view that a copy can read directly.
fn named_view(value: &Expr) -> bool {
    match &value.kind {
        ExprKind::Var(_) | ExprKind::Project { .. } => true,
        ExprKind::Call { name, args, .. } => match name.as_str() {
            "vec_str_at" | "vec_field" => true,
            "string_as_str" => matches!(
                args.as_slice(),
                [Expr {
                    kind: ExprKind::Var(_),
                    ..
                }]
            ),
            _ => false,
        },
        _ => false,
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
        if named_view(&value) {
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
    ) -> Option<Expr> {
        if !name.starts_with("string_") || !args.iter().any(|value| self.is_str_text(value)) {
            return None;
        }
        if let Some((_, same)) = SAME.iter().find(|(owned, _)| owned == name) {
            (*same).clone_into(name);
            return None;
        }
        let test = match name.as_str() {
            "string_contains" => Some("contains"),
            "string_starts_with" => Some("starts_with"),
            _ => None,
        };
        if let (Some(test), [text, other]) = (test, &*args) {
            let owned = !self.is_str_text(text);
            if let Some(tested) = self.text_test(test, text, owned, other, span) {
                return Some(tested);
            }
        }
        if !self.in_function_body || test.is_none() && !COPYING.contains(&name.as_str()) {
            return None;
        }
        for value in args.iter_mut() {
            self.own_text(value);
        }
        None
    }

    /// `text += text.to_string();`: joining consumes `text`, so operands up to
    /// the last one that reads it are bound first, still left to right.
    pub(super) fn bind_own_reads(
        &mut self,
        statement: &mut Statement,
        statements: &mut Vec<Statement>,
    ) {
        self.bind_lent(statement, statements);
        let Statement::Assign {
            name,
            field: None,
            value,
            ..
        } = statement
        else {
            return;
        };
        // The operands after `text`, the last one first.
        let mut operands = Vec::new();
        let mut joined = value;
        while matches!(&joined.kind, ExprKind::Call { name: call, args, .. }
            if call == CONCAT && args.len() == 2)
        {
            let ExprKind::Call { args, .. } = &mut joined.kind else {
                return;
            };
            let (left, right) = args.split_at_mut(1);
            operands.push(&mut right[0]);
            joined = &mut left[0];
        }
        if !matches!(&joined.kind, ExprKind::Var(first) if first == name) {
            return;
        }
        // An operand that assigns `text` already runs after the join took it.
        if operands.iter().any(|operand| assigns(operand, name)) {
            return;
        }
        let Some(last) = operands.iter().position(|operand| reads(operand, name)) else {
            return;
        };
        for operand in operands.into_iter().skip(last).rev() {
            if !matches!(operand.kind, ExprKind::String(_)) {
                let value = std::mem::replace(&mut operand.kind, ExprKind::Bool(false));
                *operand = self.bind(
                    Expr {
                        kind: value,
                        span: operand.span,
                    },
                    statements,
                );
            }
        }
    }

    /// `text = string_replace(text, a, b);`: a function of this file that
    /// takes `text` as `borrow str` holds the loan until its result exists,
    /// and replacing `text` in the same statement would release the lent
    /// text. The value is bound first: `let fresh = …; text = fresh;`. A call
    /// that takes the `string` itself is left alone: there the one statement
    /// is the form that verifies. A vector that its function takes as `borrow
    /// Vec<T>` is replaced the same way: `grid = step(grid);`.
    fn bind_lent(&mut self, statement: &mut Statement, statements: &mut Vec<Statement>) {
        let Statement::Assign {
            name,
            field: None,
            value,
            ..
        } = statement
        else {
            return;
        };
        let lent_type = match self.strings.declared(name, self.cursor) {
            Some(Type::String) => "str",
            // An update takes the vector itself, as `v = vec_push(v, x);` does.
            Some(ty) if super::list_syntax::vec_element(ty).is_some() => match &value.kind {
                ExprKind::Call {
                    name: callee, args, ..
                } if crate::vec_ops::by_name(callee).is_some()
                    && matches!(args.first(), Some(Expr { kind: ExprKind::Var(word), .. })
                        if word == name) =>
                {
                    return
                }
                _ => "Vec",
            },
            _ => return,
        };
        let mut lent = false;
        value.visit_all_nodes(&mut |node| {
            if let ExprKind::Call {
                name: callee, args, ..
            } = &node.kind
            {
                for (position, arg) in args.iter().enumerate() {
                    lent |= matches!(&arg.kind, ExprKind::Var(word) if word == name)
                        && self.lends(callee, position, lent_type);
                }
            }
        });
        if !lent {
            return;
        }
        let kind = std::mem::replace(&mut value.kind, ExprKind::Bool(false));
        *value = self.bind(
            Expr {
                kind,
                span: value.span,
            },
            statements,
        );
    }

    /// Whether the one function `callee` of this file declares its parameter
    /// at `position` as `borrow` of a type that starts with `lent`.
    fn lends(&self, callee: &str, position: usize, lent: &str) -> bool {
        let Some(open) = self.strings.declaration(callee) else {
            return false;
        };
        let word = |index: usize, text: &str| {
            matches!(self.tokens.get(index).map(|token| &token.kind),
                Some(TokenKind::Ident(found)) if found == text)
        };
        let (mut depth, mut angles, mut at) = (0usize, 0usize, 0usize);
        for (index, token) in self.tokens.iter().enumerate().skip(open) {
            match token.kind {
                TokenKind::LParen => depth += 1,
                TokenKind::RParen if depth <= 1 => return false,
                TokenKind::RParen => depth -= 1,
                TokenKind::Lt => angles += 1,
                TokenKind::Gt => angles = angles.saturating_sub(1),
                TokenKind::Comma if depth == 1 && angles == 0 => at += 1,
                TokenKind::Colon if depth == 1 && angles == 0 && at == position => {
                    return word(index + 1, "borrow") && word(index + 2, lent);
                }
                TokenKind::LBrace | TokenKind::Eof => return false,
                _ => {}
            }
            if depth == 0 {
                return false;
            }
        }
        false
    }

    /// Replace a view by its copy; any other value stays.
    pub(super) fn own_text(&mut self, value: &mut Expr) {
        let kind = std::mem::replace(&mut value.kind, ExprKind::Bool(false));
        *value = self.owned_text(Expr {
            kind,
            span: value.span,
        });
    }
}

/// Whether `value` reads `name` without being it, which would move the text.
fn reads(value: &Expr, name: &str) -> bool {
    let is_name = |node: &Expr| matches!(&node.kind, ExprKind::Var(word) if word == name);
    let mut found = false;
    value.visit_all_nodes(&mut |node| found |= is_name(node));
    found && !is_name(value)
}

fn assigns(value: &Expr, name: &str) -> bool {
    let mut found = false;
    value.visit_all_nodes(&mut |node| {
        if let ExprKind::Block { statements, .. } = &node.kind {
            found |= statements.iter().any(
                |statement| matches!(statement, Statement::Assign { name: word, .. } if word == name),
            );
        }
    });
    found
}
