//! `option.ok_or(error)`: the `Result` that holds the value or `error`.
//!
//! ```text
//! let r = string_to_i64(text).ok_or("no number");
//!
//! let r = {
//!     let _if4: Result<i64, string> = match string_to_i64(text) {
//!         Some(_if1) => Ok(_if1), None => Err("no number"), };
//!     _if4
//! };
//! ```
//!
//! `owned_arms` then makes the `match` the `if` it stands for where the result
//! owns data. The source shows the type of the option, a scalar or a `string`,
//! and of the error, so nothing is inferred. `error` is evaluated only for
//! `None` where that cannot be observed; any other one is bound after the
//! option, as the call reads. `let n = option.ok_or(error)?;` leaves by `return`
//! (`pattern_sugar::ok_or`).

use crate::ast::expression_statement::is_generated_name;
use crate::ast::{
    Expr, ExprKind, LetSyntax, MatchArm, MatchMode, MatchPattern, MatchPatternField, Span,
    Statement, Type, UnaryOp,
};

use super::super::casts::is_scalar;
use super::super::owned_arms::unused;
use super::super::prelude_constructor::positional;
use super::super::Parser;
use super::taken::{branch, choose, holds, taken};

fn prelude(name: &str, arguments: Vec<Type>) -> Type {
    Type::Named {
        name: name.to_owned(),
        arguments,
    }
}

/// Whether nothing shows if `value` is evaluated: it reads names and literals
/// and at most builds a text of them.
fn settled(value: &Expr) -> bool {
    match &value.kind {
        ExprKind::Var(_)
        | ExprKind::Int(_)
        | ExprKind::Int32(_)
        | ExprKind::Uint32(_)
        | ExprKind::Uint8(_)
        | ExprKind::Usize(_)
        | ExprKind::Float64(_)
        | ExprKind::Float32(_)
        | ExprKind::Char(_)
        | ExprKind::Bool(_)
        | ExprKind::String(_)
        | ExprKind::BorrowedUtf8Literal(_) => true,
        ExprKind::Unary {
            op: UnaryOp::Neg,
            value,
        } => !matches!(value.kind, ExprKind::Var(_)) && settled(value),
        ExprKind::Project { base, .. } => settled(base),
        ExprKind::ConstructRecord { fields, .. } | ExprKind::ConstructVariant { fields, .. } => {
            fields.iter().all(|field| settled(&field.value))
        }
        ExprKind::Call { name, args, .. } => {
            matches!(
                name.as_str(),
                "string_format" | "string_from_str" | "string_as_str" | "string_from_i64"
            ) && args.iter().all(settled)
        }
        _ => false,
    }
}

/// The payload type of `if found { Some(value) } else { None }`, which
/// `map.get(key)` is.
pub(in crate::parser) fn found(value: &Expr) -> Option<&Type> {
    let ExprKind::If { then_branch, .. } = &value.kind else {
        return None;
    };
    let ExprKind::Block { statements, tail } = &then_branch.kind else {
        return None;
    };
    match &tail.kind {
        ExprKind::ConstructVariant {
            type_name,
            type_arguments,
            case_name,
            fields,
            ..
        } if statements.is_empty()
            && type_name == "Option"
            && case_name == "Some"
            && fields.len() == 1 =>
        {
            type_arguments.first()
        }
        _ => None,
    }
}

/// The type of a value that [`Parser::ok_or`] built.
pub(in crate::parser) fn built(value: &Expr) -> Option<&Type> {
    let ExprKind::Block { statements, tail } = &value.kind else {
        return None;
    };
    match (statements.last()?, &tail.kind) {
        (
            Statement::Let {
                name,
                declared: Some(ty @ Type::Named { name: owner, .. }),
                ..
            },
            ExprKind::Var(result),
        ) if name == result && owner == "Result" && is_generated_name(name) => Some(ty),
        _ => None,
    }
}

/// What builds the cases of one `Result`.
struct Built<'a> {
    arguments: &'a [Type],
    span: Span,
}

impl Built<'_> {
    fn case(&self, case_name: &str, field: &str, payload: Expr) -> Expr {
        Expr {
            kind: ExprKind::ConstructVariant {
                type_name: "Result".to_owned(),
                type_span: self.span,
                type_arguments: self.arguments.to_vec(),
                case_name: case_name.to_owned(),
                case_span: self.span,
                fields: vec![positional(field, payload)],
            },
            span: self.span,
        }
    }

    fn ok(&self, payload: Expr) -> Expr {
        self.case("Ok", "value", payload)
    }

    fn err(&self, payload: Expr) -> Expr {
        self.case("Err", "error", payload)
    }
}

impl Parser {
    /// The scalar or `string` that the `Option` in `value` certainly holds.
    pub(in crate::parser) fn option_payload(&mut self, value: &Expr) -> Option<Type> {
        if let Some((_, element)) = taken(value) {
            return Some(element.clone());
        }
        if let Some(ty) = found(value) {
            return Some(ty.clone());
        }
        if let Some(ty) = self.optional_scalar(value) {
            return Some(ty);
        }
        let ty = match &value.kind {
            ExprKind::Block { tail, .. } => return self.option_payload(tail),
            ExprKind::Var(name) => self.strings.declared(name, self.cursor).cloned(),
            _ => self.outcome_result(value),
        };
        match ty {
            Some(Type::Named { name, arguments }) if name == "Option" => {
                arguments.into_iter().next()
            }
            _ => None,
        }
    }

