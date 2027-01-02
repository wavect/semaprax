//! Where a refused closure is created, and which calls enter it.
//!
//! The persistent call index has no closures: it folds what a closure body
//! calls into the function that creates it. This module adds the calls that
//! enter a closure, where the checked program leaves only one target for them.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};

use super::routes::Calls;
use super::{path_to, Subject};
use crate::ast::Span;
use crate::hir::closure::closure_id;
use crate::hir::function_value::{invocation_candidates, walk, CallInventory};
use crate::hir::{
    DeclarationId, FunctionExecutionId, ResolvedExpr, ResolvedExprKind, ResolvedFunction,
    ResolvedProgram, ResolvedStatement, ValueId,
};

struct Site<'a> {
    /// The function, or the template of the instance, that creates the closure.
    parent: &'a DeclarationId,
    span: Span,
}

/// Every creation site by the identity of its lifted body.
pub(super) struct Closures<'a>(BTreeMap<DeclarationId, Site<'a>>);

type Callers = BTreeMap<DeclarationId, Option<DeclarationId>>;

impl<'a> Closures<'a> {
    pub(super) fn collect(program: &'a ResolvedProgram) -> Self {
        let functions = program.functions.iter().map(|item| (&item.id, item));
        let instances = program.function_instances.iter();
        let mut sites = BTreeMap::new();
        for (parent, function) in
            functions.chain(instances.map(|item| (&item.template, &item.function)))
        {
            walk(function, |expression| {
                if matches!(expression.kind, ResolvedExprKind::Closure { .. }) {
                    let span = expression.span;
                    sites.insert(closure_id(&expression.id), Site { parent, span });
                }
            });
        }
        Self(sites)
    }

    /// Add to `calls` each call of a function value that can enter one closure
    /// and nothing else. `reached` has the functions that the entry reaches: a
    /// closure of another function never exists. Without an inventory no call is
    /// added, and the closures stay unknown.
    pub(super) fn link(&self, program: &ResolvedProgram, calls: &mut Calls, reached: &Callers) {
        if self.0.is_empty() {
            return;
        }
        let Ok(inventory) = CallInventory::new(program) else {
            return;
        };
        for (execution, function) in inventory.executions() {
            let caller = match &execution {
                FunctionExecutionId::Monomorphic(id) => id,
                FunctionExecutionId::Generic(id) => {
                    let mut instances = program.function_instances.iter();
                    match instances.find(|instance| instance.id == *id) {
                        Some(instance) => &instance.template,
                        None => continue,
                    }
                }
            };
            let bound = bound(function);
            walk(function, |expression| {
                if let ResolvedExprKind::Invoke { callable, .. } = &expression.kind {
                    if let Some(closure) = self.target(program, callable, &bound, reached) {
                        calls.add(caller, &closure);
                    }
                }
            });
        }
    }

    fn target(
        &self,
        program: &ResolvedProgram,
        callable: &ResolvedExpr,
        bound: &BTreeMap<&ValueId, DeclarationId>,
        reached: &Callers,
    ) -> Option<DeclarationId> {
        if let ResolvedExprKind::Place(place) = &callable.kind {
            if let Some(closure) = bound.get(&place.root) {
                return Some(closure.clone());
            }
        }
        let candidates = invocation_candidates(program, callable).ok()?;
        let mut candidates = candidates.into_iter().map(DeclarationId::new).filter(|id| {
            let site = self.0.get(id);
            site.is_none_or(|site| reached.contains_key(site.parent))
        });
        let only = candidates.next()?;
        (candidates.next().is_none() && self.0.contains_key(&only)).then_some(only)
    }

    /// Whether the entry reaches the body of `closure`, if that is a closure.
    pub(super) fn reach(&self, closure: &DeclarationId, callers: &Callers) -> Option<&'static str> {
        let site = self.0.get(closure)?;
        Some(if !callers.contains_key(site.parent) {
            "unreached"
        } else if callers.contains_key(closure) {
            "entry"
        } else {
            "unknown"
        })
    }

    /// The closure that a refusal of `id` at `span` is about: `id` itself, or the
    /// innermost one that the function `id` creates around `span`.
    pub(super) fn describe(
        &self,
        subject: &Subject<'_>,
        id: &DeclarationId,
        span: Option<Span>,
        callers: &Callers,
    ) -> Option<Value> {
        let (closure, site, refused) = match self.0.get_key_value(id) {
            Some((closure, site)) => (closure, site, "body"),
            None => {
                let span = span?;
                let (closure, site) = self
                    .0
                    .iter()
                    .filter(|(_, site)| {
                        site.parent == id
                            && site.span.start <= span.start
                            && span.end <= site.span.end
                    })
                    .min_by_key(|(_, site)| site.span.end - site.span.start)?;
                let whole = (site.span.start, site.span.end) == (span.start, span.end);
                (closure, site, if whole { "construction" } else { "body" })
            }
        };
        Some(json!({
            "id": closure.as_str(),
            "parent": site.parent.as_str(),
            "created": subject.place(site.span),
            "refused": refused,
            "construction": path_to(callers, site.parent),
            "reach": self.reach(closure, callers),
            "application": path_to(callers, closure),
        }))
    }
}

/// The local names of `function` that always hold the closure they start with.
fn bound(function: &ResolvedFunction) -> BTreeMap<&ValueId, DeclarationId> {
    let mut bound = BTreeMap::new();
    let mut assigned = BTreeSet::new();
    walk(function, |expression| {
        let ResolvedExprKind::Block { statements, .. } = &expression.kind else {
            return;
        };
        for statement in statements {
            match statement {
                ResolvedStatement::Let { binding, value, .. }
                    if matches!(value.kind, ResolvedExprKind::Closure { .. }) =>
                {
                    bound.insert(&binding.id, closure_id(&value.id));
                }
                ResolvedStatement::Assign { binding, .. } => {
                    assigned.insert(&binding.id);
                }
                _ => {}
            }
        }
    });
    bound.retain(|id, _| !assigned.contains(id));
    bound
}
