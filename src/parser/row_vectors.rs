//! The vector that a row of a loop owns (`docs/LIST-SYNTAX-V1.md`, a vector in
//! a row).
//!
//! ```text
//! for row in rows {                for borrow row at i in rows {
//!     total += sum(row.hours);         let copy: Day = vec_clone_at<Day>(rows, i);
//! }                                    total += sum(copy.hours);
//!                                  }
//! ```
//!
//! A row lends its scalars, texts and bytes, and no vector. A body that names
//! one works on a copy of the row, which the iteration owns: one copy, however
//! often the body reads it. Every other field is still read in place. `fmt`
//! prints the copy.
//!
//! `out.push(row);` in a loop that says no `borrow` pushes a copy too:
//! `vec_clone_at<Day>(rows, i)`, or `vec_get<Point>(rows, i)` for a row of
//! scalars. Any other use of the whole row keeps its refusal.

use crate::ast::{Expr, ExprKind, LetSyntax, Span, Statement, TraversalIndex, Type};
use crate::vec_ops::{CLONE_AT_NAME, GET_NAME, PUSH_NAME, REPLACE_NAME};

use super::inferred::each_child;
use super::text_operands::pattern_names;
use super::Parser;

impl Parser {
    /// `statement`, with the copy when it is a loop that lends rows of a known
    /// record and its body names a vector of one.
    pub(super) fn with_row_vectors(&mut self, mut statement: Statement) -> Statement {
        let Statement::ForBorrow {
            item,
            item_span,
            index,
            values,
            body,
            ..
        } = &mut statement
        else {
            return statement;
        };
        let ExprKind::Var(rows) = &values.kind else {
            return statement;
        };
        let element = match self.strings.element(rows, self.cursor) {
            Some(element @ Type::Named { arguments, .. }) if arguments.is_empty() => {
                element.clone()
            }
            _ => return statement,
        };
        let Type::Named { name: record, .. } = &element else {
            return statement;
        };
        if !self.holds_list(record) || self.introduces(CLONE_AT_NAME) {
            return statement;
        }
        let mut found = Vec::new();
        self.row_vectors(body, item, record, &mut found);
        if found.is_empty() {
            return statement;
        }
        let copy = self.discard_name();
        rename_rows(body, item, &found, &copy);
        let span = *item_span;
        let position = self.row_position(index, span);
        let var = |name: String| Expr {
            kind: ExprKind::Var(name),
            span,
        };
        let value = Expr {
            kind: ExprKind::Call {
                name: CLONE_AT_NAME.to_owned(),
                type_arguments: vec![element.clone()],
                args: vec![var(rows.clone()), var(position)],
            },
            span,
        };
        if let ExprKind::Block { statements, .. } = &mut body.kind {
            statements.insert(
                0,
                Statement::Let {
                    syntax: LetSyntax::Authored,
                    name: copy,
                    name_span: span,
                    mutable: false,
                    declared: Some(element),
                    value,
                    span,
                },
            );
        }
        statement
    }

    /// The name of the position of a row, a new one where the loop has none.
    fn row_position(&mut self, index: &mut Option<TraversalIndex>, span: Span) -> String {
        let known = index.as_ref().map(|index| index.name.clone());
        known.filter(|name| name != "_").unwrap_or_else(|| {
            let name = self.discard_name();
            *index = Some(TraversalIndex {
                name: name.clone(),
                span,
            });
            name
        })
    }