    pub(super) fn ok_or(&mut self, receiver: &Expr, error: &Expr, span: Span) -> Option<Expr> {
        if !self.in_function_body {
            return None;
        }
        let ty = (self.option_payload(receiver))
            .filter(|ty| is_scalar(ty) || matches!(ty, Type::String))?;
        let failure = if self.is_string_text(error) || self.is_str_text(error) {
            Type::String
        } else {
            // A record or a variant of scalars (`record_outcomes`).
            self.scalar_type(error)
                .or_else(|| self.shown_value(error))
                .filter(|ty| match ty {
                    Type::Named { arguments, .. } => arguments.is_empty(),
                    _ => true,
                })?
        };
        // The arm that is not chosen needs a value (`owned_arms`).
        let spare = |ty: &Type| matches!(ty, Type::String) || unused(ty, span).is_some();
        let owns = [&ty, &failure].contains(&&Type::String);
        if owns && !(spare(&ty) && spare(&failure)) {
            return None;
        }
        let mut statements = Vec::new();
        let (mut receiver, mut error) = (receiver.clone(), error.clone());
        if failure == Type::String {
            self.copied_text(&mut error);
        }
        if !settled(&error) {
            // A pop has no `Option` that a name could hold.
            if taken(&receiver).is_some() {
                return None;
            }
            if !matches!(receiver.kind, ExprKind::Var(_)) {
                let option = prelude("Option", vec![ty.clone()]);
                receiver = self.bind_as(receiver, option, &mut statements);
            }
            error = self.bind_as(error, failure.clone(), &mut statements);
        }
        let arguments = vec![ty, failure];
        let built = Built {
            arguments: &arguments,
            span,
        };
        let mut value = self.result_of(receiver, error, &built);
        let result = prelude("Result", arguments.clone());
        self.expect_constructors(&mut value, &result).ok()?;
        let tail = self.bind_as(value, result, &mut statements);
        Some(Expr {
            kind: ExprKind::Block {
                statements,
                tail: Box::new(tail),
            },
            span,
        })
    }

    fn bind_as(&mut self, value: Expr, declared: Type, statements: &mut Vec<Statement>) -> Expr {
        let name = self.discard_name();
        let span = value.span;
        self.declare_type(&name, Some(declared.clone()));
        statements.push(Statement::Let {
            syntax: LetSyntax::Authored,
            name: name.clone(),
            name_span: span,
            mutable: false,
            declared: Some(declared),
            value,
            span,
        });
        Expr {
            kind: ExprKind::Var(name),
            span,
        }
    }

    fn result_of(&mut self, receiver: Expr, error: Expr, built: &Built<'_>) -> Expr {
        let span = built.span;
        if let Some((list, element)) = taken(&receiver) {
            let any = holds(list, element, receiver.span);
            return choose(
                any,
                branch(built.ok(receiver.clone())),
                branch(built.err(error)),
                span,
            );
        }
        if found(&receiver).is_some() {
            if let ExprKind::If {
                condition,
                then_branch,
                ..
            } = receiver.kind
            {
                let ExprKind::Block { tail, .. } = then_branch.kind else {
                    unreachable!("found in a branch");
                };
                let ExprKind::ConstructVariant { mut fields, .. } = tail.kind else {
                    unreachable!("found in `Some`");
                };
                let value = fields.remove(0).value;
                return choose(
                    *condition,
                    branch(built.ok(value)),
                    branch(built.err(error)),
                    span,
                );
            }
            unreachable!("found in an `if`");
        }
        if let ExprKind::Block { statements, tail } = receiver.kind {
            let tail = Box::new(self.result_of(*tail, error, built));
            return Expr {
                kind: ExprKind::Block { statements, tail },
                span,
            };
        }
        let at = receiver.span;
        let binding = self.discard_name();
        let case = |case_name: &str, fields: Vec<MatchPatternField>| MatchPattern::Variant {
            type_name: "Option".to_owned(),
            type_span: at,
            case_name: case_name.to_owned(),
            case_span: at,
            fields,
            span: at,
        };
        let some = case(
            "Some",
            vec![MatchPatternField {
                name: "value".to_owned(),
                name_span: at,
                binding: binding.clone(),
                binding_span: at,
                span: at,
            }],
        );
        let arm = |pattern, value: Expr| MatchArm {
            pattern,
            guard: None,
            span: value.span,
            value,
        };
        let value = Expr {
            kind: ExprKind::Var(binding),
            span: at,
        };
        let mut arms = vec![
            arm(some, built.ok(value)),
            arm(case("None", Vec::new()), built.err(error)),
        ];
        let mode = self.settle_match_mode(MatchMode::Value, &receiver, &mut arms);
        Expr {
            kind: ExprKind::Match {
                mode,
                scrutinee: Box::new(receiver),
                arms,
            },
            span,
        }
    }
}
