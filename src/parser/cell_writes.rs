//! `grid[row][column] = x;` and `grid[row][column] += x;` on a `Vec<Vec<S>>`
//! (`docs/NESTED-VEC-V1.md`, writing a cell).
//!
//! ```text
//! let _r = row; let _c = column; let _x = x;
//! let mut _row: Vec<S> = vec_clone_at<Vec<S>>(grid, _r);
//! _row = vec_set<S>(_row, _c, _x);
//! grid = vec_replace<Vec<S>>(grid, _r, _row);
//! ```
//!
//! No operation writes into a row in place, so the row is copied once.

use crate::ast::{Expr, ExprKind, LetSyntax, Span, Statement, Type};
use crate::diagnostic::Diagnostic;
use crate::lexer::TokenKind;
use crate::vec_ops::{ast_copy_vec, nested, CLONE_AT_NAME, REPLACE_NAME, SET_NAME};

use super::bit_operators::Compound;
use super::list_syntax::vec_element;
use super::Parser;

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

fn literal(value: &Expr) -> bool {
    match &value.kind {
        ExprKind::Unary { value, .. } => literal(value),
        kind => matches!(
            kind,
            ExprKind::Int(_)
                | ExprKind::Int32(_)
                | ExprKind::Uint32(_)
                | ExprKind::Uint8(_)
                | ExprKind::Usize(_)
                | ExprKind::Float32(_)
                | ExprKind::Float64(_)
                | ExprKind::Bool(_)
                | ExprKind::Char(_)
        ),
    }
}

impl Parser {
    /// The statements of a write into a cell at the cursor, where there is one.
    pub(super) fn cell_assignment(
        &mut self,
        statements: &mut Vec<Statement>,
    ) -> Result<bool, Diagnostic> {
        let kind = |at: usize| self.tokens.get(at).map(|token| &token.kind);
        let (TokenKind::Ident(name), Some(TokenKind::LBracket)) =
            (&self.current().kind, kind(self.cursor + 1))
        else {
            return Ok(false);
        };
        let Some(close) = self.closing_bracket(self.cursor + 1) else {
            return Ok(false);
        };
        if kind(close + 1) != Some(&TokenKind::LBracket)
            || !self
                .assigned_index(close + 1)
                .is_some_and(|behind| kind(behind) != Some(&TokenKind::Dot))
        {
            return Ok(false);
        }
        let rows = self.strings.element(name, self.cursor).cloned();
        let Some(element) = rows.filter(ast_copy_vec) else {
            return Ok(false);
        };
        let Some(scalar) = vec_element(&element).cloned() else {
            return Ok(false);
        };
        let (name, name_span) = self.ident("assignable binding name")?;
        self.refuse_traversed(&name, name_span)?;
        let (row, _) = self.bracket_index()?;
        let row = self.as_size(row);
        let row = self.held(row, statements);
        let (column, close) = self.bracket_index()?;
        let column = self.as_size(column);
        let column = self.held(column, statements);
        let grid = Expr {
            kind: ExprKind::Var(name.clone()),
            span: name_span,
        };
        let compound = self.compound_operator(self.cursor);
        if compound.is_some() {
            self.bump();
            self.bump();
        } else {
            self.expect(&TokenKind::Eq, "`=` in assignment")?;
        }
        let mut value = self.expression(0)?;
        if scalar == Type::Usize {
            super::inferred::count(&mut value);
        }
        if let Some(op) = compound {
            let place = vec![grid.clone(), row.clone(), column.clone()];
            let read = call(nested::CELL_NAME, &element, place, name_span.merge(close));
            value = match op {
                Compound::Plain(op) => self.operation(read, op, value),
                Compound::Bit(op) => self.bit_operation(read, op, value)?,
            };
        }
        let value = self.held(value, statements);
        let end = self.assignment_end()?;
        let span = name_span.merge(end);
        let changed = Expr {
            kind: ExprKind::Var(self.discard_name()),
            span,
        };
        let ExprKind::Var(copy) = &changed.kind else {
            unreachable!("a name was just made");
        };
        let assign = |name: &str, name_span, value| Statement::Assign {
            name: name.to_owned(),
            name_span,
            field: None,
            value,
            span,
        };
        statements.push(Statement::Let {
            syntax: LetSyntax::Authored,
            name: copy.clone(),
            name_span: span,
            mutable: true,
            declared: Some(element.clone()),
            value: call(
                CLONE_AT_NAME,
                &element,
                vec![grid.clone(), row.clone()],
                span,
            ),
            span,
        });
        let set = call(
            SET_NAME,
            &scalar,
            vec![changed.clone(), column, value],
            span,
        );
        statements.push(assign(copy, span, set));
        let replaced = call(
            REPLACE_NAME,
            &element,
            vec![grid, row, changed.clone()],
            span,
        );
        statements.push(assign(&name, name_span, replaced));
        Ok(true)
    }

    /// `value` itself where it is a literal, or else a name for it.
    fn held(&mut self, value: Expr, statements: &mut Vec<Statement>) -> Expr {
        if literal(&value) {
            return value;
        }
        self.bind(value, statements)
    }
}
