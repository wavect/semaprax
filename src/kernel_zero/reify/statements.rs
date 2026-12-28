//! The forms that `proofs/kernel-stack/print` adds to Kernel-0 for the Wasm
//! proofs: assignments, loops, early exits, prints and recursion.
//!
//! What is admitted here is a guess, as every claim of a receipt. The verifier
//! reads the graph and decides again.
use crate::command_io_ops::{STDERR_WRITE_EFFECT, STDOUT_WRITE_EFFECT};
use crate::hir::lexical_exit::LoopLatchKind;
use crate::hir::{ResolvedExpr, ResolvedExprKind, ResolvedFunction, ResolvedStatement};
use crate::string_ops::StringOp;

use super::{Admission, Refusal, MAX_DEPTH, MAX_NODES};

pub(super) fn effects(function: &ResolvedFunction) -> bool {
    let known = [STDOUT_WRITE_EFFECT, STDERR_WRITE_EFFECT];
    function.effects.iter().all(|it| known.contains(&&**it))
}

impl Admission<'_> {
    /// A body or an arm: statements and how they end.
    pub(super) fn body(&mut self, expr: &ResolvedExpr, depth: usize) -> Result<(), Refusal> {
        if depth >= MAX_DEPTH || self.nodes >= MAX_NODES {
            return Err(Refusal::Capacity);
        }
        self.nodes += 1;
        match &expr.kind {
            ResolvedExprKind::Block { statements, tail } => {
                for statement in statements {
                    self.statement(statement, depth + 1)?;
                }
                self.body(tail, depth + 1)
            }
            ResolvedExprKind::If {
                condition,
                then_branch,
                else_branch,
            } => {
                self.expression(condition, depth + 1)?;
                self.body(then_branch, depth + 1)?;
                self.body(else_branch, depth + 1)
            }
            ResolvedExprKind::LexicalExit { value, .. } => match value {
                Some(value) => self.expression(value, depth + 1),
                None => Ok(()),
            },
            _ => self.expression(expr, depth),
        }
    }

    fn statement(&mut self, statement: &ResolvedStatement, depth: usize) -> Result<(), Refusal> {
        match statement {
            ResolvedStatement::Let { binding, value, .. } => {
                if let Some((_, text)) = crate::wasm::print_calls::printed(value) {
                    return self.text(&text, depth);
                }
                // The compiler names what an `if` without a value gives.
                let hidden = binding.name.starts_with("_if");
                if hidden && matches!(value.kind, ResolvedExprKind::If { .. }) {
                    self.body(value, depth)
                } else {
                    self.expression(value, depth)
                }
            }
            ResolvedStatement::Assign {
                field: None, value, ..
            } => self.expression(value, depth),
            ResolvedStatement::While {
                condition, body, ..
            }
            | ResolvedStatement::LexicalWhile {
                condition,
                body,
                latch: LoopLatchKind::Condition,
                ..
            } => {
                self.expression(condition, depth)?;
                self.body(body, depth)
            }
            _ => Err(Refusal::UnsupportedControlFlow),
        }
    }

    /// The text of a print: ASCII literals and `i64` values.
    fn text(&mut self, text: &ResolvedExpr, depth: usize) -> Result<(), Refusal> {
        if depth >= MAX_DEPTH {
            return Err(Refusal::Capacity);
        }
        match &text.kind {
            ResolvedExprKind::String(literal) if literal.is_ascii() => Ok(()),
            ResolvedExprKind::LiteralFormat { template, args } if template.is_ascii() => args
                .iter()
                .try_for_each(|value| self.expression(value, depth + 1)),
            ResolvedExprKind::Call { callee, args, .. } => {
                match crate::string_ops::by_id(callee.as_str()) {
                    Some(StringOp::Concat) => {
                        args.iter().try_for_each(|arg| self.text(arg, depth + 1))
                    }
                    Some(StringOp::FromI64) => args
                        .iter()
                        .try_for_each(|value| self.expression(value, depth + 1)),
                    _ => Err(Refusal::UnsupportedControlFlow),
                }
            }
            _ => Err(Refusal::UnsupportedControlFlow),
        }
    }
}
