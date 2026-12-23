//! SPX-LINT018: a loop whose condition nothing in its body can change, and a
//! function without effects that calls itself with the arguments it received.
//! A declared `decreases` measure decides instead, in `measure`.
use super::unread::{copied, Functions};
use super::{
    checked_functions, location, measure, scalar_literal, Advice, CheckedModule, Program, Rule,
};
use semaprax::ast::{measure as declared, Expr, ExprKind, Statement};
use semaprax::hir::{self, ResolvedExprKind as E};
use std::collections::BTreeSet;

pub(super) fn collect(
    program: &Program,
    checked: &CheckedModule<'_>,
    functions: &Functions<'_>,
    found: &mut Vec<Advice>,
) {
    let pairs = checked_functions(program, checked);
    measure::cycles(&pairs, found);
    for (function, checked) in pairs {
        measure::collect(function, checked, functions, found);
        let measured = declared::of(&function.body).is_some();
        // Calls that can only return or fail, and reads that copy a value.
        let mut calls = BTreeSet::new();
        let mut copies = BTreeSet::new();
        let effectless = checked.effects.is_empty()
            && checked.yields.is_none()
            && !checked.params.is_empty()
            && checked.params.iter().all(|param| copied(&param.ty));
        hir::function_value::walk(checked, |expr| match &expr.kind {
            E::Place(_) if copied(&expr.ty) => {
                copies.insert(location(expr.span));
            }
            E::Call { callee, args, .. } => {
                if functions.effectless(expr) {
                    calls.insert(location(expr.span));
                }
                let same = args.len() == checked.params.len()
                    && args.iter().zip(&checked.params).all(|(arg, param)| {
                        matches!(&arg.kind, E::Place(place)
                            if place.root == param.id && place.projections.is_empty())
                    });
                // A contract may not call its own function, so this is the body.
                if effectless && !measured && *callee == checked.id && same {
                    found.push(Advice {
                        rule: Rule::Endless,
                        span: expr.span,
                        subject: "recursion".into(),
                        message: format!(
                            "`{}` calls itself with the arguments it received, so this call never \
                             returns",
                            checked.name
                        ),
                        help: "pass a value that comes closer to the case without a call".into(),
                    });
                }
            }
            _ => {}
        });
        function.body.visit_all_nodes(&mut |expr| {
            let ExprKind::Block { statements, .. } = &expr.kind else {
                return;
            };
            for statement in statements {
                let Statement::While {
                    condition, body, ..
                } = statement
                else {
                    continue;
                };
                if declared::of(body).is_some() {
                    continue;
                }
                let Some(names) = read(condition, &calls, &copies) else {
                    continue;
                };
                // A constant condition is SPX-LINT016.
                let constant = found
                    .iter()
                    .any(|advice| location(advice.span) == location(condition.span));
                if !constant && !names.is_empty() && keeps(body, &names, &calls) {
                    let list: Vec<_> = names.iter().map(|name| format!("`{name}`")).collect();
                    found.push(Advice {
                        rule: Rule::Endless,
                        span: condition.span,
                        subject: "loop".into(),
                        message: format!(
                            "nothing in this loop changes {}, so the loop never ends once it runs",
                            list.join(" or ")
                        ),
                        help: "change a value of the condition in the body, or leave with `break`"
                            .into(),
                    });
                }
            }
        });
    }
}

type Locations = BTreeSet<super::Location>;

/// The names of a condition over copied values, or `None` for another one.
fn read(condition: &Expr, calls: &Locations, copies: &Locations) -> Option<BTreeSet<String>> {
    let mut names = BTreeSet::new();
    let mut known = true;
    condition.visit_all_nodes(&mut |expr| match &expr.kind {
        ExprKind::Var(name) => {
            known &= copies.contains(&location(expr.span));
            names.insert(name.clone());
        }
        ExprKind::Call { .. } => known &= calls.contains(&location(expr.span)),
        ExprKind::Unary { .. } | ExprKind::Binary { .. } => {}
        kind if scalar_literal(kind) => {}
        _ => known = false,
    });
    known.then_some(names)
}

/// The body neither changes one of the names, nor leaves the loop, nor acts
/// outside of it.
fn keeps(body: &Expr, names: &BTreeSet<String>, calls: &Locations) -> bool {
    let mut keeps = true;
    body.visit_all_nodes(&mut |expr| match &expr.kind {
        ExprKind::Block { statements, .. } => {
            for statement in statements {
                keeps &= match statement {
                    Statement::Let { .. } | Statement::While { .. } => true,
                    Statement::Assign { name, .. } => !names.contains(name),
                    _ => false,
                };
            }
        }
        ExprKind::Call { .. } => keeps &= calls.contains(&location(expr.span)),
        ExprKind::LexicalExit { .. }
        | ExprKind::Try { .. }
        | ExprKind::Yield { .. }
        | ExprKind::Closure { .. }
        | ExprKind::MethodCall { .. }
        | ExprKind::SuperMethod { .. } => keeps = false,
        _ => {}
    });
    keeps
}
