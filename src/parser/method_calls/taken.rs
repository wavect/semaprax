//! `v.pop()` where a value stands (`docs/VEC-POP-V1.md`).
//!
//! ```text
//! v.pop() * 2              { let _p = vec_get<T>(v, vec_len<T>(v) - 1usize);
//!                            v = vec_pop<T>(v); _p } * 2
//! match v.pop() { Some(x) => a, None => b, }
//!                          if vec_len<T>(v) != 0usize {
//!                            let x = …; v = vec_pop<T>(v); a } else { b }
//! ```
//!
//! The block stands where the call stood, so operands keep their order and the
//! right side of `&&` pops only when it runs. `if let`, `while let`, `let … else`
//! and `unwrap_or` are the `match`; `v.pop().unwrap()` is the value itself, since
//! an empty vector fails either way. A statement `v.pop();` and the whole value
//! of a `let` or an assignment are read by `last` instead.

use crate::ast::{
    BinaryOp, Expr, ExprKind, LetSyntax, MatchArm, MatchPattern, Span, Statement, Type,
};
use crate::lexer::TokenKind;
use crate::vec_ops::{pop, LEN_NAME};

use super::super::{lazy_run, Parser};
use super::call;

/// The vector and element type of a value that [`Parser::pop_value`] made. Its
/// parts have one span, which no block of a source has.
pub(in crate::parser) fn taken(value: &Expr) -> Option<(&Expr, &Type)> {
    let ExprKind::Block { statements, tail } = &value.kind else {
        return None;
    };
    let (
        [Statement::Let { name, span, .. }, Statement::Assign {
            value: shortened,
            span: assigned,
            ..
        }],
        ExprKind::Var(result),
    ) = (statements.as_slice(), &tail.kind)
    else {
        return None;
    };
    let ExprKind::Call {
        name: callee,
        type_arguments,
        args,
    } = &shortened.kind
    else {
        return None;
    };
    match (args.as_slice(), type_arguments.as_slice()) {
        ([list], [element])
            if callee == pop::NAME
                && name == result
                && *span == value.span
                && *assigned == value.span =>
        {
            Some((list, element))
        }
        _ => None,
    }
}

/// Whether `value` holds a pop that this file wrote: the call has the span of
/// the name before it, which none of a source has.
pub(in crate::parser) fn takes(value: &Expr) -> bool {
    let mut found = false;
    value.visit_all_nodes(&mut |node| {
        if let ExprKind::Block { statements, .. } = &node.kind {
            found |= statements.iter().any(|statement| {
                matches!(statement, Statement::Assign { name_span, value, .. }
                    if value.span == *name_span
                        && matches!(&value.kind, ExprKind::Call { name, .. } if name == pop::NAME))
            });
        }
    });
    found
}

impl Parser {
    /// Whether the call `v.pop()` that ends here is a statement, an arm, or the
    /// whole value of `let x = …;` or `x = …;`.
    fn stands_alone(&self) -> bool {
        let kind = |at: usize| self.tokens.get(at).map(|token| &token.kind);
        let Some(before) = self.cursor.checked_sub(6) else {
            return false;
        };
        let starts = |at: usize| {
            matches!(
                kind(at),
                Some(TokenKind::Semicolon | TokenKind::LBrace | TokenKind::RBrace)
            )
        };
        if kind(before) == Some(&TokenKind::FatArrow) {
            return self.at(&TokenKind::Comma) || self.at(&TokenKind::RBrace);
        }
        if !self.at(&TokenKind::Semicolon) {
            return false;
        }
        if starts(before) {
            return true;
        }
        if kind(before) != Some(&TokenKind::Eq) {
            return false;
        }
        let Some(start) = (0..before).rev().find(|at| starts(*at)) else {
            return false;
        };
        match (kind(start + 1), kind(start + 2)) {
            (Some(TokenKind::Ident(word)), Some(TokenKind::Ident(_))) => word == "let",
            (Some(TokenKind::Ident(_)), _) => start + 2 == before,
            _ => false,
        }
    }

    /// `v.pop()` as a value, or `None` where it stands alone.
    pub(super) fn pop_value(&mut self, receiver: &Expr, span: Span) -> Option<Expr> {
        if !self.in_function_body || self.stands_alone() {
            return None;
        }
        self.taken_from(receiver, span)
    }

