//! A `match` on an `Option` of a scalar whose arms go on to build an owned
//! value, which is also what `let Some(n) = v else { return Err("bad"); };` is:
//!
//! ```text
//! match string_to_i64(text) { Some(n) => { check(n); Ok(n) }, None => { return Err("bad"); }, }
//!
//! let _if1 = string_to_i64(text);
//! let _if2 = match _if1 { Some(n) => 0, None => 1, };
//! if _if2 == 0 { let n: i64 = match _if1 { Some(n) => n, None => 0, }; check(n); Ok(n) }
//! else { return Err("bad"); }
//! ```
//!
//! The value is read once, and one arm runs, as before. An arm of a `match`
//! cannot yield a value that owns data and a branch of an `if` can, so every
//! `match` that this rewrites was `SPX-T258`; one whose arms all leave the
//! function was not, and keeps its form. The scalar comes from the source:
//! `string_to_i64`, `string_to_f64`, a function of the file, or a name with a
//! type. Any other `match` keeps its refusal.
//!
//! A `match` on a `Result` of two scalars is the same where the function
//! returns an `Option` or a `Result` that owns data. The branch of `Err(e)`
//! begins with `let e: i64 = match _if1 { Ok(v) => 0, Err(e) => e, };`.

use super::{block, variable, zero};
use crate::ast::{
    BinaryOp, Expr, ExprKind, LetSyntax, MatchArm, MatchMode, MatchPattern, Span, Statement, Type,
};
use crate::parser::Parser;

/// Whether a value of the type certainly owns data.
pub(super) fn owns(type_name: &str, arguments: &[Type]) -> bool {
    match type_name {
        "Vec" | "Map" => true,
        "Option" | "Result" => arguments.iter().any(|argument| match argument {
            Type::String | Type::Bytes | Type::StringMap => true,
            Type::Named { name, .. } => matches!(name.as_str(), "Vec" | "Map"),
            _ => false,
        }),
        _ => false,
    }
}

/// Whether every path of `value` leaves the function or the loop.
pub(super) fn leaves(value: &Expr) -> bool {
    match &value.kind {
        ExprKind::LexicalExit { .. } => true,
        ExprKind::Block { tail, .. } => leaves(tail),
        ExprKind::If {
            then_branch,
            else_branch,
            ..
        } => leaves(then_branch) && leaves(else_branch),
        ExprKind::Match { arms, .. } => {
            !arms.is_empty() && arms.iter().all(|arm| leaves(&arm.value))
        }
        _ => false,
    }
}

/// What the arm of the empty case yields in place of the scalar.
pub(in crate::parser) fn unused(ty: &Type, span: Span) -> Option<Expr> {
    let kind = match ty {
        Type::I32 => ExprKind::Int32(0),
        Type::F64 => ExprKind::Float64(0),
        Type::Char => ExprKind::Char(u32::from('0')),
        Type::String => return None,
        _ => return zero(ty, span),
    };
    Some(Expr { kind, span })
}

fn bound(name: String, declared: Option<Type>, value: Expr) -> Statement {
    Statement::Let {
        syntax: LetSyntax::Authored,
        name,
        name_span: value.span,
        mutable: false,
        declared,
        span: value.span,
        value,
    }
}

fn holds(pattern: &MatchPattern) -> bool {
    matches!(pattern, MatchPattern::Variant { type_name, case_name, fields, .. }
        if matches!((type_name.as_str(), case_name.as_str()), ("Option", "Some") | ("Result", "Ok"))
            && fields.len() == 1)
}

fn empty(pattern: &MatchPattern) -> bool {
    matches!(pattern, MatchPattern::Variant { type_name, case_name, .. }
        if matches!((type_name.as_str(), case_name.as_str()), ("Option", "None") | ("Result", "Err")))
}

impl Parser {
    /// The scalar that the scrutinee may hold.
    pub(in crate::parser) fn optional_scalar(&self, scrutinee: &Expr) -> Option<Type> {
        match &scrutinee.kind {
            ExprKind::Var(name) => match self.strings.declared(name, self.cursor)? {
                Type::Named { name, arguments } if name == "Option" => arguments.first().cloned(),
                _ => None,
            },
            ExprKind::Call { name, .. } => match name.as_str() {
                "string_to_i64" if !self.introduces(name) => Some(Type::I64),
                "string_to_f64" if !self.introduces(name) => Some(Type::F64),
                _ => self.option_result(name),
            },
            // `map.get(key)`, also behind the name of its key.
            ExprKind::If { .. } => crate::parser::method_calls::ok_or::found(scrutinee).cloned(),
            ExprKind::Block { tail, .. } if matches!(tail.kind, ExprKind::If { .. }) => {
                self.optional_scalar(tail)
            }
            _ => None,
        }
    }

