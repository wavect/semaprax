//! `Result<i64, string>` and `Option<string>` built in the arms of a by-value
//! `match` or `if let`.
//!
//! This is parse-level sugar for the form the `SPX-T258` help names. Where a
//! declared type that carries `string` reaches a by-value `match` whose every
//! arm ends in a prelude constructor,
//! `if let Some(n) = string_to_i64(text) { Ok(n) } else { Err("bad") }`,
//! the arms select a number and a plain `if` builds the value:
//!
//! ```text
//! let _if1 = string_to_i64(text);
//! let _if2 = match _if1 { Option::Some { value: n } => 0, _ => 1, };
//! if _if2 == 0 { Result<i64, string>::Ok { value: match _if1 { Option::Some { value: n } => n, _ => 0, } } }
//! else { Result<i64, string>::Err { error: "bad" } }
//! ```
//!
//! The scrutinee is evaluated once, guards run once and in order, and only the
//! selected arm's payload is evaluated: a payload `match` repeats the arm's
//! pattern without its guard, beside the other arms' cases, which yield the
//! zero of the payload type and are never selected. Statements of a block arm move into
//! that payload arm. Every later stage sees matches that yield scalars or
//! `string` and an `if` that builds the owned value, which they already admit;
//! canonical text prints this form. Only a declared type supplies the payload
//! types, exactly as for the constructor shorthand, so nothing is inferred and
//! a `match` whose type carries no `string` is untouched. An arm that ends in
//! anything but a constructor of the declared type keeps `SPX-T258`, unless
//! the `match` takes an `Option` of a scalar apart (`paths`).

use crate::ast::{
    BinaryOp, Expr, ExprKind, LetSyntax, MatchArm, MatchMode, MatchPattern, Span, Statement, Type,
};

use super::Parser;

mod copy_try;
mod paths;

pub(super) use paths::unused;

/// The payload type of a prelude case of `Option` or `Result`.
fn payload_type<'a>(case_name: &str, arguments: &'a [Type]) -> Option<Option<&'a Type>> {
    match (case_name, arguments) {
        ("None", [_]) => Some(None),
        ("Some", [value]) | ("Ok", [value, _]) => Some(Some(value)),
        ("Err", [_, error]) => Some(Some(error)),
        _ => None,
    }
}

/// The value a payload arm that is never selected yields.
fn zero(ty: &Type, span: Span) -> Option<Expr> {
    let kind = match ty {
        Type::I64 => ExprKind::Int(0),
        Type::F64 => ExprKind::Float64(0f64.to_bits()),
        Type::Bool => ExprKind::Bool(false),
        Type::Usize => ExprKind::Usize(0),
        Type::U8 => ExprKind::Uint8(0),
        Type::String => ExprKind::String(String::new()),
        _ => return None,
    };
    Some(Expr { kind, span })
}

/// Whether two patterns name the same case or the same literal.
fn same_case(left: &MatchPattern, right: &MatchPattern) -> bool {
    match (left, right) {
        (
            MatchPattern::Variant {
                type_name,
                case_name,
                ..
            },
            MatchPattern::Variant {
                type_name: other_type,
                case_name: other_case,
                ..
            },
        ) => type_name == other_type && case_name == other_case,
        (MatchPattern::Literal { value, .. }, MatchPattern::Literal { value: other, .. }) => {
            value == other
        }
        _ => false,
    }
}

/// The patterns that complete a payload `match` after the pattern of arm
/// `index`: the cases the other arms name, once each, up to the first
/// catch-all. The arms were exhaustive, so these are too, and none repeats a
/// case, so none is unreachable.
fn remaining(patterns: &[MatchPattern], index: usize, span: Span) -> Vec<MatchPattern> {
    let own = &patterns[index];
    if matches!(
        own,
        MatchPattern::Binding { .. } | MatchPattern::Record { .. } | MatchPattern::Wildcard { .. }
    ) {
        return Vec::new();
    }
    let mut rest: Vec<MatchPattern> = Vec::new();
    for (other_index, other) in patterns.iter().enumerate() {
        if other_index == index {
            continue;
        }
        if matches!(
            other,
            MatchPattern::Binding { .. }
                | MatchPattern::Record { .. }
                | MatchPattern::Wildcard { .. }
        ) {
            rest.push(MatchPattern::Wildcard { span });
            break;
        }
        if same_case(own, other) || rest.iter().any(|seen| same_case(seen, other)) {
            continue;
        }
        rest.push(other.clone());
    }
    rest
}

/// The constructor an arm value ends in, below its blocks.
fn constructor(mut value: &Expr) -> &Expr {
    while let ExprKind::Block { tail, .. } = &value.kind {
        value = tail;
    }
    value
}

/// Whether a block of an arm value holds statements.
fn has_statements(mut value: &Expr) -> bool {
    while let ExprKind::Block { statements, tail } = &value.kind {
        if !statements.is_empty() {
            return true;
        }
        value = tail;
    }
    false
}

