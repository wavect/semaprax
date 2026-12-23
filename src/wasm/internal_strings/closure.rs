//! The functions that one selection lowers.
use super::error;
use crate::call_index::{PersistentCallIndex, PersistentCallableKind};
use crate::diagnostic::Diagnostic;
use crate::hir::{
    visit_resolved_calls, DeclarationId, FunctionExecutionId, ResolvedFunction, ResolvedProgram,
};
use std::collections::{BTreeMap, BTreeSet, HashMap};

const MAX_FUNCTIONS: usize = 256;

/// Every reachable function with the functions it calls. A generic function
/// enters as its checked instances: each has concrete types and its own cleanup
/// plan, so stack, owner and import limits count it like an authored function.
#[derive(Debug, Default)]
pub(in crate::wasm) struct Closure(BTreeMap<FunctionExecutionId, BTreeSet<FunctionExecutionId>>);

impl Closure {
    pub(super) fn reach<'a>(
        program: &ResolvedProgram,
        roots: impl Iterator<Item = &'a DeclarationId>,
    ) -> Result<Self, Diagnostic> {
        let calls = PersistentCallIndex::build(program)?;
        let instances = (program.function_instances.iter())
            .map(|instance| (&instance.id, &instance.function))
            .collect::<HashMap<_, _>>();
        let authored = (program.functions.iter())
            .map(|function| (&function.id, function))
            .collect::<HashMap<_, _>>();
        let absent = || error("standalone String callee is absent");
        let mut reached = BTreeMap::new();
        let mut pending = roots
            .map(|id| FunctionExecutionId::Monomorphic(id.clone()))
            .collect::<Vec<_>>();
        while let Some(id) = pending.pop() {
            if reached.contains_key(&id) {
                continue;
            }
            if reached.len() == MAX_FUNCTIONS {
                return Err(error("standalone String closure exceeds 256 functions"));
            }
            let mut callees = BTreeSet::new();
            let function = match &id {
                FunctionExecutionId::Monomorphic(id) => {
                    // The call index names a template at a generic call.
                    let indexed = calls.calls_by_owner().get(id).ok_or_else(absent)?;
                    callees.extend(
                        (indexed.iter())
                            .filter(|id| calls.kind(id) == Some(PersistentCallableKind::Function))
                            .map(|id| FunctionExecutionId::Monomorphic(id.clone())),
                    );
                    authored.get(id)
                }
                FunctionExecutionId::Generic(id) => instances.get(id),
            }
            .copied()
            .ok_or_else(absent)?;
            for expression in (function.requires.iter())
                .chain(std::iter::once(&function.body))
                .chain(&function.ensures)
            {
                visit_resolved_calls(expression, &mut |callee, instance, _| {
                    if let Some(instance) = instance {
                        callees.insert(FunctionExecutionId::Generic(instance.clone()));
                    } else if authored.contains_key(callee) {
                        callees.insert(FunctionExecutionId::Monomorphic(callee.clone()));
                    }
                });
            }
            pending.extend(callees.iter().cloned());
            reached.insert(id, callees);
        }
        Ok(Self(reached))
    }

    pub(super) fn contains_instance(&self, instance: &crate::hir::FunctionInstanceId) -> bool {
        self.0
            .contains_key(&FunctionExecutionId::Generic(instance.clone()))
    }

    pub(in crate::wasm) fn calls(
        &self,
    ) -> &BTreeMap<FunctionExecutionId, BTreeSet<FunctionExecutionId>> {
        &self.0
    }

    /// The selected functions in program order, instances last.
    pub(in crate::wasm) fn functions<'a>(
        &'a self,
        program: &'a ResolvedProgram,
    ) -> impl Iterator<Item = &'a ResolvedFunction> + Clone {
        let authored = program.functions.iter().filter(|function| {
            self.0
                .contains_key(&FunctionExecutionId::Monomorphic(function.id.clone()))
        });
        let instances = (program.function_instances.iter())
            .filter(|instance| self.contains_instance(&instance.id))
            .map(|instance| &instance.function);
        authored.chain(instances)
    }
}

#[cfg(test)]
impl Closure {
    /// Authored functions without their calls, to render a runtime alone.
    pub(super) fn authored(ids: impl IntoIterator<Item = DeclarationId>) -> Self {
        let entry = |id| (FunctionExecutionId::Monomorphic(id), BTreeSet::new());
        Self(ids.into_iter().map(entry).collect())
    }

    pub(super) fn contains(&self, id: &DeclarationId) -> bool {
        self.0
            .contains_key(&FunctionExecutionId::Monomorphic(id.clone()))
    }
}
