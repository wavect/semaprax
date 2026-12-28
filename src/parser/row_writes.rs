//! `rows[i].count = value;` and `rows[i].count += value;`
//! (`docs/LIST-SYNTAX-V1.md`).
//!
//! ```text
//! rows own a text     let _if1 = value;
//!                     rows = vec_update_field<Sale>(rows, i, _if1, "count");
//! rows are Copy       let _if1 = vec_get<Point>(points, i) with { x: value };
//!                     points = vec_set<Point>(points, i, _if1);
//! names[i] = value;   names = vec_replace<string>(names, i, value);
//! rows[i] = row;      rows = vec_replace<Sale>(rows, i, row);     rows own data
//! names[i] += "!";    let _if1 = names[i] + "!";
//!                     names = vec_replace<string>(names, i, _if1);
//! ```
//!
//! The updates take the vector first, so a value that reads it is bound
//! before the call; any other value stands in the call itself.

use crate::ast::{BinaryOp, Expr, ExprKind, FieldInitializer, Span, Statement, Type, UnaryOp};
use crate::diagnostic::Diagnostic;
use crate::lexer::TokenKind;
use crate::vec_ops::field_update::NAME as UPDATE_NAME;
use crate::vec_ops::{string_slot, GET_NAME, REPLACE_NAME, SET_NAME};

use super::bit_operators::Compound;
use super::Parser;

/// Whether reading `value` twice is the same as reading it once: names,
/// literals and arithmetic over them.
pub(super) fn repeatable(value: &Expr) -> bool {
    match &value.kind {
        ExprKind::Int(_) | ExprKind::Usize(_) | ExprKind::Var(_) => true,
        ExprKind::Project { base, .. } => repeatable(base),
        ExprKind::Unary {
            op: UnaryOp::Neg,
            value,
        } => repeatable(value),
        ExprKind::Binary { left, right, .. } => repeatable(left) && repeatable(right),
        _ => false,
    }
}

fn call(name: &str, element: &Type, args: Vec<Expr>, span: Span) -> Expr {
    Expr {
        kind: ExprKind::Call {
            name: name.to_owned(),
            type_arguments: vec![element.clone()],
            args,
        },
        span,
    }
}

impl Parser {
    /// Whether the scalar `field` of the rows of a `Vec` of `element` has an
    /// update: `Some(true)` for rows that own a text or bytes.
    fn updates_field(&self, element: &Type, field: &str) -> Option<bool> {
        if matches!(element, Type::Named { name, .. } if self.holds_list(name)) {
            return None;
        }
        if let Some(word) = self.owned_row_field(element, field) {
            return super::casts::scalar_word(word).map(|_| true);
        }
        let Type::Named { name, arguments } = element else {
            return None;
        };
        let known = arguments.is_empty()
            && self
                .record_fields(name)
                .iter()
                .any(|(known, _)| *known == field);
        known.then_some(false)
    }

    /// A statement `rows[index].field = value;` or the same with an operator,
    /// where the fields of the rows are known. Any other statement is left.
    pub(super) fn row_assignment(
        &mut self,
        statements: &mut Vec<Statement>,
    ) -> Result<bool, Diagnostic> {
        let TokenKind::Ident(name) = &self.current().kind else {
            return Ok(false);
        };
        let kind = |at: usize| self.tokens.get(at).map(|token| &token.kind);
        if kind(self.cursor + 1) != Some(&TokenKind::LBracket) {
            return Ok(false);
        }
        let Some(behind) = self.assigned_index(self.cursor + 1) else {
            return Ok(false);
        };
        if !matches!(kind(behind), Some(TokenKind::Dot | TokenKind::LBracket)) {
            let element = self.strings.element(name, self.cursor).cloned();
            let owns = |element: &Type| self.element_owns(element) == Some(true);
            if let Some(element) = element.filter(owns) {
                return self.element_assignment(statements, &element).map(|()| true);
            }
        }
        let Some(element) = self.strings.element(name, self.cursor).cloned() else {
            return Ok(false);
        };
        if self.updated_field(self.cursor + 1, &element).is_none() {
            return Ok(false);
        }
        let (name, name_span) = self.ident("assignable binding name")?;
        self.refuse_traversed(&name, name_span)?;
        self.row_field_change(statements, &name, name_span, &element)
    }

    /// The field that the statement whose `[` is at `open` assigns in a row of
    /// a `Vec` of `element`, and what [`Self::updates_field`] says of it.
    fn updated_field(&self, open: usize, element: &Type) -> Option<(String, bool)> {
        let behind = self.assigned_index(open)?;
        if self.tokens.get(behind)?.kind != TokenKind::Dot {
            return None;
        }
        let TokenKind::Ident(field) = &self.tokens.get(behind + 1)?.kind else {
            return None;
        };
        Some((field.clone(), self.updates_field(element, field)?))
    }