/// The `if` that is the whole value of an arm, below blocks without
/// statements: `P => if c { Ok(a) } else { Err(b) }` (#3058).
fn choice(mut value: &Expr) -> Option<(&Expr, &Expr)> {
    while let ExprKind::Block { statements, tail } = &value.kind {
        if !statements.is_empty() {
            return None;
        }
        value = tail;
    }
    match &value.kind {
        ExprKind::If {
            then_branch,
            else_branch,
            ..
        } => Some((then_branch, else_branch)),
        _ => None,
    }
}

/// Whether an arm value ends in what `built` admits: itself, or the branches
/// of an `if` and of the `if`s in its `else`.
fn ends_built(value: &Expr, built: &dyn Fn(&Expr) -> bool) -> bool {
    match choice(value) {
        Some((then, otherwise)) => built(then) && ends_built(otherwise, built),
        None => built(value),
    }
}

/// `P => if c { a } else { b }` as `P if c => a` and `P => b`, so the
/// condition is read once, where the arm is selected. An arm with a guard of
/// its own stays as it is.
fn guarded(arm: MatchArm, arms: &mut Vec<MatchArm>) {
    if arm.guard.is_some() || choice(&arm.value).is_none() {
        arms.push(arm);
        return;
    }
    let MatchArm {
        pattern,
        value,
        span,
        ..
    } = arm;
    let mut value = value;
    while let ExprKind::Block { tail, .. } = value.kind {
        value = *tail;
    }
    let ExprKind::If {
        condition,
        then_branch,
        else_branch,
    } = value.kind
    else {
        unreachable!("an `if` was found above");
    };
    arms.push(MatchArm {
        pattern: pattern.clone(),
        guard: Some(condition),
        value: *then_branch,
        span,
    });
    let rest = MatchArm {
        pattern,
        guard: None,
        value: *else_branch,
        span,
    };
    guarded(rest, arms);
}

fn block(statements: Vec<Statement>, tail: Expr, span: Span) -> Expr {
    Expr {
        kind: ExprKind::Block {
            statements,
            tail: Box::new(tail),
        },
        span,
    }
}

fn variable(name: &str, span: Span) -> Expr {
    Expr {
        kind: ExprKind::Var(name.to_owned()),
        span,
    }
}

impl Parser {
    /// Rewrite the by-value matches in the tail positions of `root` whose arms
    /// build the owned prelude type `type_name<arguments>`.
    pub(super) fn split_owned_arms(
        &mut self,
        root: &mut Expr,
        type_name: &str,
        arguments: &[Type],
    ) {
        let selects = matches!(type_name, "Option" | "Result")
            && arguments.contains(&Type::String)
            && (arguments.iter()).all(|argument| zero(argument, root.span).is_some());
        if !selects && !paths::owns(type_name, arguments) {
            return;
        }
        let outcome = matches!(type_name, "Option" | "Result");
        let builds = |value: &Expr| selects && Self::builds_owned_arms(value, type_name, arguments);
        let mut pending = vec![root];
        while let Some(value) = pending.pop() {
            if builds(value) {
                let span = value.span;
                let (statements, built) = self.owned_arm_choice(value, arguments);
                *value = block(statements, built, span);
                continue;
            }
            if let Some(statements) = self.choose_path(value, outcome) {
                let span = value.span;
                let built = std::mem::replace(&mut value.kind, ExprKind::Bool(false));
                *value = block(statements, Expr { kind: built, span }, span);
            }
            match &mut value.kind {
                ExprKind::Block { statements, tail } => {
                    if builds(tail) {
                        // The bindings join the block the `match` ends.
                        let (bindings, built) = self.owned_arm_choice(tail, arguments);
                        statements.extend(bindings);
                        **tail = built;
                    } else {
                        if let Some(bindings) = self.choose_path(tail, outcome) {
                            statements.extend(bindings);
                        }
                        pending.push(tail);
                    }
                }
                ExprKind::If {
                    then_branch,
                    else_branch,
                    ..
                } => {
                    pending.push(then_branch);
                    pending.push(else_branch);
                }
                ExprKind::Match { arms, .. } => {
                    pending.extend(arms.iter_mut().map(|arm| &mut arm.value));
                }
                _ => {}
            }
        }
    }

    /// Whether `value` is a by-value `match` whose every arm ends in a prelude
    /// constructor of the declared type.
    fn builds_owned_arms(value: &Expr, type_name: &str, arguments: &[Type]) -> bool {
        let ExprKind::Match {
            mode: MatchMode::Value,
            arms,
            ..
        } = &value.kind
        else {
            return false;
        };
        let built = |value: &Expr| {
            let ExprKind::ConstructVariant {
                type_name: name,
                type_arguments,
                case_name,
                fields,
                ..
            } = &constructor(value).kind
            else {
                return false;
            };
            if name != type_name || type_arguments != arguments {
                return false;
            }
            match payload_type(case_name, arguments) {
                // A case without a payload has no arm to move statements to.
                Some(None) => fields.is_empty() && !has_statements(value),
                Some(Some(_)) => fields.len() == 1,
                None => false,
            }
        };
        !arms.is_empty()
            && arms.iter().all(|arm| match arm.guard {
                Some(_) => built(&arm.value),
                // `P => if c { Ok(a) } else { Err(b) }` is two guarded arms.
                None => ends_built(&arm.value, &built),
            })
    }

