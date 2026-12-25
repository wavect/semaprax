//! What each expression of a checked function refers to: a local value, a
//! function, or the value that an assignment writes.
//!
//! A value identity follows the position of its binding in the function and
//! holds no name, so a rename that keeps every meaning keeps this map.
use super::{callable, callables, loop_check, template, Callable};
use crate::hir::{self, ResolvedExpr, ResolvedExprKind, ResolvedProgram, ResolvedStatement};
use crate::project::ProjectRevision;
use std::collections::BTreeMap;

/// Function, expression and whether it is assigned, with the identity used.
pub(super) type Uses<'a> = BTreeMap<(&'a str, &'a str, bool), &'a str>;

pub(super) fn of_project(revision: &ProjectRevision) -> Uses<'_> {
    let modules = revision.semantic.image_modules().iter();
    uses(modules.flat_map(callables))
}

pub(super) fn of_program(program: &ResolvedProgram) -> Uses<'_> {
    let templates = program.function_templates.iter().map(template);
    uses(program.functions.iter().map(callable).chain(templates))
}

/// The value outside a closure that a captured value stands for.
fn outer<'a>(root: &'a hir::ValueId, captured: &BTreeMap<&'a str, &'a str>) -> &'a str {
    let root = root.as_str();
    captured.get(root).copied().unwrap_or(root)
}

fn uses<'a>(functions: impl Iterator<Item = Callable<'a>>) -> Uses<'a> {
    let mut uses = Uses::new();
    // The check of a loop invariant is no function of a source.
    let written = |function: &Callable| loop_check(function.id).is_none();
    for function in functions.filter(written) {
        // A rename may order the captures of a closure anew.
        let mut captured = BTreeMap::<&'a str, &'a str>::new();
        let mut pending: Vec<&'a ResolvedExpr> = vec![function.body];
        pending.extend(function.requires.iter().chain(function.ensures));
        while let Some(expression) = pending.pop() {
            let key = (function.id, expression.id.as_str(), false);
            match &expression.kind {
                ResolvedExprKind::Place(place) | ResolvedExprKind::BorrowPlace { place, .. } => {
                    uses.insert(key, outer(&place.root, &captured));
                }
                ResolvedExprKind::Call { callee, .. }
                | ResolvedExprKind::FunctionReference { target: callee } => {
                    uses.insert(key, callee.as_str());
                }
                ResolvedExprKind::Closure { captures, body, .. } => {
                    for capture in captures {
                        if let ResolvedExprKind::Place(place)
                        | ResolvedExprKind::BorrowPlace { place, .. } = &capture.value.kind
                        {
                            let root = outer(&place.root, &captured);
                            captured.insert(capture.binding.id.as_str(), root);
                        }
                    }
                    pending.push(body);
                    continue;
                }
                ResolvedExprKind::Block { statements, .. }
                | ResolvedExprKind::VecConstructor { statements, .. } => {
                    for statement in statements {
                        if let ResolvedStatement::Assign { binding, value, .. } = statement {
                            let key = (function.id, value.id.as_str(), true);
                            uses.insert(key, outer(&binding.id, &captured));
                        }
                    }
                }
                _ => {}
            }
            hir::push_resolved_expression_children_in_authored_order(expression, &mut pending);
        }
    }
    uses
}
