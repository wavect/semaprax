//! SPX-LINT020: a literal argument that a `requires` clause of the callee refuses.
use super::unread::Functions;
use super::vacuous::number;
use super::values::{places, region, Set};
use super::{checked_functions, Advice, CheckedModule, Program, Rule};
use semaprax::hir::{self, ResolvedExprKind as E};

pub(super) fn collect(
    program: &Program,
    checked: &CheckedModule<'_>,
    functions: &Functions<'_>,
    found: &mut Vec<Advice>,
) {
    for (function, checked) in checked_functions(program, checked) {
        hir::function_value::walk(checked, |expr| {
            let (E::Call { args, .. }, Some(callee)) = (&expr.kind, functions.called(expr)) else {
                return;
            };
            // A review binds a finding to the body of its function.
            let body = function.body.span;
            if expr.span.start < body.start || body.end < expr.span.end {
                return;
            }
            for (arg, param) in args.iter().zip(&callee.params) {
                let Some(value) = number(arg).map(Set::point) else {
                    continue;
                };
                let refused = callee.requires.iter().any(|clause| {
                    let mut reads = Vec::new();
                    places(clause, &mut reads);
                    let own =
                        |place: &hir::Place| place.root == param.id && place.projections.is_empty();
                    let read = reads.into_iter().find(|(place, _)| own(place));
                    read.and_then(|(place, ty)| Some((place, Set::of(ty)?)))
                        .is_some_and(|(place, all)| {
                            // A clause that no value meets is SPX-LINT017.
                            let may = region(clause, place, &all).may;
                            !may.is_empty() && !value.within(&may)
                        })
                });
                if refused {
                    found.push(Advice {
                        rule: Rule::Argument,
                        span: arg.span,
                        subject: callee.name.clone(),
                        message: format!(
                            "`{}` refuses this value for `{}` in a `requires` clause, so the call \
                             fails when it runs",
                            callee.name, param.name
                        ),
                        help: "pass a value that meets the clause".into(),
                    });
                }
            }
        });
    }
}