    /// `[index].field = value;` or the same with an operator, at the cursor,
    /// behind the vector `name` of `element`. Any other statement is left.
    pub(super) fn row_field_change(
        &mut self,
        statements: &mut Vec<Statement>,
        name: &str,
        name_span: Span,
        element: &Type,
    ) -> Result<bool, Diagnostic> {
        let Some((field, owned)) = self.updated_field(self.cursor, element) else {
            return Ok(false);
        };
        let (name, element) = (name.to_owned(), element.clone());
        let rows = Expr {
            kind: ExprKind::Var(name.clone()),
            span: name_span,
        };
        let first = self.cursor;
        let (mut index, close) = self.bracket_index()?;
        let index_reads = self.uses(first, &name, false);
        self.bump();
        let (_, field_span) = self.ident("assignment field name")?;
        let compound = self.compound_operator(self.cursor);
        if compound.is_some() {
            self.bump();
            self.bump();
        } else {
            self.expect(&TokenKind::Eq, "`=` in assignment")?;
        }
        let second = self.cursor;
        let mut value = self.expression(0)?;
        let binds = compound.is_some() || !owned || self.uses(second, &name, false);
        let end = self.assignment_end()?;
        // The value runs before the call then, and may change a name.
        let changes = (second..self.cursor).any(|at| self.tokens[at].kind == TokenKind::Eq);
        if index_reads || binds && (changes || !repeatable(&index)) {
            index = self.bind(index, statements);
        }
        if let Some(op) = compound {
            let row = call(
                GET_NAME,
                &element,
                vec![rows.clone(), index.clone()],
                name_span.merge(close),
            );
            let read = self.field_read(row, field.clone(), field_span);
            value = match op {
                Compound::Plain(op) => self.operation(read, op, value),
                Compound::Bit(op) => self.bit_operation(read, op, value)?,
            };
        }
        let span = name_span.merge(end);
        if !owned {
            let base = call(GET_NAME, &element, vec![rows.clone(), index.clone()], span);
            value = Expr {
                span,
                kind: ExprKind::UpdateRecord {
                    base: Box::new(base),
                    fields: vec![FieldInitializer {
                        name: field.clone(),
                        name_span: field_span,
                        value,
                        span: field_span,
                    }],
                },
            };
        }
        if binds {
            value = self.bind(value, statements);
        }
        let (update, mut args) = (
            if owned { UPDATE_NAME } else { SET_NAME },
            vec![rows, index, value],
        );
        if owned {
            args.push(Expr {
                kind: ExprKind::String(field),
                span: field_span,
            });
        }
        statements.push(Statement::Assign {
            value: call(update, &element, args, span),
            name,
            name_span,
            field: None,
            span,
        });
        Ok(true)
    }

    /// `names[index] = value;` and `names[index] += value;` on a `Vec<string>`,
    /// and `rows[index] = value;` where a row owns data. What stood there is
    /// dropped by `vec_replace`.
    fn element_assignment(
        &mut self,
        statements: &mut Vec<Statement>,
        element: &Type,
    ) -> Result<(), Diagnostic> {
        let (name, name_span) = self.ident("assignable binding name")?;
        self.refuse_traversed(&name, name_span)?;
        self.element_change(statements, name, name_span, element)
    }

    /// The same with the cursor at the `[` behind the vector `name`.
    pub(super) fn element_change(
        &mut self,
        statements: &mut Vec<Statement>,
        name: String,
        name_span: Span,
        element: &Type,
    ) -> Result<(), Diagnostic> {
        let text = *element == Type::String;
        let names = Expr {
            kind: ExprKind::Var(name.clone()),
            span: name_span,
        };
        let first = self.cursor;
        let (mut index, close) = self.bracket_index()?;
        let index_reads = self.uses(first, &name, false);
        let compound = self.compound_operator(self.cursor);
        match compound {
            None => {
                self.expect(&TokenKind::Eq, "`=` in assignment")?;
            }
            Some(Compound::Plain(BinaryOp::Add)) if text => {
                self.bump();
                self.bump();
            }
            Some(_) if !text => {
                return Err(self
                    .error_here(
                        "SPX-P106",
                        "a row that owns data has no compound assignment",
                    )
                    .with_help(format!(
                        "assign the row, `{name}[index] = value;`, or one field of a record"
                    )));
            }
            Some(_) => {
                return Err(self
                    .error_here("SPX-P106", "a text has no such compound assignment")
                    .with_help(format!("`{name}[index] += text;` appends to the text")));
            }
        }
        let second = self.cursor;
        let mut value = self.expression(0)?;
        self.empty_list_as(&mut value, Some(element))?;
        let binds = compound.is_some() || self.uses(second, &name, false);
        let end = self.assignment_end()?;
        let changes = (second..self.cursor).any(|at| self.tokens[at].kind == TokenKind::Eq);
        if index_reads || binds && (changes || !repeatable(&index)) {
            index = self.bind(index, statements);
        }
        if compound.is_some() {
            let read = Expr {
                kind: ExprKind::Call {
                    name: string_slot::NAME.to_owned(),
                    type_arguments: Vec::new(),
                    args: vec![names.clone(), index.clone()],
                },
                span: name_span.merge(close),
            };
            value = self.operation(read, BinaryOp::Add, value);
        }
        if text {
            self.own_text(&mut value);
        }
        if binds {
            value = self.bind(value, statements);
        }
        let span = name_span.merge(end);
        statements.push(Statement::Assign {
            value: call(REPLACE_NAME, element, vec![names, index, value], span),
            name,
            name_span,
            field: None,
            span,
        });
        Ok(())
    }

    /// `name.field[index] = value;` where `field_changes` does not know the
    /// record of `name`, or `name` does not own it or may not change.
    pub(super) fn path_index_assignment(&self, name: &str, field: &str) -> Diagnostic {
        self.error_here(
            "SPX-P106",
            "an index assignment does not reach a vector in a field",
        )
        .with_help(format!(
            "it does where `{name}` owns a record of this file and may change: `let mut {name}: R = \
             …;` or a parameter `{name}: own R`. Otherwise keep the vector in a name of its own while \
             it changes: `let mut {field}: Vec<T> = …;`, `{field}[index] = value;`, and build the \
             record that `{name}` holds from it afterwards"
        ))
    }
}
