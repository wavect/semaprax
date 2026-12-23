//! Typed program authority for retained lexical exits outside the closed scalar
//! family: a `return` beside a call, a `match`, a record or an import.
//!
//! The retained modules are linked again into one validated program, which
//! derives every loan, cleanup and lexical fact from the typed bodies. That
//! program answers for a module only if each function the module retains equals
//! its linked counterpart, so a changed plan, target or latch has no authority
//! and the module keeps its refusal.
use super::*;
use std::rc::Rc;

/// The linked workspace, linked at most once for all of its modules.
#[derive(Default)]
pub(in crate::workspace_graph) enum Linked {
    #[default]
    Unasked,
    /// `None` when the modules do not link as a whole.
    Workspace(Option<Rc<hir::ResolvedProgram>>),
}

impl Linked {
    /// `Ok(None)` when this module has no lexical exit, or no program that
    /// answers for it.
    pub(super) fn program(
        &mut self,
        module: &WorkspaceResolvedModule,
        modules: &[WorkspaceResolvedModule],
        facts: &BTreeMap<String, WorkspaceDeclarationFact>,
    ) -> Result<Option<Rc<hir::ResolvedProgram>>, Vec<Diagnostic>> {
        let mut lexical = false;
        for function in retained(module) {
            lexical |= hir::lexical_exit::requires(function).map_err(|error| vec![error])?;
        }
        // A closed scalar module is received only through its own inventory.
        if !lexical || module.scalar_lexical.is_some() {
            return Ok(None);
        }
        if matches!(self, Self::Unasked) {
            *self = Self::Workspace(link(modules, modules, facts)?);
        }
        let Self::Workspace(workspace) = self else {
            return Ok(None);
        };
        // An unrelated module may hold what does not link.
        let program = match workspace {
            Some(program) => Some(Rc::clone(program)),
            None => link(std::slice::from_ref(module), modules, facts)?,
        };
        Ok(program.filter(|program| answers(program, module)))
    }
}

fn retained(module: &WorkspaceResolvedModule) -> impl Iterator<Item = &hir::ResolvedFunction> {
    let instances = module.function_instances.iter();
    module
        .functions
        .iter()
        .chain(instances.map(|instance| &instance.function))
}

fn link(
    roots: &[WorkspaceResolvedModule],
    modules: &[WorkspaceResolvedModule],
    facts: &BTreeMap<String, WorkspaceDeclarationFact>,
) -> Result<Option<Rc<hir::ResolvedProgram>>, Vec<Diagnostic>> {
    let count = modules.iter().map(|module| module.functions.len()).sum();
    let bytes = GRAPH_ACCOUNTED_RESOLVED_FUNCTION_BYTES
        .checked_mul(count)
        .ok_or_else(|| vec![limit_error("builder_bytes", active_builder_limit())])?;
    reserve_builder_structure(bytes)?;
    let roots = roots
        .iter()
        .flat_map(WorkspaceResolvedModule::linked_functions)
        .map(|function| function.id.clone())
        .collect();
    let Ok((functions, parts)) = owned_generics::retained_closure(modules, facts, roots) else {
        return Ok(None);
    };
    let interfaces = modules
        .iter()
        .flat_map(|module| module.interfaces.iter().cloned())
        .collect();
    let linked = retained_validation::linked_parts(interfaces, &functions, parts, facts)
        .and_then(|parts| hir::link_retained_closure(functions, parts));
    Ok(linked.ok().map(Rc::new))
}

/// Every function the module retains is exactly the linked one.
fn answers(program: &hir::ResolvedProgram, module: &WorkspaceResolvedModule) -> bool {
    module.functions.iter().all(|function| {
        let linked = program
            .functions
            .binary_search_by(|linked| linked.id.cmp(&function.id));
        linked.is_ok_and(|index| program.functions[index] == *function)
    }) && module
        .function_instances
        .iter()
        .all(|instance| program.function_instances.contains(instance))
}

/// The from-parts selector asks this for both kinds of authority.
pub(super) struct Authority<'a> {
    pub(super) program: &'a hir::ResolvedProgram,
    pub(super) renews: &'a dyn Fn(&hir::ResolvedFunction) -> bool,
}
impl graph::RetainedAuthority for Authority<'_> {
    fn renews(&self, function: &hir::ResolvedFunction) -> bool {
        (self.renews)(function)
    }
    fn program(&self) -> Option<&hir::ResolvedProgram> {
        Some(self.program)
    }
}

#[cfg(test)]
mod tests;
