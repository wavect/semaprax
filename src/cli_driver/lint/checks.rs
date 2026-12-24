//! What a condition establishes about text, for rules with sanitizers.
//!
//! A branch knows a binding, or a field of one, to be checked when the condition
//! performs one of the rule's checks on it, or passes it to a predicate that
//! does. Nothing else counts: a length, a prefix, a search or a character test
//! says too little about the whole text.
use super::rules::{At, Sanitizers};
use super::value::Path;
use semaprax::ast::{BinaryOp, UnaryOp};
use semaprax::hir::{
    PlaceProjection, ResolvedExpr, ResolvedExprKind, ResolvedMatchPattern, ValueId,
};
use std::collections::BTreeSet;

/// A binding and the fields from it to the checked text.
pub(super) type Places = BTreeSet<(ValueId, Path)>;

/// The places that are checked when a condition is true and when it is false.
/// `None` is an outcome the condition never has, so it checks everything.
#[derive(Clone)]
pub(super) struct Facts {
    pub(super) when_true: Option<Places>,
    pub(super) when_false: Option<Places>,
}

impl Facts {
    fn none() -> Self {
        Self {
            when_true: Some(BTreeSet::new()),
            when_false: Some(BTreeSet::new()),
        }
    }
}

/// Either side held, so what both establish is known.
fn either(left: Option<Places>, right: Option<Places>) -> Option<Places> {
    match (left, right) {
        (Some(left), Some(right)) => Some(left.intersection(&right).cloned().collect()),
        (known, None) | (None, known) => known,
    }
}

/// Both held, so what either establishes is known.
fn both(left: Option<Places>, right: Option<Places>) -> Option<Places> {
    let (mut left, right) = (left?, right?);
    left.extend(right);
    Some(left)
}

/// The place whose whole text `expr` is, also through a view or a copy.
pub(super) fn text_root(expr: &ResolvedExpr) -> Option<(ValueId, Path)> {
    use ResolvedExprKind as E;
    match &expr.kind {
        E::Place(place) | E::BorrowPlace { place, .. } => {
            let fields = place.projections.iter().map(|projection| {
                let (PlaceProjection::Field(field) | PlaceProjection::VariantField { field, .. }) =
                    projection;
                field.clone()
            });
            Some((place.root.clone(), fields.collect()))
        }
        E::Project { base, field } => {
            let (root, mut path) = text_root(base)?;
            path.push(field.clone());
            Some((root, path))
        }
        E::Block { statements, tail } if statements.is_empty() => text_root(tail),
        E::Call { callee, args, .. } => match (callee.as_str(), args.as_slice()) {
            (
                "core.string.as-str"
                | "core.str.as-bytes"
                | "core.string.from_str"
                | "core.bytes.as-slice"
                | "core.bytes.copy",
                [text],
            ) => text_root(text),
            _ => None,
        },
        _ => None,
    }
}

fn literal(expr: &ResolvedExpr) -> bool {
    use ResolvedExprKind as E;
    match &expr.kind {
        E::String(_) | E::BorrowedUtf8Literal(_) | E::Char(_) => true,
        E::Block { statements, tail } if statements.is_empty() => literal(tail),
        E::Call { callee, args, .. } => match (callee.as_str(), args.as_slice()) {
            ("core.string.as-str" | "core.str.as-bytes" | "core.string.from_str", [text]) => {
                literal(text)
            }
            _ => false,
        },
        _ => false,
    }
}

/// `predicate` names the arguments that a call to a module function checks
/// when it returns true.
pub(super) fn facts(
    expr: &ResolvedExpr,
    sanitizers: &Sanitizers,
    predicate: &dyn Fn(&ResolvedExpr) -> Vec<usize>,
) -> Facts {
    use ResolvedExprKind as E;
    let facts = |expr: &ResolvedExpr| facts(expr, sanitizers, predicate);
    match &expr.kind {
        E::Bool(value) => Facts {
            when_true: value.then(BTreeSet::new),
            when_false: (!value).then(BTreeSet::new),
        },
        E::Unary {
            op: UnaryOp::Not,
            value,
        } => {
            let inner = facts(value);
            Facts {
                when_true: inner.when_false,
                when_false: inner.when_true,
            }
        }
        E::Binary { op, left, right } => match op {
            BinaryOp::Eq | BinaryOp::Ne if sanitizers.comparison => {
                let root = if literal(right) {
                    text_root(left)
                } else if literal(left) {
                    text_root(right)
                } else {
                    None
                };
                let (equal, differs) = (root.into_iter().collect(), Places::new());
                let (when_true, when_false) = if *op == BinaryOp::Eq {
                    (equal, differs)
                } else {
                    (differs, equal)
                };
                Facts {
                    when_true: Some(when_true),
                    when_false: Some(when_false),
                }
            }
            BinaryOp::And | BinaryOp::Or => {
                let (a, b) = (facts(left), facts(right));
                if *op == BinaryOp::And {
                    Facts {
                        when_false: either(a.when_false, both(a.when_true.clone(), b.when_false)),
                        when_true: both(a.when_true, b.when_true),
                    }
                } else {
                    Facts {
                        when_true: either(a.when_true, both(a.when_false.clone(), b.when_true)),
                        when_false: both(a.when_false, b.when_false),
                    }
                }
            }
            _ => Facts::none(),
        },
        E::If {
            condition,
            then_branch,
            else_branch,
        } => {
            let test = facts(condition);
            let (yes, no) = (facts(then_branch), facts(else_branch));
            Facts {
                when_true: either(
                    both(test.when_true.clone(), yes.when_true),
                    both(test.when_false.clone(), no.when_true),
                ),
                when_false: either(
                    both(test.when_true, yes.when_false),
                    both(test.when_false, no.when_false),
                ),
            }
        }
        E::Block { tail, .. } => facts(tail),
        E::Call { callee, args, .. } => {
            let mut result = Facts::none();
            let member = sanitizers
                .membership
                .contains(&At::Function(callee.as_str()));
            result.when_true = Some(if member {
                args.get(1).and_then(text_root).into_iter().collect()
            } else {
                let proved = predicate(expr).into_iter();
                proved
                    .filter_map(|index| args.get(index).and_then(text_root))
                    .collect()
            });
            result
        }
        _ => Facts::none(),
    }
}

/// The text a `Some` arm has checked: `match string_to_i64(text)` proves that
/// `text` is a decimal number there.
pub(super) fn parsed(
    scrutinee: &ResolvedExpr,
    pattern: &ResolvedMatchPattern,
    sanitizers: &Sanitizers,
) -> Option<(ValueId, Path)> {
    let ResolvedExprKind::Call { callee, args, .. } = &scrutinee.kind else {
        return None;
    };
    let ResolvedMatchPattern::Variant { fields, .. } = pattern else {
        return None;
    };
    // `Option::Some` is the case that binds a payload.
    (sanitizers.parse.contains(&At::Function(callee.as_str())) && !fields.is_empty())
        .then(|| args.first().and_then(text_root))
        .flatten()
}
