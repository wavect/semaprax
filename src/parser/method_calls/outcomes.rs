//! `m.get(key).unwrap_or(fallback)`, and `is_some()`, `is_none()`, `is_ok()`
//! and `is_err()` of a value whose `Option` or `Result` the source shows.

use crate::ast::{
    Expr, ExprKind, MatchArm, MatchMode, MatchPattern, MatchPatternField, Span, Type,
};
use crate::map_ops::{by_name, MapOp};

use super::super::Parser;

impl Parser {
    /// `m.get(key).unwrap_or(fallback)` as `map_get_or(m, key, fallback)`. The
    /// fallback is read once and after the key, as the method reads it.
    pub(super) fn stored_or(&mut self, receiver: &Expr, fallback: &Expr) -> Option<Expr> {
        match &receiver.kind {
            // The block that names the key.
            ExprKind::Block { statements, tail } => Some(Expr {
                kind: ExprKind::Block {
                    statements: statements.clone(),
                    tail: Box::new(self.stored_or(tail, fallback)?),
                },
                span: receiver.span.merge(fallback.span),
            }),
            ExprKind::If { then_branch, .. } => {
                let ExprKind::Block { statements, tail } = &then_branch.kind else {
                    return None;
                };
                let (true, ExprKind::ConstructVariant { fields, .. }) =
                    (statements.is_empty(), &tail.kind)
                else {
                    return None;
                };
                let [stored] = fields.as_slice() else {
                    return None;
                };
                let ExprKind::Call {
                    name,
                    type_arguments,
                    args,
                } = &stored.value.kind
                else {
                    return None;
                };
                let ([_, value], [map, key, _]) = (type_arguments.as_slice(), args.as_slice())
                else {
                    return None;
                };
                if by_name(name) != Some(MapOp::GetOr) {
                    return None;
                }
                let mut fallback = fallback.clone();
                self.own_entry(&mut fallback, value);
                Some(Expr {
                    span: receiver.span.merge(fallback.span),
                    kind: ExprKind::Call {
                        name: name.clone(),
                        type_arguments: type_arguments.clone(),
                        args: vec![map.clone(), key.clone(), fallback],
                    },
                })
            }
            _ => None,
        }
    }

    /// The `Option` or `Result` that the source shows for `value`.
    fn shown_outcome(&mut self, value: &Expr) -> Option<Type> {
        let known = match &value.kind {
            ExprKind::Var(name) => self.strings.declared(name, self.cursor).cloned(),
            ExprKind::Block { tail, .. } => self.shown_outcome(tail),
            ExprKind::If { then_branch, .. } => self.shown_outcome(then_branch),
            ExprKind::ConstructVariant {
                type_name,
                type_arguments,
                ..
            } => Some(Type::Named {
                name: type_name.clone(),
                arguments: type_arguments.clone(),
            }),
            ExprKind::Call { name, .. }
                if matches!(name.as_str(), "string_to_i64" | "string_to_f64")
                    && !self.introduces(name) =>
            {
                Some(Type::Named {
                    name: "Option".to_owned(),
                    arguments: vec![Type::I64],
                })
            }
            // `memo[i]` of a `Vec<Option<S>>` (#3055).
            ExprKind::Call {
                name,
                type_arguments,
                ..
            } if name == crate::vec_ops::GET_NAME => type_arguments.first().cloned(),
            ExprKind::Call { .. } => self.outcome_result(value),
            _ => None,
        };
        known.filter(|ty| {
            matches!(ty, Type::Named { name, arguments }
                if (name.as_str(), arguments.len()) == ("Option", 1)
                    || (name.as_str(), arguments.len()) == ("Result", 2))
        })
    }

    /// `value.is_some()` and its three relatives as a `match` that gives a
    /// `bool`. A named value that owns is lent and stays; another is released.
    pub(super) fn tested_outcome(
        &mut self,
        receiver: &Expr,
        method: &str,
        span: Span,
    ) -> Option<Expr> {
        let (owner, first) = match method {
            "is_some" => ("Option", true),
            "is_none" => ("Option", false),
            "is_ok" => ("Result", true),
            "is_err" => ("Result", false),
            _ => return None,
        };
        if !self.in_function_body {
            return None;
        }
        let Type::Named { name, arguments } = self.shown_outcome(receiver)? else {
            return None;
        };
        if name != owner {
            return None;
        }
        let mut owns = false;
        for payload in &arguments {
            owns |= self.element_owns(payload)?;
        }
        let mode = match (&receiver.kind, owns) {
            (_, false) => MatchMode::Value,
            (ExprKind::Var(_), true) => MatchMode::Borrow,
            (_, true) => MatchMode::Own,
        };
        let cases = if owner == "Option" {
            [("Some", Some("value")), ("None", None)]
        } else {
            [("Ok", Some("value")), ("Err", Some("error"))]
        };
        let at = receiver.span;
        let mut arms = Vec::new();
        for (index, (case, field)) in cases.into_iter().enumerate() {
            let fields = field.map(|field| MatchPatternField {
                name: field.to_owned(),
                name_span: at,
                binding: self.discard_name(),
                binding_span: at,
                span: at,
            });
            arms.push(MatchArm {
                pattern: MatchPattern::Variant {
                    type_name: owner.to_owned(),
                    type_span: at,
                    case_name: case.to_owned(),
                    case_span: at,
                    fields: fields.into_iter().collect(),
                    span: at,
                },
                guard: None,
                span,
                value: Expr {
                    kind: ExprKind::Bool((index == 0) == first),
                    span,
                },
            });
        }
        Some(Expr {
            kind: ExprKind::Match {
                mode,
                scrutinee: Box::new(receiver.clone()),
                arms,
            },
            span,
        })
    }
}
