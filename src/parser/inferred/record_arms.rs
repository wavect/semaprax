//! A `match` whose every arm builds one record that owns a text, as the record
//! of a `match` for each field (`docs/TUPLES-V1.md`):
//!
//! ```text
//! match l { Red => ("red", 3), Green => ("green", 2), }
//! Tuple… { first: match l { Red => "red", Green => "green", },
//!          second: match l { Red => 3, Green => 2, } }
//! ```
//!
//! An arm yields a scalar, a `string` or a flat Copy value (`SPX-T258`), so
//! such a `match` was refused. The matched value is a scalar or a variant of
//! scalars, which a second `match` reads again without a move; one that is
//! computed gets a name first. A guard or a statement in an arm would run once
//! for each field, so those arms are left as written.
//!
//! The `match` that `record_outcomes` puts on the flag of an outcome has no
//! such limit: a branch of an `if` may yield any owner, and one of them runs.
//!
//! ```text
//! match _if1.some { true => { let v: Json = …; Ok(v) }, _ => Ok(json_object()), }
//! if _if1.some { let v: Json = …; Ok(v) } else { Ok(json_object()) }
//! ```

use crate::ast::{
    has_no_normal_completion, Expr, ExprKind, FieldInitializer, MatchArm, MatchMode, MatchPattern,
    PatternLiteral, Statement, Type,
};

use super::super::casts::is_scalar;
use super::{settled, take, Pass};

/// The value of an arm behind braces without a statement.
fn bare(value: &mut Expr) {
    while let ExprKind::Block { statements, tail } = &mut value.kind {
        if !statements.is_empty() {
            return;
        }
        *value = take(tail);
    }
}

/// The record that `value` builds.
fn built(value: &Expr) -> Option<(&str, &[FieldInitializer])> {
    match &value.kind {
        ExprKind::Block { statements, tail } if statements.is_empty() => match &tail.kind {
            ExprKind::Block { .. } => None,
            _ => built(tail),
        },
        ExprKind::ConstructRecord {
            type_name,
            type_arguments,
            fields,
            ..
        } if type_arguments.is_empty() => Some((type_name, fields)),
        _ => None,
    }
}

/// Whether `value` is the `match` on the flag of an outcome that
/// `record_outcomes` built: `match r.ok { true => a, _ => b, }` in the place
/// of its own scrutinee, which no `match` of a text is.
fn on_flag(value: &Expr) -> bool {
    let ExprKind::Match {
        mode: MatchMode::Value,
        scrutinee,
        arms,
    } = &value.kind
    else {
        return false;
    };
    let flag = matches!(&scrutinee.kind, ExprKind::Project { base, field, .. }
        if matches!(base.kind, ExprKind::Var(_)) && matches!(field.as_str(), "some" | "ok"));
    let [first, second] = arms.as_slice() else {
        return false;
    };
    flag && scrutinee.span == value.span
        && first.guard.is_none()
        && second.guard.is_none()
        && matches!(
            first.pattern,
            MatchPattern::Literal {
                value: PatternLiteral::Bool(true),
                ..
            }
        )
        && matches!(second.pattern, MatchPattern::Wildcard { .. })
}

/// `value` as a branch of an `if`.
fn branch_block(value: Expr) -> Box<Expr> {
    if matches!(value.kind, ExprKind::Block { .. }) {
        return Box::new(value);
    }
    Box::new(Expr {
        span: value.span,
        kind: ExprKind::Block {
            statements: Vec::new(),
            tail: Box::new(value),
        },
    })
}