    fn taken_from(&mut self, receiver: &Expr, span: Span) -> Option<Expr> {
        let ExprKind::Var(list) = &receiver.kind else {
            return None;
        };
        let element = self.list_element(receiver)?;
        let last = self.last_element(receiver, &element, true, span)?;
        let name = self.discard_name();
        self.declare_type(&name, Some(element.clone()));
        let shortened = call(
            pop::NAME,
            vec![element],
            vec![receiver.clone()],
            receiver.span,
        );
        Some(Expr {
            kind: ExprKind::Block {
                statements: vec![
                    Statement::Let {
                        syntax: LetSyntax::Authored,
                        name: name.clone(),
                        name_span: span,
                        mutable: false,
                        declared: None,
                        value: last,
                        span,
                    },
                    Statement::Assign {
                        name: list.clone(),
                        name_span: receiver.span,
                        field: None,
                        value: shortened,
                        span,
                    },
                ],
                tail: Box::new(Expr {
                    kind: ExprKind::Var(name),
                    span,
                }),
            },
            span,
        })
    }

    /// `Some(x)` on `v.pop()` names the element `x` and has no use for the name
    /// that [`Self::pop_value`] took. It goes back before anything else takes one:
    /// a name without a statement is free in the canonical text, and every later
    /// name would move there.
    pub(in crate::parser) fn release_taken(&mut self, value: &Expr) -> bool {
        let ExprKind::Block { statements, .. } = &value.kind else {
            return false;
        };
        let Some(Statement::Let { name, .. }) = statements.first() else {
            return false;
        };
        let released = taken(value).is_some() && self.discards.release(name);
        if released {
            self.strings.forget(name);
        }
        released
    }

    /// A new name for a value that [`Self::release_taken`] left without one,
    /// where the arms did not take it after all.
    pub(in crate::parser) fn name_taken(&mut self, value: &mut Expr) {
        let element = taken(value).map(|(_, element)| element.clone());
        let ExprKind::Block { statements, tail } = &mut value.kind else {
            return;
        };
        let Some(Statement::Let { name, .. }) = statements.first_mut() else {
            return;
        };
        *name = self.discard_name();
        tail.kind = ExprKind::Var(name.clone());
        self.declare_type(name, element);
    }

    /// Before the arm of a `match` on `v.pop()`, or on a number read for a list
    /// without a type: the type of `x` in `Some(x)`.
    pub(in crate::parser) fn declare_popped(&mut self, pattern: &MatchPattern, scrutinee: &Expr) {
        let MatchPattern::Variant { fields, .. } = pattern else {
            return;
        };
        let [field] = fields.as_slice() else {
            return;
        };
        let element = match taken(scrutinee) {
            Some((_, element)) => Some(element.clone()),
            None => self.read_number(scrutinee),
        };
        self.declare_type(&field.binding, element);
        if let Some((name, ty)) = self.noted_payload(pattern, scrutinee) {
            self.declare_type(&name, Some(ty));
        }
    }

    /// The value of an arm, where it is `v.pop()` alone.
    pub(in crate::parser) fn popped_arm(&mut self, value: Expr) -> Expr {
        let known = match &value.kind {
            ExprKind::MethodCall {
                receiver,
                method,
                type_arguments,
                args,
                ..
            } if method == "pop" && type_arguments.is_empty() && args.is_empty() => {
                self.taken_from(receiver, value.span)
            }
            _ => None,
        };
        known.unwrap_or(value)
    }

    /// `v.pop().unwrap()` and `v.pop().unwrap_or(settled)`.
    pub(super) fn popped_or(
        &self,
        receiver: &Expr,
        method: &str,
        args: &[Expr],
        span: Span,
    ) -> Option<Expr> {
        let (list, element) = taken(receiver)?;
        match (method, args) {
            ("unwrap", []) => Some(receiver.clone()),
            ("unwrap_or", [fallback]) => {
                let plain = match &fallback.kind {
                    ExprKind::Unary { value, .. } => value.as_ref(),
                    _ => fallback,
                };
                let settled = literal(plain)
                    || matches!(plain.kind, ExprKind::Var(_))
                        && (super::super::casts::is_scalar(element)
                            || self.case_element(element))
                    // A case whose payloads are literals or names (#3055).
                    || self.case_element(element)
                        && matches!(&plain.kind, ExprKind::ConstructVariant { fields, .. }
                            if fields.iter().all(|field| literal(&field.value)
                                || matches!(field.value.kind, ExprKind::Var(_))));
                settled.then(|| {
                    choose(
                        holds(list, element, span),
                        receiver.clone(),
                        branch(fallback.clone()),
                        span,
                    )
                })
            }
            _ => None,
        }
    }

