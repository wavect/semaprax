//! An `if` or `match` whose every value is certainly a text
//! (`docs/STRING-PLUS-V1.md`).
//!
//! ```text
//! let c = if a { w } else { "x" };   let c: string = if a { string_from_str(w) } else { "x" };
//! println(if a { s } else { "x" });  println of the copy in each branch
//! ```
//!
//! A view that a branch or an arm yields was refused in both places, so the
//! `let` declares the `string` that the program can only mean. The names of a
//! branch are out of scope here and count as unknown, and no name can hide
//! another one, so a name read here is the one its branch reads.

use crate::ast::{Expr, ExprKind, Type};

use super::Parser;

/// Whether `value` only passes on what its branches, arms or tail yield.
fn passes_on(value: &Expr) -> bool {
    matches!(
        value.kind,
        ExprKind::Block { .. } | ExprKind::If { .. } | ExprKind::Match { .. }
    )
}

impl Parser {
    /// Whether every one of `items` is certainly a text, branches included.
    pub(super) fn are_texts(&self, items: &[Expr]) -> bool {
        items.iter().all(|item| {
            self.is_string_text(item)
                || self.is_str_text(item)
                || self.text_field_view(item).is_some()
                || self.branches_view(item).is_some()
        })
    }

    /// Whether some value of the branching `value` is a view, or `None` where
    /// `value` does not branch or one of its values is not certainly a text.
    fn branches_view(&self, value: &Expr) -> Option<bool> {
        let (mut branches, mut view) = (false, false);
        let mut pending = vec![value];
        while let Some(value) = pending.pop() {
            match &value.kind {
                ExprKind::Block { tail, .. } => pending.push(tail),
                ExprKind::If {
                    then_branch,
                    else_branch,
                    ..
                } => {
                    branches = true;
                    pending.push(then_branch);
                    pending.push(else_branch);
                }
                ExprKind::Match { arms, .. } => {
                    branches = true;
                    pending.extend(arms.iter().map(|arm| &arm.value));
                }
                _ if self.is_str_text(value) => view = true,
                _ if self.is_string_text(value) || self.text_field_view(value).is_some() => {}
                _ => return None,
            }
        }
        branches.then_some(view)
    }

    /// The type of a `let` without one whose value branches over texts of
    /// which at least one is a view.
    pub(super) fn branched_text(&self, value: &Expr) -> Option<Type> {
        (self.in_function_body && self.branches_view(value) == Some(true)).then_some(Type::String)
    }

    /// The branching `value` with a text of its own in every branch. A name
    /// and a field keep their text.
    pub(super) fn printed_branches(&mut self, value: &Expr) -> Option<Expr> {
        let view = self.branches_view(value)?;
        if !view && self.is_string_text(value) {
            return None;
        }
        let mut value = value.clone();
        let mut pending = vec![&mut value];
        while let Some(value) = pending.pop() {
            if !passes_on(value) {
                self.copied_text(value);
                continue;
            }
            match &mut value.kind {
                ExprKind::Block { tail, .. } => pending.push(tail),
                ExprKind::If {
                    then_branch,
                    else_branch,
                    ..
                } => {
                    pending.push(else_branch);
                    pending.push(then_branch);
                }
                ExprKind::Match { arms, .. } => {
                    pending.extend(arms.iter_mut().rev().map(|arm| &mut arm.value));
                }
                _ => {}
            }
        }
        Some(value)
    }

    pub(super) fn copied_text(&mut self, value: &mut Expr) {
        if let Some(view) = self.text_field_view(value) {
            *value = view;
        } else if matches!(value.kind, ExprKind::Var(_)) && self.is_string_text(value) {
            *value = Expr {
                span: value.span,
                kind: ExprKind::Call {
                    name: "string_as_str".to_owned(),
                    type_arguments: Vec::new(),
                    args: vec![value.clone()],
                },
            };
        }
        self.own_text(value);
    }
}
