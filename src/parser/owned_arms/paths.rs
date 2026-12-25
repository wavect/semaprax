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
fn leaves(value: &Expr) -> bool {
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
fn unused(ty: &Type, span: Span) -> Option<Expr> {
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
        if type_name == "Option" && case_name == "Some" && fields.len() == 1)
}

fn empty(pattern: &MatchPattern) -> bool {
    matches!(pattern, MatchPattern::Variant { type_name, case_name, .. }
        if type_name == "Option" && case_name == "None")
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
            _ => None,
        }
    }

    /// Make the `match` in `value` the `if` it stands for, and give the
    /// bindings in front of it.
    pub(super) fn choose_path(&mut self, value: &mut Expr) -> Option<Vec<Statement>> {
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
        let some_first = holds(&first.pattern)
            && (empty(&second.pattern) || matches!(second.pattern, MatchPattern::Wildcard { .. }));
        let none_first = empty(&first.pattern) && holds(&second.pattern);
        if !(some_first || none_first)
            || first.guard.is_some()
            || second.guard.is_some()
            || leaves(value)
        {
            return None;
        }
        let ty = self.optional_scalar(scrutinee)?;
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
        let (some, none) = if some_first {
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
            else_branch: Box::new(as_block(none.value)),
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
