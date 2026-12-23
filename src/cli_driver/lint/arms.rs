//! SPX-LINT015: a `match` arm over integers, characters or booleans that the
//! arms above it leave nothing to match.
use super::values::{region, Region, Set};
use super::{checked_functions, location, Advice, CheckedModule, Program, Rule};
use semaprax::ast::{Expr, ExprKind};
use semaprax::hir::{self, PatternValue, Place, ResolvedExprKind, ResolvedMatchPattern as P};
use std::collections::BTreeMap;

pub(super) fn collect(program: &Program, checked: &CheckedModule<'_>, found: &mut Vec<Advice>) {
    for (function, checked) in checked_functions(program, checked) {
        // Only the authored tree knows where a pattern stands.
        let mut patterns = BTreeMap::new();
        function.body.visit_all_nodes(&mut |expr: &Expr| {
            if let ExprKind::Match { arms, .. } = &expr.kind {
                for arm in arms {
                    patterns.insert(location(arm.span), arm.pattern.span());
                }
            }
        });
        hir::function_value::walk(checked, |expr| {
            let ResolvedExprKind::Match {
                scrutinee, arms, ..
            } = &expr.kind
            else {
                return;
            };
            let Some(all) = Set::of(&scrutinee.ty) else {
                return;
            };
            let mut covered = Set::empty();
            for (index, arm) in arms.iter().enumerate() {
                let whole = |guard: Option<&hir::ResolvedExpr>, binding: Option<&Place>| match (
                    guard, binding,
                ) {
                    (None, _) => Region {
                        may: all.clone(),
                        must: all.clone(),
                    },
                    (Some(guard), Some(place)) => region(guard, place, &all),
                    (Some(_), None) => Region {
                        may: all.clone(),
                        must: Set::empty(),
                    },
                };
                let guard = arm.guard.as_deref();
                let matches = match &arm.pattern {
                    P::Wildcard => whole(guard, None),
                    P::Binding(binding) => {
                        let place = Place {
                            root: binding.id.clone(),
                            projections: Vec::new(),
                        };
                        whole(guard, Some(&place))
                    }
                    P::Literal(_) | P::Or(_) => {
                        let mut named = Set::empty();
                        if !literals(&arm.pattern, &mut named) {
                            return;
                        }
                        let must = if guard.is_none() {
                            named.clone()
                        } else {
                            Set::empty()
                        };
                        Region { may: named, must }
                    }
                    _ => return,
                };
                // The language requires a final arm for every value, also when
                // the arms above it already name them all.
                let required = index + 1 == arms.len()
                    && guard.is_none()
                    && matches!(arm.pattern, P::Wildcard | P::Binding(_));
                if !required && matches.may.within(&covered) {
                    if let Some(span) = patterns.get(&location(arm.span)) {
                        let message = if matches.may.is_empty() {
                            "this arm never matches: no value satisfies its guard"
                        } else {
                            "this arm never matches: the arms above it match every value it names"
                        };
                        found.push(Advice {
                            rule: Rule::Arm,
                            span: *span,
                            subject: "arm".into(),
                            message: message.into(),
                            help: "remove the arm, move it up, or correct its values".into(),
                        });
                    }
                }
                covered = covered.union(&matches.must);
            }
        });
    }
}

fn literals(pattern: &P, named: &mut Set) -> bool {
    match pattern {
        P::Literal(value) => {
            let value = match *value {
                PatternValue::Int(value) => value.into(),
                PatternValue::Int32(value) => value.into(),
                PatternValue::Uint8(value) => value.into(),
                PatternValue::Usize(value) => value.into(),
                PatternValue::Char(value) => value.into(),
                PatternValue::Bool(value) => value.into(),
            };
            *named = named.union(&Set::point(value));
            true
        }
        P::Or(alternatives) => alternatives.iter().all(|one| literals(one, named)),
        _ => false,
    }
}