impl Pass<'_> {
    /// Whether `value` certainly yields a record or a variant that owns data,
    /// which no arm of a `match` may.
    fn yields_owner(&self, value: &Expr) -> bool {
        let owner = |ty: &Type| {
            matches!(ty, Type::Named { name, arguments } if arguments.is_empty()
                && (self.owning.contains(name) || self.owners.contains_key(name)))
        };
        match &value.kind {
            ExprKind::Block { statements, tail } => {
                let ExprKind::Var(read) = &tail.kind else {
                    return self.yields_owner(tail);
                };
                // The names of this block are not in scope yet.
                let bound = statements.iter().find_map(|statement| match statement {
                    Statement::Let {
                        name,
                        declared,
                        value,
                        ..
                    } if name == read => Some((declared, value)),
                    _ => None,
                });
                match bound {
                    Some((Some(ty), _)) => owner(ty),
                    Some((None, value)) => self.yields_owner(value),
                    None => self.yields_owner(tail),
                }
            }
            ExprKind::If {
                then_branch,
                else_branch,
                ..
            } => self.yields_owner(then_branch) || self.yields_owner(else_branch),
            ExprKind::Match { arms, .. } => arms.iter().any(|arm| self.yields_owner(&arm.value)),
            ExprKind::ConstructVariant {
                type_name,
                type_arguments,
                ..
            } => type_arguments.is_empty() && self.owners.contains_key(type_name),
            _ => self.certain(value).is_some_and(|ty| owner(&ty)),
        }
    }

    /// The `match` on the flag of an outcome whose arms yield such an owner,
    /// as the `if` on that flag. Every such `match` was `SPX-T258`: one that
    /// `record_arms` takes apart is a record already.
    pub(super) fn flag_branches(&mut self, value: &mut Expr) {
        if !self.scope.body || !on_flag(value) {
            return;
        }
        let ExprKind::Match { arms, .. } = &value.kind else {
            return;
        };
        if arms.iter().any(|arm| has_no_normal_completion(&arm.value))
            || !arms.iter().any(|arm| self.yields_owner(&arm.value))
        {
            return;
        }
        let span = value.span;
        let ExprKind::Match {
            scrutinee, arms, ..
        } = take(value).kind
        else {
            unreachable!("matched above");
        };
        let mut arms = arms.into_iter().map(|arm| branch_block(arm.value));
        let (Some(then_branch), Some(else_branch)) = (arms.next(), arms.next()) else {
            unreachable!("two arms");
        };
        *value = Expr {
            kind: ExprKind::If {
                condition: scrutinee,
                then_branch,
                else_branch,
            },
            span,
        };
    }

    /// Whether a `match` reads a value of the type `ty` without a move.
    fn read_twice(&self, ty: &Type) -> bool {
        match ty {
            Type::Named { name, arguments } if arguments.is_empty() => {
                self.constructed_case(name, &[]).is_some()
                    && self
                        .payloads
                        .get(name)
                        .is_some_and(|fields| fields.values().all(is_scalar))
            }
            Type::Named { name, arguments } => {
                matches!(name.as_str(), "Option" | "Result")
                    && !self.payloads.contains_key(name)
                    && arguments.iter().all(is_scalar)
            }
            ty => is_scalar(ty),
        }
    }

    /// Whether arms refuse the record `name` whole and admit each of its
    /// `fields`.
    fn split_record(&self, name: &str, fields: &[FieldInitializer]) -> bool {
        let (Some(texts), Some(stored)) = (self.texts.get(name), self.stored.get(name)) else {
            return false;
        };
        let mut owns = false;
        fields.len() == texts.len() + stored.len()
            && fields.iter().all(|field| {
                let text = texts.iter().any(|(_, text)| *text == field.name);
                let ty = stored.iter().find(|(stored, _)| *stored == field.name);
                let ty = ty.map(|(_, ty)| ty);
                owns |= text || ty.is_some_and(|ty| !is_scalar(ty));
                text || ty.is_some_and(|ty| self.read_twice(ty))
            })
            && owns
    }

    pub(super) fn record_arms(&mut self, value: &mut Expr) {
        let ExprKind::Match {
            mode: MatchMode::Value,
            scrutinee,
            arms,
        } = &value.kind
        else {
            return;
        };
        let Some((name, fields)) = arms.first().and_then(|arm| built(&arm.value)) else {
            return;
        };
        let same = arms.iter().all(|arm| {
            let named = built(&arm.value).is_some_and(|(other, own)| {
                let names = own.iter().map(|field| &field.name);
                other == name && names.eq(fields.iter().map(|field| &field.name))
            });
            arm.guard.is_none() && named
        });
        let read = self.certain(scrutinee);
        if !same
            || !self.scope.body
            || !self.split_record(name, fields)
            || !read.is_some_and(|ty| self.read_twice(&ty))
        {
            return;
        }
        let span = value.span;
        let ExprKind::Match {
            scrutinee, arms, ..
        } = take(value).kind
        else {
            return;
        };
        let mut statements = Vec::new();
        let matched = if settled(&scrutinee) {
            *scrutinee
        } else {
            self.parser.bind(*scrutinee, &mut statements)
        };
        let mut record: Option<Expr> = None;
        for mut arm in arms {
            bare(&mut arm.value);
            if record.is_none() {
                // The first arm gives the record its names; each value becomes
                // the `match` that the arms fill.
                let mut first = arm.value.clone();
                if let ExprKind::ConstructRecord { fields, .. } = &mut first.kind {
                    for field in fields {
                        field.value.kind = ExprKind::Match {
                            mode: MatchMode::Value,
                            scrutinee: Box::new(matched.clone()),
                            arms: Vec::new(),
                        };
                    }
                }
                record = Some(first);
            }
            let ExprKind::ConstructRecord { fields: own, .. } = arm.value.kind else {
                continue;
            };
            let Some(ExprKind::ConstructRecord { fields, .. }) =
                record.as_mut().map(|record| &mut record.kind)
            else {
                continue;
            };
            for (field, own) in fields.iter_mut().zip(own) {
                if let ExprKind::Match { arms, .. } = &mut field.value.kind {
                    arms.push(MatchArm {
                        pattern: arm.pattern.clone(),
                        guard: None,
                        value: own.value,
                        span: arm.span,
                    });
                }
            }
        }
        let Some(record) = record else {
            return;
        };
        *value = if statements.is_empty() {
            record
        } else {
            Expr {
                kind: ExprKind::Block {
                    statements,
                    tail: Box::new(record),
                },
                span,
            }
        };
    }
}
