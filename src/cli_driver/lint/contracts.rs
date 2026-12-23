//! SPX-LINT017: a contract that says nothing about the function: an `ensures`
//! clause over parameters alone, or `requires` clauses that no value meets.
use super::values::{decided, places, region, Set};
use super::{
    checked_functions, location, scalar_literal, vacuous, Advice, CheckedModule, Program, Rule,
};
use semaprax::ast::{Expr, ExprKind, Function, Type};
use semaprax::hir::ResolvedExprKind;

pub(super) fn collect(program: &Program, checked: &CheckedModule<'_>, found: &mut Vec<Advice>) {
    // A clause that holds for every value is SPX-LINT012.
    let vacuous = vacuous::collect(program, checked);
    for (function, checked) in checked_functions(program, checked) {
        for clause in &function.ensures {
            if parameters_only(function, clause) && !vacuous.contains_key(&location(clause.span)) {
                found.push(Advice {
                    rule: Rule::Contract,
                    span: clause.span,
                    subject: "ensures".into(),
                    message: "this `ensures` clause does not mention `result`, so it promises \
                              nothing about what the function returns"
                        .into(),
                    help: "state the promise about `result`, or make the clause a `requires`"
                        .into(),
                });
            }
        }

        // The values that the clauses so far leave for each scalar.
        let mut left: Vec<(_, Set)> = Vec::new();
        for clause in &checked.requires {
            if matches!(clause.kind, ResolvedExprKind::Bool(_)) {
                continue;
            }
            let mut unmet = decided(clause) == Some(false);
            let mut reads = Vec::new();
            places(clause, &mut reads);
            for (place, ty) in reads {
                let Some(all) = Set::of(ty) else { continue };
                let may = region(clause, place, &all).may;
                if let Some((_, known)) = left.iter_mut().find(|(known, _)| *known == place) {
                    *known = known.intersect(&may);
                    unmet |= known.is_empty();
                } else {
                    unmet |= may.is_empty();
                    left.push((place, may));
                }
            }
            if unmet {
                found.push(Advice {
                    rule: Rule::Contract,
                    span: clause.span,
                    subject: "requires".into(),
                    message: "no argument meets the `requires` clauses up to this one, so every \
                              call fails"
                        .into(),
                    help: "correct the bounds of the clause".into(),
                });
                break;
            }
        }
    }
}

/// The clause reads at least one name, and only scalar parameters, which keep
/// their value throughout the body.
fn parameters_only(function: &Function, clause: &Expr) -> bool {
    let mut reads = 0;
    let mut known = true;
    clause.visit_all_nodes(&mut |expr| match &expr.kind {
        ExprKind::Var(name) => {
            reads += 1;
            known &= function
                .params
                .iter()
                .any(|param| param.name == *name && scalar(&param.ty));
        }
        ExprKind::Unary { .. } | ExprKind::Binary { .. } | ExprKind::Call { .. } => {}
        kind if scalar_literal(kind) => {}
        _ => known = false,
    });
    known && reads != 0
}

pub(super) fn scalar(ty: &Type) -> bool {
    matches!(
        ty,
        Type::I64
            | Type::I32
            | Type::U8
            | Type::Usize
            | Type::Bool
            | Type::Char
            | Type::F32
            | Type::F64
    )
}