    /// The operation that copies one row of `element` out of its vector.
    fn row_copy(&self, element: &Type) -> Option<&'static str> {
        let Type::Named { name, arguments } = element else {
            return None;
        };
        if !arguments.is_empty() {
            return None;
        }
        let fields = self.record_fields(name);
        let owns = self.holds_list(name)
            || fields
                .iter()
                .any(|(_, ty)| matches!(*ty, "string" | "Bytes"));
        let plain = !fields.is_empty()
            && fields
                .iter()
                .all(|(_, ty)| super::casts::scalar_word(ty).is_some());
        let operation = match (owns, plain) {
            (true, _) => CLONE_AT_NAME,
            (false, true) => GET_NAME,
            (false, false) => return None,
        };
        (!self.introduces(operation)).then_some(operation)
    }

    /// `statement`, a loop written without `borrow`, with a copy of the row
    /// wherever its body puts the whole row into a vector.
    pub(super) fn with_row_copies(&mut self, mut statement: Statement) -> Statement {
        let Statement::ForBorrow {
            item,
            item_span,
            index,
            values,
            body,
            ..
        } = &mut statement
        else {
            return statement;
        };
        let ExprKind::Var(rows) = &values.kind else {
            return statement;
        };
        let Some(element) = self.strings.element(rows, self.cursor).cloned() else {
            return statement;
        };
        let Some(operation) = self.row_copy(&element) else {
            return statement;
        };
        let mut stored = false;
        each_stored_row(body, item, &mut |_| stored = true);
        if !stored {
            return statement;
        }
        let position = self.row_position(index, *item_span);
        each_stored_row(body, item, &mut |row| {
            let span = row.span;
            let var = |name: &str| Expr {
                kind: ExprKind::Var(name.to_owned()),
                span,
            };
            row.kind = ExprKind::Call {
                name: operation.to_owned(),
                type_arguments: vec![element.clone()],
                args: vec![var(rows), var(&position)],
            };
        });
        statement
    }

    /// The fields of `record` that are vectors and that `value` names as
    /// `row.field`.
    fn row_vectors(&mut self, value: &mut Expr, row: &str, record: &str, found: &mut Vec<String>) {
        each_row_field(value, row, &mut |_, field| {
            if !found.iter().any(|known| known == field)
                && self.plain_list_field(record, field).is_some()
            {
                found.push(field.to_owned());
            }
        });
    }
}

/// `row.field` becomes `copy.field` for each of `fields`.
fn rename_rows(value: &mut Expr, row: &str, fields: &[String], copy: &str) {
    each_row_field(value, row, &mut |name, field| {
        if fields.iter().any(|known| known == field) {
            copy.clone_into(name);
        }
    });
}

/// Every `row.field` in `value`, with the name at its base.
fn each_row_field(value: &mut Expr, row: &str, visit: &mut dyn FnMut(&mut String, &str)) {
    each_in_scope(value, row, &mut |node| {
        let ExprKind::Project { base, field, .. } = &mut node.kind else {
            return false;
        };
        let ExprKind::Var(name) = &mut base.kind else {
            return false;
        };
        if name == row {
            visit(name, field);
        }
        true
    });
}

/// Every whole `row` that `value` pushes on a vector or writes into one.
fn each_stored_row(value: &mut Expr, row: &str, visit: &mut dyn FnMut(&mut Expr)) {
    each_in_scope(value, row, &mut |node| {
        if let ExprKind::Call { name, args, .. } = &mut node.kind {
            if name == PUSH_NAME || name == REPLACE_NAME {
                if let Some(stored) = args.last_mut() {
                    if matches!(&stored.kind, ExprKind::Var(name) if name == row) {
                        visit(stored);
                    }
                }
            }
        }
        false
    });
}

/// Every node of `value` where `row` is the row of the loop, until `visit` says
/// that it is done with one. A closure parameter, a match arm or an inner loop
/// that binds `row` again hides it.
fn each_in_scope(value: &mut Expr, row: &str, visit: &mut dyn FnMut(&mut Expr) -> bool) {
    if visit(value) {
        return;
    }
    match &mut value.kind {
        ExprKind::Closure { params, .. } if params.iter().any(|param| param.name == row) => return,
        ExprKind::Match {
            scrutinee, arms, ..
        } => {
            each_in_scope(scrutinee, row, visit);
            for arm in arms {
                let mut names = Vec::new();
                pattern_names(&arm.pattern, &mut names);
                if names.iter().any(|name| name == row) {
                    continue;
                }
                if let Some(guard) = &mut arm.guard {
                    each_in_scope(guard, row, visit);
                }
                each_in_scope(&mut arm.value, row, visit);
            }
            return;
        }
        ExprKind::Block { statements, tail } => {
            for statement in statements {
                if let Statement::For { item, values, .. }
                | Statement::ForOwn { item, values, .. }
                | Statement::ForBorrow { item, values, .. } = statement
                {
                    if item == row {
                        each_in_scope(values, row, visit);
                        continue;
                    }
                }
                super::inferred::each_statement_child(statement, &mut |child| {
                    each_in_scope(child, row, visit)
                });
            }
            each_in_scope(tail, row, visit);
            return;
        }
        _ => {}
    }
    each_child(value, &mut |child| each_in_scope(child, row, visit));
}
