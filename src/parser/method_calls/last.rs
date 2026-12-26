//! `v.last()`, `v.pop();` and `let x = v.pop();` (`docs/VEC-POP-V1.md`).
//!
//! ```text
//! v.last()             vec_get<T>(v, vec_len<T>(v) - 1usize)
//! v.first()            vec_get<T>(v, 0usize)
//! v.pop();             v = vec_pop<T>(v);
//! let x = v.pop();     let x = vec_get<T>(v, vec_len<T>(v) - 1usize);
//!                      v = vec_pop<T>(v);
//! ```
//!
//! `x = v.pop();` is the same with an assignment, and `taken` has `v.pop()`
//! where any other value stands. A popped text, or a row that
//! owns one, is a copy (`vec_clone_at<T>`), since no operation gives back a
//! vector and an owned element together. `names.last()` is a view, as
//! `names[i]` is.

use crate::ast::{BinaryOp, Expr, ExprKind, Span, Statement, Type};
use crate::vec_ops::{pop, string_slot, CLONE_AT_NAME, GET_NAME, LEN_NAME};

use super::super::casts::is_scalar;
use super::super::{lazy_run, Parser};
use super::call;

impl Parser {
    /// Whether an element of this type owns something, where the source says so.
    pub(in crate::parser) fn element_owns(&self, element: &Type) -> Option<bool> {
        match element {
            Type::String => Some(true),
            Type::Bytes => None,
            Type::Named { name, arguments } if arguments.is_empty() => {
                let (field, _) = self.record_fields(name).first().copied()?;
                Some(self.owned_row_field(element, field).is_some())
            }
            element if crate::vec_ops::ast_copy_vec(element) => Some(true),
            element => is_scalar(element).then_some(false),
        }
    }

    /// The last element of the vector `list`: a copy that the caller owns, or
    /// for `names.last()` the view of a text.
    pub(super) fn last_element(
        &self,
        list: &Expr,
        element: &Type,
        taken: bool,
        span: Span,
    ) -> Option<Expr> {
        let length = call(LEN_NAME, vec![element.clone()], vec![list.clone()], span);
        let one = Expr {
            kind: ExprKind::Usize(1),
            span,
        };
        let index = lazy_run::pair(length, BinaryOp::Sub, one);
        self.element_at(list, element, index, taken, span)
    }

    /// The element of `list` at `index`, a copy or for a text that is not
    /// `taken` a view.
    pub(in crate::parser) fn element_at(
        &self,
        list: &Expr,
        element: &Type,
        index: Expr,
        taken: bool,
        span: Span,
    ) -> Option<Expr> {
        let owns = !self.case_element(element) && self.element_owns(element)?;
        let types = vec![element.clone()];
        let args = vec![list.clone(), index];
        match (owns, taken) {
            (false, _) => Some(call(GET_NAME, types, args, span)),
            (true, true) => Some(call(CLONE_AT_NAME, types, args, span)),
            (true, false) if *element == Type::String => {
                Some(call(string_slot::NAME, Vec::new(), args, span))
            }
            (true, false) => None,
        }
    }

    /// Whether `element` is a variant of this file that a vector stores in a
    /// row of words, or an `Option` of a scalar (#3055): a Copy element, which
    /// is read as a scalar is.
    pub(in crate::parser) fn case_element(&self, element: &Type) -> bool {
        match element {
            Type::Named { name, arguments } if arguments.is_empty() => {
                self.declares_variant(name) && self.reserve_of(element).is_some()
            }
            Type::Named { name, arguments } => {
                name == "Option" && matches!(arguments.as_slice(), [scalar] if is_scalar(scalar))
            }
            _ => false,
        }
    }

    /// `list.last()` on a named vector.
    pub(super) fn last_method(&mut self, receiver: &Expr, span: Span) -> Option<Expr> {
        let element = self.list_element(receiver)?;
        self.last_element(receiver, &element, false, span)
    }

    /// `list.first()` on a named vector: the element at zero, as `list[0]` is,
    /// so an empty vector fails.
    pub(super) fn first_method(&mut self, receiver: &Expr, span: Span) -> Option<Expr> {
        let element = self.list_element(receiver)?;
        let zero = Expr {
            kind: ExprKind::Usize(0),
            span,
        };
        self.element_at(receiver, &element, zero, false, span)
    }

    /// For `let x = v.pop();` and `x = v.pop();`: puts the read of the last
    /// element into `statement` and gives the statement that follows it.
    pub(in crate::parser) fn popped(&mut self, statement: &mut Statement) -> Option<Statement> {
        let (Statement::Let { name, value, .. }
        | Statement::Assign {
            name,
            value,
            field: None,
            ..
        }) = statement
        else {
            return None;
        };
        // `v.pop().unwrap()`, whose two statements need no block here.
        if super::taken::taken(value)
            .is_some_and(|(list, _)| !matches!(&list.kind, ExprKind::Var(list) if list == name))
        {
            // The name of the block goes back: it has no statement here.
            self.release_taken(value);
            if let ExprKind::Block { statements, .. } = &mut value.kind {
                let shortened = statements.pop();
                if let Some(Statement::Let { value: last, .. }) = statements.pop() {
                    *value = last;
                }
                return shortened;
            }
        }
        let ExprKind::MethodCall {
            receiver,
            method,
            type_arguments,
            args,
            ..
        } = &value.kind
        else {
            return None;
        };
        let ExprKind::Var(list) = &receiver.kind else {
            return None;
        };
        if method != "pop" || !type_arguments.is_empty() || !args.is_empty() || list == name {
            return None;
        }
        let element = self.list_element(receiver)?;
        let last = self.last_element(receiver, &element, true, value.span)?;
        let shortened = Statement::Assign {
            name: list.clone(),
            name_span: receiver.span,
            field: None,
            value: call(
                pop::NAME,
                vec![element],
                vec![(**receiver).clone()],
                value.span,
            ),
            span: value.span,
        };
        *value = last;
        Some(shortened)
    }
}
