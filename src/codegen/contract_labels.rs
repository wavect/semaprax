//! Source spellings of contract clauses, keyed by resolved expression identity.

use std::collections::HashMap;

use crate::ast::loop_invariants::{self, Step};
use crate::ast::{Program, TypeDeclarationKind};
use crate::hir::{ExpressionId, ResolvedProgram};

pub(super) fn contract_labels(
    program: &Program,
    resolved: &ResolvedProgram,
) -> HashMap<ExpressionId, String> {
    let mut labels = HashMap::new();
    // A class method is an ordinary resolved function declared in its class.
    let methods = program
        .types
        .iter()
        .filter_map(|declaration| match &declaration.kind {
            TypeDeclarationKind::Class { methods, .. } => Some(methods),
            _ => None,
        })
        .flatten();
    let sources = program
        .functions
        .iter()
        .chain(methods)
        .map(|function| (function.stable_id.as_str(), function))
        .collect::<HashMap<_, _>>();
    // A call of a quantifier is the quantifier of the author (#3076).
    let text = |clause: &crate::ast::Expr| crate::format::expr(clause, 0);
    let label =
        |clause: &crate::ast::Expr| crate::ast::quantifiers::expanded(program, text(clause), text);
    for function in &resolved.functions {
        let Some(source) = sources.get(function.id.as_str()) else {
            continue;
        };
        for (expression, source) in function.requires.iter().zip(&source.requires) {
            labels.insert(expression.id.clone(), label(source));
        }
        for (expression, source) in function.ensures.iter().zip(&source.ensures) {
            labels.insert(expression.id.clone(), label(source));
        }
    }
    // A loop check has the clause as its argument: `s >= 0 at entry`.
    for (check, clause) in loop_invariants::clauses(program) {
        let step = loop_invariants::check(&check.stable_id).map_or(Step::Pass, |check| check.step);
        let resolved = (resolved.functions.iter())
            .find(|function| function.id.as_str() == check.stable_id)
            .and_then(|function| function.requires.first());
        if let Some(expression) = resolved {
            let text = format!("{} {}", label(clause), step.text());
            labels.insert(expression.id.clone(), text);
        }
    }
    // A false `forall` is the false clause of its function for one index,
    // a `requires` or, for a quantifier in an `ensures`, an `ensures`.
    for each in &program.functions {
        let resolved = (resolved.functions.iter())
            .find(|function| function.id.as_str() == each.stable_id)
            .and_then(|function| function.requires.first().or(function.ensures.first()));
        if let (Some(expression), Some(text)) = (
            resolved,
            crate::ast::quantifiers::clause(program, each, text),
        ) {
            labels.insert(expression.id.clone(), text);
        }
    }
    // Record Invariants v1: the synthesized `Name#invariant` preconditions
    // are the record's own clauses, in declaration order.
    for declaration in &program.types {
        let identity = format!("{}#invariant", declaration.stable_id);
        if let Some(function) = resolved
            .functions
            .iter()
            .find(|function| function.id.as_str() == identity)
        {
            for (expression, source) in function.requires.iter().zip(declaration.invariants()) {
                labels.insert(expression.id.clone(), crate::format::expr(source, 0));
            }
        }
    }
    for instance in &resolved.function_instances {
        let Some(source) = program
            .functions
            .iter()
            .find(|candidate| candidate.stable_id == instance.template.as_str())
        else {
            continue;
        };
        for (expression, source) in instance.function.requires.iter().zip(&source.requires) {
            labels.insert(expression.id.clone(), crate::format::expr(source, 0));
        }
        for (expression, source) in instance.function.ensures.iter().zip(&source.ensures) {
            labels.insert(expression.id.clone(), crate::format::expr(source, 0));
        }
    }
    labels
}
