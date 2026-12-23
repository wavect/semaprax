//! What a condition establishes about text, for `SPX-LINT013`.
//!
//! A branch knows a binding to be checked when the condition compares it with a
//! literal, finds it in a map or set, or passes it to a predicate of the module
//! that does one of these. Nothing else counts: a length, a prefix, a search or
//! a character test says too little about the whole text.
use semaprax::ast::{BinaryOp, UnaryOp};
use semaprax::hir::{ResolvedExpr, ResolvedExprKind, ResolvedMatchPattern, ValueId};
use std::collections::BTreeSet;

/// The bindings that are checked when a condition is true and when it is false.
/// `None` is an outcome the condition never has, so it checks everything.
#[derive(Clone)]
pub(super) struct Facts {
    pub(super) when_true: Option<BTreeSet<ValueId>>,
    pub(super) when_false: Option<BTreeSet<ValueId>>,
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
fn either(
    left: Option<BTreeSet<ValueId>>,
    right: Option<BTreeSet<ValueId>>,
) -> Option<BTreeSet<ValueId>> {
    match (left, right) {
        (Some(left), Some(right)) => Some(left.intersection(&right).cloned().collect()),
        (known, None) | (None, known) => known,
    }
}

/// Both held, so what either establishes is known.
fn both(
    left: Option<BTreeSet<ValueId>>,
    right: Option<BTreeSet<ValueId>>,
) -> Option<BTreeSet<ValueId>> {
    let (mut left, right) = (left?, right?);
    left.extend(right);
    Some(left)
}

/// The binding whose whole text `expr` is, also through a view or a copy.
pub(super) fn text_root(expr: &ResolvedExpr) -> Option<&ValueId> {
    use ResolvedExprKind as E;
    match &expr.kind {
        E::Place(place) | E::BorrowPlace { place, .. } => {
            place.projections.is_empty().then_some(&place.root)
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
pub(super) fn facts(expr: &ResolvedExpr, predicate: &dyn Fn(&ResolvedExpr) -> Vec<usize>) -> Facts {
    use ResolvedExprKind as E;
    let checked =
        |root: Option<&ValueId>| -> BTreeSet<ValueId> { root.cloned().into_iter().collect() };
    match &expr.kind {
        E::Bool(value) => Facts {
            when_true: value.then(BTreeSet::new),
            when_false: (!value).then(BTreeSet::new),
        },
        E::Unary {
            op: UnaryOp::Not,
            value,
        } => {
            let inner = facts(value, predicate);
            Facts {
                when_true: inner.when_false,
                when_false: inner.when_true,
            }
        }
        E::Binary { op, left, right } => match op {
            BinaryOp::Eq | BinaryOp::Ne => {
                let root = if literal(right) {
                    text_root(left)
                } else if literal(left) {
                    text_root(right)
                } else {
                    None
                };
                let (equal, differs) = (checked(root), BTreeSet::new());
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
                let (a, b) = (facts(left, predicate), facts(right, predicate));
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
            let test = facts(condition, predicate);
            let (yes, no) = (facts(then_branch, predicate), facts(else_branch, predicate));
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
        E::Block { tail, .. } => facts(tail, predicate),
        E::Call { callee, args, .. } => {
            let mut result = Facts::none();
            let name = callee.as_str();
            // Membership in a map or a set: the key is the second operand.
            if name.starts_with("core.")
                && (name.ends_with(".has") || name.contains(".has."))
                && args.len() == 2
            {
                result.when_true = Some(checked(text_root(&args[1])));
            } else {
                let proved = predicate(expr);
                result.when_true = Some(
                    proved
                        .into_iter()
                        .filter_map(|index| args.get(index).and_then(text_root))
                        .cloned()
                        .collect(),
                );
            }
            result
        }
        _ => Facts::none(),
    }
}

/// The binding a `Some` arm has checked: `match string_to_i64(text)` proves
/// that `text` is a decimal number there.
pub(super) fn parsed<'a>(
    scrutinee: &'a ResolvedExpr,
    pattern: &ResolvedMatchPattern,
) -> Option<&'a ValueId> {
    let ResolvedExprKind::Call { callee, args, .. } = &scrutinee.kind else {
        return None;
    };
    let ResolvedMatchPattern::Variant { fields, .. } = pattern else {
        return None;
    };
    // `Option::Some` is the case that binds a payload.
    (callee.as_str() == "core.string.to_i64" && !fields.is_empty())
        .then(|| args.first().and_then(text_root))
        .flatten()
}