    /// For `Some(x)` on `v.pop()`: whether the vector holds an element, and the
    /// statements that name it `x` and take it off.
    pub(in crate::parser) fn popped_test(
        &self,
        pattern: &MatchPattern,
        scrutinee: &Expr,
    ) -> Option<(Expr, Vec<Statement>)> {
        let (list, element) = taken(scrutinee)?;
        let MatchPattern::Variant {
            type_name,
            case_name,
            fields,
            ..
        } = pattern
        else {
            return None;
        };
        let ([field], "Option", "Some") =
            (fields.as_slice(), type_name.as_str(), case_name.as_str())
        else {
            return None;
        };
        let ExprKind::Block { statements, .. } = &scrutinee.kind else {
            return None;
        };
        if matches!(&list.kind, ExprKind::Var(name) if *name == field.binding) {
            return None;
        }
        let mut statements = statements.clone();
        if field.binding == "_" {
            statements.remove(0);
        } else if let Some(Statement::Let {
            name, name_span, ..
        }) = statements.first_mut()
        {
            name.clone_from(&field.binding);
            *name_span = field.binding_span;
        }
        Some((holds(list, element, scrutinee.span), statements))
    }

    /// `match v.pop() { Some(x) => a, None => b, }`, also of an `if let` with a
    /// value, as the `if` of the module comment.
    pub(in crate::parser) fn popped_match(
        &self,
        scrutinee: &Expr,
        arms: &mut Vec<MatchArm>,
        span: Span,
    ) -> Option<Expr> {
        let [first, second] = arms.as_slice() else {
            return None;
        };
        let none = |arm: &MatchArm| {
            matches!(&arm.pattern, MatchPattern::Variant { type_name, case_name, .. }
                if type_name == "Option" && case_name == "None")
        };
        if first.guard.is_some() || second.guard.is_some() {
            return None;
        }
        // A `_` before `Some` takes every value.
        let some = if none(first) {
            1
        } else if none(second) || matches!(second.pattern, MatchPattern::Wildcard { .. }) {
            0
        } else {
            return None;
        };
        let (condition, mut statements) = self.popped_test(&arms[some].pattern, scrutinee)?;
        let (some, none) = (arms.remove(some), arms.remove(0));
        let at = some.value.span;
        let value = match some.value.kind {
            ExprKind::Block {
                statements: own,
                tail,
            } => {
                statements.extend(own);
                *tail
            }
            kind => Expr { kind, span: at },
        };
        let taken = Expr {
            span: at,
            kind: ExprKind::Block {
                statements,
                tail: Box::new(value),
            },
        };
        Some(choose(condition, taken, branch(none.value), span))
    }
}

/// A literal of a scalar or a text.
fn literal(value: &Expr) -> bool {
    matches!(
        value.kind,
        ExprKind::Int(_)
            | ExprKind::Int32(_)
            | ExprKind::Uint32(_)
            | ExprKind::Uint8(_)
            | ExprKind::Usize(_)
            | ExprKind::Float32(_)
            | ExprKind::Float64(_)
            | ExprKind::Bool(_)
            | ExprKind::Char(_)
            | ExprKind::String(_)
    )
}

/// `vec_len<T>(list) != 0usize`.
pub(in crate::parser) fn holds(list: &Expr, element: &Type, span: Span) -> Expr {
    let length = call(LEN_NAME, vec![element.clone()], vec![list.clone()], span);
    let zero = Expr {
        kind: ExprKind::Usize(0),
        span,
    };
    lazy_run::pair(length, BinaryOp::Ne, zero)
}

pub(super) fn branch(value: Expr) -> Expr {
    if matches!(value.kind, ExprKind::Block { .. }) {
        return value;
    }
    Expr {
        span: value.span,
        kind: ExprKind::Block {
            statements: Vec::new(),
            tail: Box::new(value),
        },
    }
}

pub(in crate::parser) fn choose(condition: Expr, then: Expr, otherwise: Expr, span: Span) -> Expr {
    Expr {
        kind: ExprKind::If {
            condition: Box::new(condition),
            then_branch: Box::new(then),
            else_branch: Box::new(otherwise),
        },
        span,
    }
}