    /// The bindings and the `if` chain that replace the `match` in `value`,
    /// which `builds_owned_arms` admitted.
    fn owned_arm_choice(&mut self, value: &mut Expr, arguments: &[Type]) -> (Vec<Statement>, Expr) {
        let span = value.span;
        let ExprKind::Match {
            scrutinee, arms, ..
        } = std::mem::replace(&mut value.kind, ExprKind::Bool(false))
        else {
            unreachable!("admitted above");
        };
        let mut statements = Vec::new();
        let bind = |parser: &mut Self, value: Expr| {
            let name = parser.discard_name();
            let statement = Statement::Let {
                syntax: LetSyntax::Authored,
                name: name.clone(),
                name_span: value.span,
                mutable: false,
                declared: None,
                span: value.span,
                value,
            };
            (name, statement)
        };
        // A named scrutinee is read again; any other is evaluated once.
        let subject_span = scrutinee.span;
        let named = match &scrutinee.kind {
            ExprKind::Var(name) => Some(name.clone()),
            _ => None,
        };
        let subject = match named {
            Some(name) => name,
            None => {
                let (name, statement) = bind(self, *scrutinee);
                statements.push(statement);
                name
            }
        };
        let arms = arms.into_iter().fold(Vec::new(), |mut arms, arm| {
            guarded(arm, &mut arms);
            arms
        });
        let patterns: Vec<MatchPattern> = arms.iter().map(|arm| arm.pattern.clone()).collect();
        let mut selectors = Vec::with_capacity(arms.len());
        let mut built = Vec::with_capacity(arms.len());
        for (index, arm) in arms.into_iter().enumerate() {
            let MatchArm {
                pattern,
                guard,
                value,
                span: arm_span,
            } = arm;
            let value_span = value.span;
            // The arm's statements, then its constructor.
            let mut moved = Vec::new();
            let mut tail = value;
            while let ExprKind::Block {
                statements,
                tail: inner,
            } = tail.kind
            {
                moved.extend(statements);
                tail = *inner;
            }
            let mut construct = tail;
            if let ExprKind::ConstructVariant {
                case_name, fields, ..
            } = &mut construct.kind
            {
                if let (Some(field), Some(Some(ty))) =
                    (fields.first_mut(), payload_type(case_name, arguments))
                {
                    let payload =
                        std::mem::replace(&mut field.value, variable(&subject, subject_span));
                    let payload_span = payload.span;
                    let payload = if moved.is_empty() {
                        payload
                    } else {
                        block(std::mem::take(&mut moved), payload, payload_span)
                    };
                    field.value = match &pattern {
                        // No binding to restore.
                        MatchPattern::Wildcard { .. } => payload,
                        _ => {
                            let mut payload_arms = vec![MatchArm {
                                pattern: pattern.clone(),
                                guard: None,
                                value: payload,
                                span: arm_span,
                            }];
                            for rest in remaining(&patterns, index, payload_span) {
                                payload_arms.push(MatchArm {
                                    pattern: rest,
                                    guard: None,
                                    value: zero(ty, payload_span).expect("checked payload type"),
                                    span: payload_span,
                                });
                            }
                            Expr {
                                kind: ExprKind::Match {
                                    mode: MatchMode::Value,
                                    scrutinee: Box::new(variable(&subject, subject_span)),
                                    arms: payload_arms,
                                },
                                span: payload_span,
                            }
                        }
                    };
                }
            }
            built.push(block(Vec::new(), construct, value_span));
            selectors.push(MatchArm {
                pattern,
                guard,
                value: Expr {
                    kind: ExprKind::Int(index as i64),
                    span: value_span,
                },
                span: arm_span,
            });
        }
        let (selector, statement) = bind(
            self,
            Expr {
                kind: ExprKind::Match {
                    mode: MatchMode::Value,
                    scrutinee: Box::new(variable(&subject, subject_span)),
                    arms: selectors,
                },
                span,
            },
        );
        statements.push(statement);
        // The last arm needs no test: the selector names one arm.
        let mut chain = built.pop().expect("at least one arm");
        let mut index = built.len();
        while let Some(then_branch) = built.pop() {
            index -= 1;
            let condition = Expr {
                kind: ExprKind::Binary {
                    op: BinaryOp::Eq,
                    left: Box::new(variable(&selector, span)),
                    right: Box::new(Expr {
                        kind: ExprKind::Int(index as i64),
                        span,
                    }),
                },
                span,
            };
            let conditional = Expr {
                kind: ExprKind::If {
                    condition: Box::new(condition),
                    then_branch: Box::new(then_branch),
                    else_branch: Box::new(chain),
                },
                span,
            };
            chain = if built.is_empty() {
                conditional
            } else {
                block(Vec::new(), conditional, span)
            };
        }
        (statements, chain)
    }
}
