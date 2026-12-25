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

use crate::ast::{Expr, ExprKind, LetSyntax, Statement, TraversalIndex, Type};
use crate::vec_ops::CLONE_AT_NAME;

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
        let known = index.as_ref().map(|index| index.name.clone());
        let position = match known.filter(|name| name != "_") {
            Some(name) => name,
            None => {
                let name = self.discard_name();
                *index = Some(TraversalIndex {
                    name: name.clone(),
                    span,
                });
                name
            }
        };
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

/// Every `row.field` in `value`, with the name at its base. A closure
/// parameter, a match arm or an inner loop that binds `row` again hides it.
fn each_row_field(value: &mut Expr, row: &str, visit: &mut dyn FnMut(&mut String, &str)) {
    match &mut value.kind {
        ExprKind::Project { base, field, .. } => {
            if let ExprKind::Var(name) = &mut base.kind {
                if name == row {
                    visit(name, field);
                }
                return;
            }
        }
        ExprKind::Closure { params, .. } if params.iter().any(|param| param.name == row) => return,
        ExprKind::Match {
            scrutinee, arms, ..
        } => {
            each_row_field(scrutinee, row, visit);
            for arm in arms {
                let mut names = Vec::new();
                pattern_names(&arm.pattern, &mut names);
                if names.iter().any(|name| name == row) {
                    continue;
                }
                if let Some(guard) = &mut arm.guard {
                    each_row_field(guard, row, visit);
                }
                each_row_field(&mut arm.value, row, visit);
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
                        each_row_field(values, row, visit);
                        continue;
                    }
                }
                super::inferred::each_statement_child(statement, &mut |child| {
                    each_row_field(child, row, visit)
                });
            }
            each_row_field(tail, row, visit);
            return;
        }
        _ => {}
    }
    each_child(value, &mut |child| each_row_field(child, row, visit));
}