    /// The scalar of a value `Option<scalar>` or `Result<scalar, scalar>`, and
    /// the error of the second.
    pub(super) fn scalar_payloads(&mut self, value: &Expr) -> Option<(Type, Option<Type>)> {
        let scalar =
            |ty: &Type| crate::parser::casts::is_scalar(ty) && unused(ty, value.span).is_some();
        if let Some(ty) = self.optional_scalar(value) {
            return scalar(&ty).then_some((ty, None));
        }
        let declared = match &value.kind {
            ExprKind::Var(name) => self.strings.declared(name, self.cursor).cloned(),
            _ => match super::super::method_calls::ok_or::built(value) {
                Some(ty) => Some(ty.clone()),
                None => self.outcome_result(value),
            },
        };
        let Some(Type::Named { name, arguments }) = declared else {
            return None;
        };
        match arguments.as_slice() {
            [ty, error] if name == "Result" && scalar(ty) && scalar(error) => {
                Some((ty.clone(), Some(error.clone())))
            }
            _ => None,
        }
    }

    /// Whether `choose_path` takes the `match` apart: whether the arm with the
    /// value comes first, and the payloads.
    pub(super) fn two_paths(&mut self, value: &Expr) -> Option<(bool, Type, Option<Type>)> {
        let ExprKind::Match {
            mode: MatchMode::Value,
            scrutinee,
            arms,
        } = &value.kind
        else {
            return None;
        };
        let [first, second] = arms.as_slice() else {
            return None;
        };
        // A `_` in front of `Some` leaves nothing for it.
        let value_first = holds(&first.pattern)
            && (empty(&second.pattern) || matches!(second.pattern, MatchPattern::Wildcard { .. }));
        let value_last = empty(&first.pattern) && holds(&second.pattern);
        if !(value_first || value_last) || first.guard.is_some() || second.guard.is_some() {
            return None;
        }
        let (ty, error) = self.scalar_payloads(scrutinee)?;
        Some((value_first, ty, error))
    }

    /// Make the `match` in `value` the `if` it stands for, and give the
    /// bindings in front of it. `outcome`: the built value is an `Option` or a
    /// `Result`, which an arm cannot yield.
    pub(super) fn choose_path(
        &mut self,
        value: &mut Expr,
        outcome: bool,
    ) -> Option<Vec<Statement>> {
        let (value_first, ty, error) = self.two_paths(value)?;
        if leaves(value) || (error.is_some() && !outcome) {
            return None;
        }
        let nothing = unused(&ty, value.span)?;
        let span = value.span;
        let ExprKind::Match {
            scrutinee, arms, ..
        } = std::mem::replace(&mut value.kind, ExprKind::Bool(false))
        else {
            unreachable!("matched above");
        };
        let mut arms = arms.into_iter();
        let (Some(first), Some(second)) = (arms.next(), arms.next()) else {
            unreachable!("two arms");
        };
        let (some, none) = if value_first {
            (first, second)
        } else {
            (second, first)
        };
        let MatchPattern::Variant { fields, .. } = &some.pattern else {
            unreachable!("a pattern of `Some`");
        };
        let (name, name_span) = (fields[0].binding.clone(), fields[0].binding_span);
        let mut statements = Vec::new();
        let subject_span = scrutinee.span;
        let subject = match &scrutinee.kind {
            ExprKind::Var(name) => name.clone(),
            _ => {
                let name = self.discard_name();
                statements.push(bound(name.clone(), None, *scrutinee));
                name
            }
        };
        let (some_pattern, none_pattern) = (some.pattern, none.pattern);
        let read = |some_value: Expr, none_value: Expr| {
            let arm = |pattern: &MatchPattern, value: Expr| MatchArm {
                pattern: pattern.clone(),
                guard: None,
                span: value.span,
                value,
            };
            Expr {
                kind: ExprKind::Match {
                    mode: MatchMode::Value,
                    scrutinee: Box::new(variable(&subject, subject_span)),
                    arms: vec![
                        arm(&some_pattern, some_value),
                        arm(&none_pattern, none_value),
                    ],
                },
                span,
            }
        };
        let number = |value| Expr {
            kind: ExprKind::Int(value),
            span,
        };
        let chosen = self.discard_name();
        statements.push(bound(chosen.clone(), None, read(number(0), number(1))));
        let payload = read(variable(&name, name_span), nothing);
        let mut then_branch = as_block(some.value);
        if let ExprKind::Block { statements, .. } = &mut then_branch.kind {
            statements.insert(0, bound(name, Some(ty), payload));
        }
        let mut else_branch = as_block(none.value);
        let failed = match &none_pattern {
            MatchPattern::Variant { fields, .. } => fields.first(),
            _ => None,
        };
        if let (Some(error), Some(field)) = (error, failed) {
            let (name, name_span) = (&field.binding, field.binding_span);
            if name != "_" {
                let other = unused(&error, span).expect("checked above");
                let payload = read(other, variable(name, name_span));
                if let ExprKind::Block { statements, .. } = &mut else_branch.kind {
                    statements.insert(0, bound(name.clone(), Some(error), payload));
                }
            }
        }
        value.kind = ExprKind::If {
            condition: Box::new(Expr {
                kind: ExprKind::Binary {
                    op: BinaryOp::Eq,
                    left: Box::new(variable(&chosen, span)),
                    right: Box::new(number(0)),
                },
                span,
            }),
            then_branch: Box::new(then_branch),
            else_branch: Box::new(else_branch),
        };
        Some(statements)
    }
}

fn as_block(value: Expr) -> Expr {
    if matches!(value.kind, ExprKind::Block { .. }) {
        return value;
    }
    let span = value.span;
    block(Vec::new(), value, span)
}
