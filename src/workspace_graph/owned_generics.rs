//! Exact generic linking for the Project owned-data API profiles.
//!
//! The owned-data linker selects the exact union of the entry closure and the
//! selected public roots. A generic call reaches its meaning through two
//! separate authenticated declarations: the authored template that owns the
//! `@id` identity, and the checked monomorphic instance the resolver already
//! materialized for one exact type-argument vector. This module keeps both
//! inventories, resolves each call site to exactly one instance, and refuses
//! to link a template whose call site has no authenticated instance.

use std::collections::{BTreeMap, BTreeSet};

use crate::diagnostic::Diagnostic;
use crate::{ast::Program, hir};

use super::{
    generic_function_import, graph_error, loan_retention::RetentionScratch,
    retained_function_loan_bytes, AuthoredDeclaration, WorkspaceDeclarationFact,
    WorkspaceResolvedModule, GRAPH_ACCOUNTED_RESOLVED_FUNCTION_INSTANCE_BYTES,
};

mod available;
#[cfg(test)]
mod borrowed_inventory_tests;
pub(super) mod command;
mod retention;
use available::BorrowedFunction;

/// Retain only authored nominal declarations reached by an already selected
/// scalar function closure. This is needed when an otherwise scalar public
/// root constructs and consumes an owned aggregate entirely inside its body;
/// function-declaration ownership is not evidence of that expression type.
///
/// The type and interface inventories are borrowed views of the current
/// modules: every module's identities are still checked for duplication,
/// reachable or not, and only selected declarations are cloned on publication.
pub(super) fn reachable_scalar_types(
    modules: &[WorkspaceResolvedModule],
    functions: &[hir::LinkedScalarFunction],
    function_instances: &[hir::ResolvedFunctionInstance],
) -> Result<Vec<hir::ResolvedTypeDeclaration>, Vec<Diagnostic>> {
    let available =
        hir::BorrowedTypeInventory::collect(modules.iter().flat_map(|module| module.types.iter()))
            .map_err(|_| {
                vec![graph_error(
                    "SPX-G173",
                    "workspace scalar type identity is duplicated",
                )]
            })?;
    hir::reachable_scalar_authored_types(
        functions,
        function_instances,
        &available,
        modules.iter().flat_map(|module| &module.interfaces),
    )
    .map_err(|error| vec![error])
}

pub(super) fn program_imports_vec_wrapper(program: &Program, programs: &[Program]) -> bool {
    program
        .module_uses
        .iter()
        .any(|module_use| imported_vec_wrapper(programs, module_use).is_some())
}
pub(super) fn program_imports_box_wrapper(program: &Program, programs: &[Program]) -> bool {
    program
        .module_uses
        .iter()
        .any(|module_use| imported_box_wrapper(programs, module_use).is_some())
}
fn imported_box_wrapper(
    programs: &[Program],
    module_use: &crate::ast::ModuleUse,
) -> Option<crate::box_ops::BoxOp> {
    if module_use.kind != crate::ast::ModuleUseKind::Function {
        return None;
    }
    let provider = programs
        .iter()
        .find(|provider| provider.module == module_use.target_module)?;
    let function = provider
        .functions
        .iter()
        .find(|function| function.stable_id == module_use.persistent_id)?;
    crate::box_ops::source_wrapper(provider, function)
}

fn imported_vec_wrapper(
    programs: &[Program],
    module_use: &crate::ast::ModuleUse,
) -> Option<crate::vec_ops::VecOp> {
    if module_use.kind != crate::ast::ModuleUseKind::Function {
        return None;
    }
    let provider = programs
        .iter()
        .find(|provider| provider.module == module_use.target_module)?;
    let function = provider
        .functions
        .iter()
        .find(|function| function.stable_id == module_use.persistent_id)?;
    crate::vec_ops::source_wrapper(provider, function)
}

pub(super) fn retain_module_instances(
    program: &Program,
    programs: &[Program],
    authored: &BTreeMap<&str, AuthoredDeclaration<'_>>,
    instances: Vec<hir::ResolvedFunctionInstance>,
    mut loan_scratch: Option<&mut RetentionScratch>,
) -> Result<
    (
        Vec<hir::ResolvedFunctionInstance>,
        Vec<hir::ResolvedFunctionInstance>,
    ),
    Vec<Diagnostic>,
> {
    let retained_output_only = loan_scratch.is_some();
    // The final uncached pass reserves the largest selected census before
    // consuming any instance. This avoids successive physical replacements;
    // the original per-instance path and receipt remain exact in earlier passes.
    if let Some(scratch) = loan_scratch.as_deref_mut() {
        scratch.prepare(
            instances
                .iter()
                .filter(|item| retention::selected(program, programs, authored, item))
                .map(|item| &item.function),
        )?;
    }
    let retained = super::filter_owned_vec_accounted(
        instances,
        GRAPH_ACCOUNTED_RESOLVED_FUNCTION_INSTANCE_BYTES,
        |item| match loan_scratch.as_deref_mut() {
            Some(scratch) => scratch.measure(&item.function),
            None => retained_function_loan_bytes(&item.function),
        },
        |item| retention::selected(program, programs, authored, item),
        retained_output_only,
    )?;
    let (own, mut imported): (Vec<_>, Vec<_>) = retained.into_iter().partition(|item| {
        authored
            .get(item.template.as_str())
            .is_some_and(|owner| owner.module == program.module)
    });
    // An import may rename the function; an instance has its declared name in
    // every module that needs it.
    for instance in &mut imported {
        let declared = program
            .module_uses
            .iter()
            .filter(|module_use| module_use.persistent_id == instance.template.as_str())
            .find_map(|module_use| generic_function_import::imported(programs, module_use));
        if let Some(function) = declared.filter(|item| item.name != instance.function.name) {
            instance.function.name = crate::bounded_output::budgeted_clone(&function.name);
        }
    }
    Ok((own, imported))
}

pub(super) fn merge_imported_vec_instances(
    retained: &mut BTreeMap<hir::FunctionInstanceId, hir::ResolvedFunctionInstance>,
    imported: Vec<hir::ResolvedFunctionInstance>,
) -> Result<(), Vec<Diagnostic>> {
    for instance in imported {
        match retained.entry(instance.id.clone()) {
            std::collections::btree_map::Entry::Vacant(entry) => {
                entry.insert(instance);
            }
            std::collections::btree_map::Entry::Occupied(entry) if entry.get() == &instance => {}
            std::collections::btree_map::Entry::Occupied(_) => {
                return Err(vec![graph_error(
                    "SPX-G173",
                    "imported generic instance meaning is not canonical",
                )]);
            }
        }
    }
    Ok(())
}

pub(super) fn attach_imported_vec_instances(
    modules: &mut [WorkspaceResolvedModule],
    retained: BTreeMap<hir::FunctionInstanceId, hir::ResolvedFunctionInstance>,
) -> Result<(), Vec<Diagnostic>> {
    if retained.is_empty() {
        return Ok(());
    }
    for instance in retained.into_values() {
        let provider = modules
            .iter_mut()
            .find(|module| {
                let mut templates = module.function_templates.iter();
                templates.any(|template| template.id == instance.template)
            })
            .ok_or_else(|| {
                vec![graph_error(
                    "SPX-G173",
                    "imported generic instance has no authenticated provider template",
                )]
            })?;
        // The provider may have the same instance for a call of its own.
        let own = provider
            .function_instances
            .iter()
            .find(|own| own.id == instance.id);
        if let Some(own) = own {
            if *own != instance {
                return Err(vec![graph_error(
                    "SPX-G173",
                    "imported generic instance meaning is not canonical",
                )]);
            }
            continue;
        }
        provider.function_instances.push(instance);
    }
    Ok(())
}

/// The authenticated generic inventory of one Phase-A workspace build.
pub(super) struct OwnedGenericInventory<'a> {
    templates: BTreeMap<hir::DeclarationId, &'a hir::ResolvedFunctionTemplate>,
    instances: BTreeMap<hir::FunctionInstanceId, &'a hir::ResolvedFunctionInstance>,
}

/// The exact retained closure over ordinary functions, generic templates, and
/// materialized generic instances.
pub(super) struct OwnedGenericClosure {
    pub(super) functions: BTreeSet<hir::DeclarationId>,
    pub(super) templates: BTreeSet<hir::DeclarationId>,
    instances: BTreeSet<hir::FunctionInstanceId>,
}

impl<'a> OwnedGenericInventory<'a> {
    /// Collect every authenticated template and instance. Identities are
    /// rejected for duplication exactly like the ordinary function inventory,
    /// and each template must agree with its Phase-A declaration fact.
    pub(super) fn collect(
        modules: &'a [WorkspaceResolvedModule],
        declarations: &BTreeMap<String, WorkspaceDeclarationFact>,
    ) -> Result<Self, Vec<Diagnostic>> {
        let mut templates = BTreeMap::new();
        let mut instances = BTreeMap::new();
        for module in modules {
            for template in &module.function_templates {
                let Some(fact) = declarations.get(template.id.as_str()) else {
                    return Err(vec![graph_error(
                        "SPX-G173",
                        "workspace owned-data generic template is absent from declaration facts",
                    )]);
                };
                if fact.kind != hir::DeclarationKind::Function
                    || fact.path.as_deref() != Some(module.path.as_str())
                    || fact.module.as_deref() != Some(module.module.as_str())
                {
                    return Err(vec![graph_error(
                        "SPX-G173",
                        "workspace owned-data generic template facts disagree with its retained body",
                    )]);
                }
                if templates.insert(template.id.clone(), template).is_some() {
                    return Err(vec![graph_error(
                        "SPX-G173",
                        "workspace owned-data generic template identity is duplicated",
                    )]);
                }
            }
            for instance in &module.function_instances {
                if instance.id
                    != hir::FunctionInstanceId::derive(&instance.template, &instance.type_arguments)
                {
                    return Err(vec![graph_error(
                        "SPX-G173",
                        "workspace owned-data generic instance identity is not canonical",
                    )]);
                }
                if instances.insert(instance.id.clone(), instance).is_some() {
                    return Err(vec![graph_error(
                        "SPX-G173",
                        "workspace owned-data generic instance identity is duplicated",
                    )]);
                }
            }
        }
        for instance in instances.values() {
            if !templates.contains_key(&instance.template) {
                return Err(vec![graph_error(
                    "SPX-G173",
                    format!(
                        "workspace owned-data generic instance `{}` has no authenticated template",
                        instance.id.as_str()
                    ),
                )]);
            }
        }
        Ok(Self {
            templates,
            instances,
        })
    }

    fn template(&self, id: &hir::DeclarationId) -> Option<&hir::ResolvedFunctionTemplate> {
        self.templates.get(id).copied()
    }

    /// Retain the exact templates the closure selected, in canonical identity
    /// order.
    pub(super) fn retained_templates(
        &self,
        selected: &BTreeSet<hir::DeclarationId>,
    ) -> Result<Vec<hir::ResolvedFunctionTemplate>, Vec<Diagnostic>> {
        selected
            .iter()
            .map(|id| {
                self.templates
                    .get(id)
                    .map(|value| (**value).clone())
                    .ok_or_else(|| {
                        vec![graph_error(
                            "SPX-G173",
                            format!(
                            "owned-data closure names an unauthenticated generic template `{id}`"
                        ),
                        )]
                    })
            })
            .collect()
    }

    /// Materialize the retained instances in exactly the order an independent
    /// replay of the retained monomorphic bodies discovers them. Canonical HIR
    /// validation reconstructs that sequence from the linked functions alone,
    /// so a retained instance reachable only from another instance body is not
    /// representable and fails closed here rather than downstream.
    pub(super) fn retained_instances(
        &self,
        functions: &[hir::LinkedScalarFunction],
        closure: &OwnedGenericClosure,
    ) -> Result<Vec<hir::ResolvedFunctionInstance>, Vec<Diagnostic>> {
        const MAX_FUNCTION_INSTANCES: usize = 256;
        let mut ordered = Vec::new();
        let mut seen = BTreeSet::new();
        let mut pending = std::collections::VecDeque::new();
        // Every linker sorts its functions by identity, and the replay reads them so.
        let mut roots = functions.iter().map(|f| &f.function).collect::<Vec<_>>();
        roots.sort_by(|left, right| left.id.cmp(&right.id));
        for function in roots {
            visit_call_sites(function, &mut |_, instance, _| {
                if let Some(instance) = instance {
                    pending.push_back(instance.clone());
                }
            });
        }
        while let Some(id) = pending.pop_front() {
            if !seen.insert(id.clone()) {
                continue;
            }
            if ordered.len() == MAX_FUNCTION_INSTANCES {
                return Err(vec![graph_error(
                    "SPX-G173",
                    format!(
                        "owned-data generic instance closure exceeds {MAX_FUNCTION_INSTANCES} entries"
                    ),
                )]);
            }
            ordered.push(id.clone());
            let Some(instance) = self.instances.get(&id) else {
                continue;
            };
            visit_call_sites(&instance.function, &mut |_, instance, _| {
                if let Some(instance) = instance {
                    pending.push_back(instance.clone());
                }
            });
        }
        if seen != closure.instances {
            return Err(vec![graph_error(
                "SPX-G173",
                "owned-data closure retains a generic instance that is not reachable from an authored function body",
            )]);
        }
        ordered
            .into_iter()
            .map(|id| {
                self.instances
                    .get(&id)
                    .map(|value| (**value).clone())
                    .ok_or_else(|| {
                        vec![graph_error(
                            "SPX-G173",
                            format!(
                                "owned-data closure names an unauthenticated generic instance `{}`",
                                id.as_str()
                            ),
                        )]
                    })
            })
            .collect()
    }
}

pub(super) struct RetainedScalarParts {
    pub(super) class_parents: BTreeMap<hir::DeclarationId, hir::DeclarationId>,
    pub(super) types: Vec<hir::ResolvedTypeDeclaration>,
    pub(super) function_templates: Vec<hir::ResolvedFunctionTemplate>,
    pub(super) function_instances: Vec<hir::ResolvedFunctionInstance>,
}

/// The declarations that the selected functions name, with the ancestors of each
/// class and the types of every member. Unlike `reachable_scalar_types`, this
/// closure admits classes; the linker still refuses what its profile excludes.
fn reachable_class_types(
    modules: &[WorkspaceResolvedModule],
    functions: &[hir::LinkedScalarFunction],
    instances: &[hir::ResolvedFunctionInstance],
) -> Vec<hir::ResolvedTypeDeclaration> {
    let mut pending = functions
        .iter()
        .map(|linked| &linked.function)
        .chain(instances.iter().map(|instance| &instance.function))
        .flat_map(hir::authored_nominal_declarations)
        .collect::<Vec<_>>();
    let mut selected = BTreeSet::new();
    while let Some(id) = pending.pop() {
        if !selected.insert(id.clone()) {
            continue;
        }
        let owner = modules
            .iter()
            .find_map(|module| Some((module, module.types.iter().find(|item| item.id == id)?)));
        if let Some((module, declaration)) = owner {
            pending.extend(module.class_parent(&id).cloned());
            pending.extend(hir::member_nominal_declarations(declaration));
        }
    }
    modules
        .iter()
        .flat_map(|module| module.types.iter())
        .filter(|item| selected.contains(&item.id))
        .cloned()
        .collect()
}

/// The retained parents of the selected classes.
fn class_parents(
    modules: &[WorkspaceResolvedModule],
    types: &[hir::ResolvedTypeDeclaration],
) -> BTreeMap<hir::DeclarationId, hir::DeclarationId> {
    modules
        .iter()
        .flat_map(WorkspaceResolvedModule::class_parents)
        .filter(|(class, _)| types.iter().any(|item| item.id == **class))
        .map(|(class, parent)| (class.clone(), parent.clone()))
        .collect()
}

pub(super) fn retained_scalar_generics(
    modules: &[WorkspaceResolvedModule],
    declarations: &BTreeMap<String, WorkspaceDeclarationFact>,
    functions: &[hir::LinkedScalarFunction],
    types: Vec<hir::ResolvedTypeDeclaration>,
) -> Result<RetainedScalarParts, Vec<Diagnostic>> {
    let available = functions
        .iter()
        .map(|linked| {
            (
                linked.function.id.clone(),
                BorrowedFunction {
                    function: &linked.function,
                    origin: linked.origin,
                },
            )
        })
        .collect::<BTreeMap<_, _>>();
    let roots = available.keys().cloned().collect();
    let generics = OwnedGenericInventory::collect(modules, declarations)?;
    let closure = close_owned_data_closure(&available, &generics, roots)?;
    Ok(RetainedScalarParts {
        class_parents: class_parents(modules, &types),
        types,
        function_templates: generics.retained_templates(&closure.templates)?,
        function_instances: generics.retained_instances(functions, &closure)?,
    })
}

/// The functions of these roots, and all that they call or name. Its size has no
/// limit of its own, since every member is already retained.
pub(super) fn retained_closure(
    modules: &[WorkspaceResolvedModule],
    declarations: &BTreeMap<String, WorkspaceDeclarationFact>,
    roots: BTreeSet<hir::DeclarationId>,
) -> Result<(Vec<hir::LinkedScalarFunction>, RetainedScalarParts), Vec<Diagnostic>> {
    let mut available = BTreeMap::new();
    for module in modules {
        for function in module.linked_functions() {
            let origin = declarations
                .get(function.id.as_str())
                .filter(|fact| fact.path.as_deref() == Some(module.path.as_str()))
                .map(|fact| fact.origin);
            let member = origin.map(|origin| BorrowedFunction { function, origin });
            if member.is_none_or(|member| available.insert(function.id.clone(), member).is_some()) {
                return Err(vec![graph_error(
                    "SPX-G173",
                    "retained function disagrees with its declaration fact",
                )]);
            }
        }
    }
    let generics = OwnedGenericInventory::collect(modules, declarations)?;
    let closure = close_within(&available, &generics, roots, usize::MAX)?;
    let functions = available
        .iter()
        .filter(|(id, _)| closure.functions.contains(*id))
        .map(|(_, member)| hir::LinkedScalarFunction {
            function: member.function.clone(),
            origin: member.origin,
        })
        .collect::<Vec<_>>();
    let function_instances = generics.retained_instances(&functions, &closure)?;
    let types = reachable_class_types(modules, &functions, &function_instances);
    Ok((
        functions,
        RetainedScalarParts {
            class_parents: class_parents(modules, &types),
            types,
            function_templates: generics.retained_templates(&closure.templates)?,
            function_instances,
        },
    ))
}

pub(super) fn select_scalar_generic_closure(
    modules: &[WorkspaceResolvedModule],
    declarations: &BTreeMap<String, WorkspaceDeclarationFact>,
    available: &BTreeMap<hir::DeclarationId, hir::LinkedScalarFunction>,
    roots: BTreeSet<hir::DeclarationId>,
) -> Result<OwnedGenericClosure, Vec<Diagnostic>> {
    let generics = OwnedGenericInventory::collect(modules, declarations)?;
    close_owned_data_closure(available, &generics, roots)
}

/// Retain a matched key's backing. An absent root still enters the original
/// ordered closure walk so its diagnostic keeps the same priority.
pub(super) fn selected_root_identity<F>(
    available: &BTreeMap<hir::DeclarationId, F>,
    root: &str,
) -> hir::DeclarationId {
    available.get_key_value(root).map_or_else(
        || hir::DeclarationId::new_unfunded_borrowed(root),
        |(id, _)| id.clone(),
    )
}

pub(super) fn select_scalar_generic_roots(
    modules: &[WorkspaceResolvedModule],
    declarations: &BTreeMap<String, WorkspaceDeclarationFact>,
    available: &BTreeMap<hir::DeclarationId, hir::LinkedScalarFunction>,
    additional_roots: &[String],
    entrypoint: hir::DeclarationId,
) -> Result<OwnedGenericClosure, Vec<Diagnostic>> {
    let mut roots = additional_roots
        .iter()
        .map(|root| selected_root_identity(available, root))
        .collect::<BTreeSet<_>>();
    roots.insert(entrypoint);
    select_scalar_generic_closure(modules, declarations, available, roots)
}

pub(super) fn retained_scalar_parts(
    modules: &[WorkspaceResolvedModule],
    declarations: &BTreeMap<String, WorkspaceDeclarationFact>,
    functions: &[hir::LinkedScalarFunction],
    closure: &OwnedGenericClosure,
    base_types: &[hir::ResolvedTypeDeclaration],
) -> Result<RetainedScalarParts, Vec<Diagnostic>> {
    let generics = OwnedGenericInventory::collect(modules, declarations)?;
    let templates = generics.retained_templates(&closure.templates)?;
    let instances = generics.retained_instances(functions, closure)?;
    let types = if base_types
        .iter()
        .any(|item| matches!(item.kind, hir::ResolvedTypeDeclarationKind::Class { .. }))
    {
        reachable_class_types(modules, functions, &instances)
    } else {
        reachable_scalar_types(modules, functions, &instances)?
    };
    Ok(RetainedScalarParts {
        class_parents: class_parents(modules, &types),
        types,
        function_templates: templates,
        function_instances: instances,
    })
}

/// Walk the entry-plus-roots closure over `(callee, type arguments)` call
/// sites. A call that names a generic template selects exactly the instance
/// its authenticated type-argument vector derives; the walk then continues
/// through that instance body's own callees.
pub(super) fn close_owned_data_closure<F: available::FunctionView>(
    available: &BTreeMap<hir::DeclarationId, F>,
    generics: &OwnedGenericInventory<'_>,
    roots: BTreeSet<hir::DeclarationId>,
) -> Result<OwnedGenericClosure, Vec<Diagnostic>> {
    let limit = crate::project::MAX_PUBLIC_API_CLOSURE_FUNCTIONS;
    close_within(available, generics, roots, limit)
}

fn close_within<F: available::FunctionView>(
    available: &BTreeMap<hir::DeclarationId, F>,
    generics: &OwnedGenericInventory<'_>,
    roots: BTreeSet<hir::DeclarationId>,
    limit: usize,
) -> Result<OwnedGenericClosure, Vec<Diagnostic>> {
    let mut closure = OwnedGenericClosure {
        functions: BTreeSet::new(),
        templates: BTreeSet::new(),
        instances: BTreeSet::new(),
    };
    let mut pending_functions = roots;
    let mut pending_instances = BTreeSet::<hir::FunctionInstanceId>::new();
    loop {
        let body = if let Some(function_id) = pending_functions.pop_first() {
            let Some(linked) = available.get(&function_id) else {
                return Err(vec![Diagnostic::io(
                    "SPX-W115",
                    format!(
                        "selected Project Web export identity `{function_id}` does not name an authenticated function"
                    ),
                )]);
            };
            if !closure.functions.insert(function_id) {
                continue;
            }
            if closure.functions.len() > limit {
                return Err(vec![graph_error(
                    "SPX-G172",
                    format!("workspace owned-data linked inventory exceeds {limit} functions"),
                )]);
            }
            linked.function()
        } else if let Some(instance_id) = pending_instances.pop_first() {
            let Some(instance) = generics.instances.get(&instance_id) else {
                return Err(vec![graph_error(
                    "SPX-G173",
                    format!(
                        "owned-data closure names an unauthenticated generic instance `{}`",
                        instance_id.as_str()
                    ),
                )]);
            };
            if !closure.instances.insert(instance_id) {
                continue;
            }
            if closure.instances.len() > crate::project::MAX_PUBLIC_API_CLOSURE_FUNCTIONS {
                return Err(vec![graph_error(
                    "SPX-G173",
                    format!(
                        "workspace owned-data linked inventory exceeds {} generic instances",
                        crate::project::MAX_PUBLIC_API_CLOSURE_FUNCTIONS
                    ),
                )]);
            }
            &instance.function
        } else {
            break;
        };
        let mut sites = Vec::new();
        visit_call_sites(body, &mut |callee, instance, type_arguments| {
            sites.push((callee.clone(), instance.cloned(), type_arguments.to_vec()));
        });
        for (callee, instance, type_arguments) in sites {
            if available.contains_key(&callee) {
                if instance.is_some() || !type_arguments.is_empty() {
                    return Err(vec![graph_error(
                        "SPX-G173",
                        format!(
                            "owned-data closure calls monomorphic function `{callee}` with generic arguments"
                        ),
                    )]);
                }
                if !closure.functions.contains(&callee) {
                    pending_functions.insert(callee);
                }
                continue;
            }
            if let Some(template) = generics.template(&callee) {
                let derived = hir::FunctionInstanceId::derive(&callee, &type_arguments);
                if template.type_parameters.len() != type_arguments.len()
                    || instance.is_some_and(|attached| attached != derived)
                {
                    return Err(vec![graph_error(
                        "SPX-G173",
                        format!(
                            "owned-data closure calls generic function `{callee}` with a non-canonical instance selection"
                        ),
                    )]);
                }
                if !generics.instances.contains_key(&derived) {
                    return Err(vec![graph_error(
                        "SPX-G173",
                        format!(
                            "owned-data closure calls generic function `{callee}` with no authenticated instance"
                        ),
                    )]);
                }
                closure.templates.insert(callee);
                if !closure.instances.contains(&derived) {
                    pending_instances.insert(derived);
                }
                continue;
            }
            if crate::map_ops::by_id(callee.as_str()).is_none()
                && crate::string_ops::by_id(callee.as_str()).is_none()
                && crate::str_ops::by_id(callee.as_str()).is_none()
                && crate::byte_ops::by_id(callee.as_str()).is_none()
                && crate::vec_ops::by_id(callee.as_str()).is_none()
                && crate::box_ops::by_id(callee.as_str()).is_none()
                && crate::iterator_ops::by_id(callee.as_str()).is_none()
                && crate::list_ops::by_id(callee.as_str()).is_none()
                && crate::host_io_ops::by_id(callee.as_str()).is_none()
                && crate::command_io_ops::by_id(callee.as_str()).is_none()
                && !(crate::stdin_stream_ops::pure_by_id(callee.as_str())
                    == Some(crate::stdin_stream_ops::PureOp::Eof)
                    && instance.is_none()
                    && type_arguments.is_empty())
            {
                return Err(vec![graph_error(
                    "SPX-G173",
                    format!("owned-data closure calls unauthenticated function `{callee}`"),
                )]);
            }
        }
    }
    Ok(closure)
}

fn visit_call_sites(
    function: &hir::ResolvedFunction,
    visit: &mut impl FnMut(&hir::DeclarationId, Option<&hir::FunctionInstanceId>, &[hir::ResolvedType]),
) {
    for requirement in &function.requires {
        hir::visit_resolved_calls(requirement, visit);
    }
    hir::visit_resolved_calls(&function.body, visit);
    for postcondition in &function.ensures {
        hir::visit_resolved_calls(postcondition, visit);
    }
}

/// Internal scalar-root closures may retain exact owned generic carriers.
/// This predicate is never used to admit selected public ABI declarations.
pub(super) fn private_signature(
    workspace: &super::ValidatedWorkspaceHir,
    module: &WorkspaceResolvedModule,
    function: &hir::ResolvedFunction,
) -> bool {
    private_callable_signature(workspace, module, function)
        || (function.name != "main"
            && hir::indexed_owner_helper_signature(&module.types, &module.interfaces, function))
        || hir::generic_result::concrete_signature(function)
        || hir::generic_result::copy_signature(function)
        || hir::generic_collection::concrete_signature(function)
        || (hir::generic_variant::concrete_signature(&module.types, function)
            && function
                .params
                .iter()
                .map(|p| &p.ty)
                .chain(std::iter::once(&function.return_type))
                .all(|ty| {
                    let hir::ResolvedType::Nominal { declaration, .. } = ty else {
                        return true;
                    };
                    workspace
                        .declarations
                        .get(declaration.as_str())
                        .is_some_and(|fact| {
                            fact.kind == hir::DeclarationKind::Variant
                                && fact.origin == hir::IdentityOrigin::Explicit
                        })
                }))
}

fn private_callable_signature(
    workspace: &super::ValidatedWorkspaceHir,
    module: &WorkspaceResolvedModule,
    function: &hir::ResolvedFunction,
) -> bool {
    if !hir::function_value::private_helper_signature(function) {
        return false;
    }
    let mut foreign = false;
    for caller_module in &workspace.modules {
        if caller_module.module == module.module {
            continue;
        }
        for caller in caller_module.functions.iter().chain(
            caller_module
                .function_instances
                .iter()
                .map(|instance| &instance.function),
        ) {
            visit_call_sites(caller, &mut |callee, _, _| {
                foreign |= *callee == function.id;
            });
        }
    }
    !foreign
}

/// Ephemeral linker admission derived from checked module ownership and calls.
pub(super) fn private_callable_link_ids(
    functions: &[hir::LinkedScalarFunction],
    declarations: &BTreeMap<String, super::WorkspaceDeclarationFact>,
) -> BTreeSet<hir::DeclarationId> {
    functions
        .iter()
        .filter_map(|linked| {
            let function = &linked.function;
            let fact = declarations.get(function.id.as_str())?;
            if fact.owner.is_some()
                || fact.module.is_none()
                || !hir::function_value::private_helper_signature(function)
            {
                return None;
            }
            let mut foreign = false;
            for caller in functions {
                if declarations
                    .get(caller.function.id.as_str())
                    .and_then(|fact| fact.module.as_ref())
                    == fact.module.as_ref()
                {
                    continue;
                }
                visit_call_sites(&caller.function, &mut |callee, _, _| {
                    foreign |= *callee == function.id;
                });
            }
            (!foreign).then(|| function.id.clone())
        })
        .collect()
}

// The same authenticated owned-data linker serves ordinary roots and the
// explicit Agent role/type roots. Existing callers retain their empty type set.
impl super::WorkspaceGraphBuild {
    /// Preserve the declared named-case roots for native source-command tests.
    /// The old interpreter refusal remains unchanged; retaining a closure
    /// grants no process or file authority by itself.
    pub(super) fn linked_source_command_test_program(
        &self,
        test_module: &str,
    ) -> Result<hir::ResolvedProgram, Vec<Diagnostic>> {
        let roots = self
            .hir
            .modules
            .iter()
            .filter(|module| module.module == test_module)
            .flat_map(|module| &module.functions)
            .filter(|function| {
                function.name.starts_with(crate::project::TEST_CASE_PREFIX)
                    && function.params.is_empty()
                    && function.return_type == hir::ResolvedType::I64
                    && self
                        .hir
                        .declarations
                        .get(function.id.as_str())
                        .is_some_and(|fact| fact.origin == hir::IdentityOrigin::Explicit)
            })
            .map(|function| function.id.as_str().to_owned())
            .collect::<Vec<_>>();
        self.linked_owned_data_api_program_with_roots(test_module, &roots)
    }

    /// Owned-data API test closure: `main` plus every declared named case.
    pub(super) fn linked_owned_api_test_program(
        &self,
        test_module: &str,
    ) -> Result<hir::ResolvedProgram, Vec<Diagnostic>> {
        let roots = self
            .hir
            .modules
            .iter()
            .filter(|module| module.module == test_module)
            .flat_map(|module| &module.functions)
            .filter(|function| {
                function.name.starts_with(crate::project::TEST_CASE_PREFIX)
                    && function.params.is_empty()
                    && function.return_type == hir::ResolvedType::I64
                    && self
                        .hir
                        .declarations
                        .get(function.id.as_str())
                        .is_some_and(|fact| fact.origin == hir::IdentityOrigin::Explicit)
            })
            .map(|function| function.id.as_str().to_owned())
            .collect::<Vec<_>>();
        let mut linked = self.linked_owned_data_api_program_with_roots(test_module, &roots)?;
        self.attach_project_agents(&mut linked)?;
        Ok(linked)
    }

    pub(super) fn linked_stream_text_test_program(
        &self,
        test_module: &str,
    ) -> Result<hir::ResolvedProgram, Vec<Diagnostic>> {
        let roots = self
            .hir
            .modules
            .iter()
            .filter(|module| module.module == test_module)
            .flat_map(|module| &module.functions)
            .filter(|function| {
                function.name.starts_with(crate::project::TEST_CASE_PREFIX)
                    && function.params.is_empty()
                    && function.return_type == hir::ResolvedType::I64
                    && self
                        .hir
                        .declarations
                        .get(function.id.as_str())
                        .is_some_and(|fact| fact.origin == hir::IdentityOrigin::Explicit)
            })
            .map(|function| function.id.as_str().to_owned())
            .collect::<Vec<_>>();
        let mut linked = self.linked_owned_data_api_program_with_roots(test_module, &roots)?;
        hir::validate_stream_text_program(&linked, None).map_err(|error| vec![error])?;
        self.attach_project_agents(&mut linked)?;
        Ok(linked)
    }

    pub(super) fn linked_stream_data_test_program(
        &self,
        test_module: &str,
    ) -> Result<hir::ResolvedProgram, Vec<Diagnostic>> {
        let roots = self
            .hir
            .modules
            .iter()
            .filter(|module| module.module == test_module)
            .flat_map(|module| &module.functions)
            .filter(|function| {
                function.name.starts_with(crate::project::TEST_CASE_PREFIX)
                    && function.params.is_empty()
                    && function.return_type == hir::ResolvedType::I64
                    && self
                        .hir
                        .declarations
                        .get(function.id.as_str())
                        .is_some_and(|fact| fact.origin == hir::IdentityOrigin::Explicit)
            })
            .map(|function| function.id.as_str().to_owned())
            .collect::<Vec<_>>();
        let mut linked = self.linked_owned_data_api_program_with_roots(test_module, &roots)?;
        hir::validate_stream_data_program(&linked, None).map_err(|error| vec![error])?;
        self.attach_project_agents(&mut linked)?;
        Ok(linked)
    }
    pub(super) fn linked_stream_record_test_program(
        &self,
        test_module: &str,
    ) -> Result<hir::ResolvedProgram, Vec<Diagnostic>> {
        let roots = self
            .hir
            .modules
            .iter()
            .filter(|module| module.module == test_module)
            .flat_map(|module| &module.functions)
            .filter(|function| {
                function.name.starts_with(crate::project::TEST_CASE_PREFIX)
                    && function.params.is_empty()
                    && function.return_type == hir::ResolvedType::I64
                    && self
                        .hir
                        .declarations
                        .get(function.id.as_str())
                        .is_some_and(|fact| fact.origin == hir::IdentityOrigin::Explicit)
            })
            .map(|function| function.id.as_str().to_owned())
            .collect::<Vec<_>>();
        let mut linked = self.linked_owned_data_api_program_with_roots(test_module, &roots)?;
        hir::validate_stream_record_program(&linked, None).map_err(|error| vec![error])?;
        self.attach_project_agents(&mut linked)?;
        Ok(linked)
    }

    pub(super) fn linked_stream_owned_test_program(
        &self,
        test_module: &str,
    ) -> Result<hir::ResolvedProgram, Vec<Diagnostic>> {
        let roots = self
            .hir
            .modules
            .iter()
            .filter(|module| module.module == test_module)
            .flat_map(|module| &module.functions)
            .filter(|function| {
                function.name.starts_with(crate::project::TEST_CASE_PREFIX)
                    && function.params.is_empty()
                    && function.return_type == hir::ResolvedType::I64
                    && self
                        .hir
                        .declarations
                        .get(function.id.as_str())
                        .is_some_and(|fact| fact.origin == hir::IdentityOrigin::Explicit)
            })
            .map(|function| function.id.as_str().to_owned())
            .collect::<Vec<_>>();
        let mut linked = self.linked_owned_data_api_program_with_roots(test_module, &roots)?;
        hir::validate_stream_owned_program(&linked, None).map_err(|error| vec![error])?;
        self.attach_project_agents(&mut linked)?;
        Ok(linked)
    }

    pub(super) fn linked_stream_collection_record_test_program(
        &self,
        test_module: &str,
    ) -> Result<hir::ResolvedProgram, Vec<Diagnostic>> {
        let roots = self
            .hir
            .modules
            .iter()
            .filter(|module| module.module == test_module)
            .flat_map(|module| &module.functions)
            .filter(|function| {
                function.name.starts_with(crate::project::TEST_CASE_PREFIX)
                    && function.params.is_empty()
                    && function.return_type == hir::ResolvedType::I64
                    && self
                        .hir
                        .declarations
                        .get(function.id.as_str())
                        .is_some_and(|fact| fact.origin == hir::IdentityOrigin::Explicit)
            })
            .map(|function| function.id.as_str().to_owned())
            .collect::<Vec<_>>();
        let mut linked = self.linked_owned_data_api_program_with_roots(test_module, &roots)?;
        hir::validate_stream_collection_record_program(&linked, None)
            .map_err(|error| vec![error])?;
        self.attach_project_agents(&mut linked)?;
        Ok(linked)
    }

    pub(super) fn linked_stream_nested_outcome_test_program(
        &self,
        test_module: &str,
    ) -> Result<hir::ResolvedProgram, Vec<Diagnostic>> {
        let roots = self
            .hir
            .modules
            .iter()
            .filter(|module| module.module == test_module)
            .flat_map(|module| &module.functions)
            .filter(|function| {
                function.name.starts_with(crate::project::TEST_CASE_PREFIX)
                    && function.params.is_empty()
                    && function.return_type == hir::ResolvedType::I64
                    && self
                        .hir
                        .declarations
                        .get(function.id.as_str())
                        .is_some_and(|fact| fact.origin == hir::IdentityOrigin::Explicit)
            })
            .map(|function| function.id.as_str().to_owned())
            .collect::<Vec<_>>();
        let mut linked = self.linked_owned_data_api_program_with_roots(test_module, &roots)?;
        hir::validate_stream_nested_outcome_program(&linked, None).map_err(|error| vec![error])?;
        self.attach_project_agents(&mut linked)?;
        Ok(linked)
    }

    #[cfg(test)]
    pub(crate) fn linked_owned_data_program_for_test(
        &self,
        entry_module: &str,
    ) -> Result<hir::ResolvedProgram, Vec<Diagnostic>> {
        self.linked_owned_data_api_program_with_roots(entry_module, &[])
    }

    pub(super) fn linked_owned_data_api_program_with_roots(
        &self,
        entry_module: &str,
        additional_roots: &[String],
    ) -> Result<hir::ResolvedProgram, Vec<Diagnostic>> {
        #[cfg(test)]
        let _allocation_phase = crate::test_allocation_observer::function_phase_guard(
            "workspace_graph::linked_owned_data_api_program_with_roots",
        );
        self.linked_owned_data_with_type_roots(
            entry_module,
            additional_roots.iter().map(String::as_str),
            &[],
        )
    }

    pub(crate) fn linked_agent_role_program(
        &self,
        entry_module: &str,
        functions: &[&str],
        types: &[crate::ast::AgentTypeRoleDeclaration],
    ) -> Result<hir::ResolvedProgram, Vec<Diagnostic>> {
        let mut program =
            self.linked_owned_data_with_type_roots(entry_module, functions.iter().copied(), types)?;
        self.attach_project_agents(&mut program)?;
        hir::validate(&program).map_err(|error| vec![error])?;
        Ok(program)
    }

    fn linked_owned_data_with_type_roots<'a>(
        &self,
        entry_module: &str,
        additional_roots: impl Iterator<Item = &'a str>,
        type_roots: &[crate::ast::AgentTypeRoleDeclaration],
    ) -> Result<hir::ResolvedProgram, Vec<Diagnostic>> {
        use super::*;
        validate_entry_module(entry_module)?;
        let mut available = BTreeMap::<hir::DeclarationId, BorrowedFunction<'_>>::new();
        let mut entrypoints = Vec::new();
        for module in &self.hir.modules {
            for function in module.linked_functions() {
                let Some(fact) = self.hir.declarations.get(function.id.as_str()) else {
                    return Err(vec![graph_error(
                        "SPX-G173",
                        "workspace owned-data function is absent from declaration facts",
                    )]);
                };
                if fact.kind != hir::DeclarationKind::Function
                    || fact.path.as_deref() != Some(module.path.as_str())
                    || fact.module.as_deref() != Some(module.module.as_str())
                {
                    return Err(vec![graph_error(
                        "SPX-G173",
                        "workspace owned-data function facts disagree with its retained body",
                    )]);
                }
                if module.module == entry_module && function.name == "main" {
                    if !function.params.is_empty() || function.return_type != hir::ResolvedType::I64
                    {
                        return Err(vec![graph_error(
                            "SPX-G172",
                            "workspace owned-data entry must have the exact signature fn main() -> i64",
                        )]);
                    }
                    entrypoints.push((function.id.clone(), fact.origin));
                }
                if available
                    .insert(
                        function.id.clone(),
                        BorrowedFunction {
                            function,
                            origin: fact.origin,
                        },
                    )
                    .is_some()
                {
                    return Err(vec![graph_error(
                        "SPX-G173",
                        "workspace owned-data function identity is duplicated",
                    )]);
                }
            }
        }
        let [(entrypoint, hir::IdentityOrigin::Explicit)] = entrypoints.as_slice() else {
            return Err(vec![graph_error(
                "SPX-G172",
                "workspace owned-data entry module must declare exactly one explicit authored `main` function",
            )]);
        };
        let entrypoint = entrypoint.clone();
        let mut roots = BTreeSet::from([entrypoint.clone()]);
        roots.extend(
            additional_roots.map(|root| owned_generics::selected_root_identity(&available, root)),
        );
        let generics = owned_generics::OwnedGenericInventory::collect(
            &self.hir.modules,
            &self.hir.declarations,
        )?;
        let closure = owned_generics::close_owned_data_closure(&available, &generics, roots)?;
        let functions = closure
            .functions
            .iter()
            .map(|id| {
                available
                    .get(id)
                    .map(|linked| hir::LinkedScalarFunction {
                        function: linked.function.clone(),
                        origin: linked.origin,
                    })
                    .ok_or_else(|| {
                        vec![graph_error(
                            "SPX-G173",
                            "owned-data closure names an unauthenticated function",
                        )]
                    })
            })
            .collect::<Result<Vec<_>, _>>()?;
        let function_templates = generics.retained_templates(&closure.templates)?;
        let function_instances = generics.retained_instances(&functions, &closure)?;

        let mut referenced_imports = functions
            .iter()
            .flat_map(|linked| resolved_function_imports(&linked.function))
            .collect::<BTreeSet<_>>();
        let mut imports =
            BTreeMap::<hir::DeclarationId, (&hir::ResolvedInterface, &hir::ResolvedImport)>::new();
        for module in &self.hir.modules {
            for interface in &module.interfaces {
                for import in &interface.imports {
                    if import.interface != interface.id
                        || imports
                            .insert(import.id.clone(), (interface, import))
                            .is_some()
                    {
                        return Err(vec![graph_error(
                            "SPX-G173",
                            "workspace owned-data import inventory is ambiguous",
                        )]);
                    }
                }
            }
        }
        // Resource finalizers belong to the exact reachable owner closure even
        // though no authored expression calls them. Retain only the finalizer
        // identified by an admitted selected Regex resource, never its module.
        let all_interfaces = self.hir.modules.iter().flat_map(|m| &m.interfaces);
        let reached_types = functions
            .iter()
            .flat_map(|f| hir::authored_nominal_declarations(&f.function))
            .collect::<BTreeSet<_>>();
        for declaration in self.hir.modules.iter().flat_map(|m| &m.types) {
            if reached_types.contains(&declaration.id)
                && hir::admitted_ri06_regex_resource_in(declaration, all_interfaces.clone())
            {
                if let hir::ResolvedTypeDeclarationKind::Resource { drop } = &declaration.kind {
                    if let hir::ResolvedResourceDropKind::Imported { import, .. } = &drop.kind {
                        referenced_imports.insert(import.clone());
                    }
                }
            }
        }
        let mut selected_imports =
            BTreeMap::<hir::DeclarationId, BTreeSet<hir::DeclarationId>>::new();
        for import_id in referenced_imports {
            let Some((interface, _)) = imports.get(&import_id) else {
                return Err(vec![graph_error(
                    "SPX-G173",
                    format!("owned-data closure references unknown import `{import_id}`"),
                )]);
            };
            selected_imports
                .entry(interface.id.clone())
                .or_default()
                .insert(import_id);
        }
        let interfaces = selected_imports
            .into_iter()
            .map(|(interface_id, selected)| {
                let interface = imports
                    .values()
                    .find_map(|(interface, _)| (interface.id == interface_id).then_some(*interface))
                    .ok_or_else(|| {
                        vec![graph_error(
                            "SPX-G173",
                            "owned-data interface selection lost its authenticated owner",
                        )]
                    })?;
                let mut interface = interface.clone();
                interface
                    .imports
                    .retain(|import| selected.contains(&import.id));
                Ok(interface)
            })
            .collect::<Result<Vec<_>, Vec<Diagnostic>>>()?;

        let available_types = hir::BorrowedTypeInventory::collect(
            self.hir
                .modules
                .iter()
                .flat_map(|module| module.types.iter()),
        )
        .map_err(|_| {
            vec![graph_error(
                "SPX-G173",
                "workspace owned-data type identity is duplicated",
            )]
        })?;
        let type_roots: Vec<_> = type_roots
            .iter()
            .map(|role| available_types.root_identity(&role.stable_id))
            .collect();
        let types = hir::reachable_authored_types_with_roots(
            &functions,
            &function_instances,
            &interfaces,
            &available_types,
            &type_roots,
        )
        .map_err(|error| vec![error])?;

        fn retain_fact(
            authenticated: &BTreeMap<String, WorkspaceDeclarationFact>,
            selected: &mut BTreeMap<hir::DeclarationId, hir::LinkedDeclarationFact>,
            id: &hir::DeclarationId,
            kind: hir::DeclarationKind,
            owner: Option<&hir::DeclarationId>,
        ) -> Result<(), Vec<Diagnostic>> {
            let Some(fact) = authenticated.get(id.as_str()) else {
                return Err(vec![graph_error(
                    "SPX-G173",
                    format!("owned-data declaration `{id}` has no Phase-A fact"),
                )]);
            };
            if fact.kind != kind || fact.owner.as_deref() != owner.map(hir::DeclarationId::as_str) {
                return Err(vec![graph_error(
                    "SPX-G173",
                    format!("owned-data declaration `{id}` disagrees with its Phase-A fact"),
                )]);
            }
            if selected
                .insert(
                    id.clone(),
                    hir::LinkedDeclarationFact {
                        kind: fact.kind,
                        origin: fact.origin,
                        owner: owner.cloned(),
                    },
                )
                .is_some()
            {
                return Err(vec![graph_error(
                    "SPX-G173",
                    format!("owned-data declaration `{id}` is selected more than once"),
                )]);
            }
            Ok(())
        }

        let mut declaration_facts = BTreeMap::new();
        for linked in &functions {
            retain_fact(
                &self.hir.declarations,
                &mut declaration_facts,
                &linked.function.id,
                hir::DeclarationKind::Function,
                None,
            )?;
        }
        for template in &function_templates {
            retain_fact(
                &self.hir.declarations,
                &mut declaration_facts,
                &template.id,
                hir::DeclarationKind::Function,
                None,
            )?;
        }
        for declaration in &types {
            let kind = match &declaration.kind {
                hir::ResolvedTypeDeclarationKind::Record { .. } => hir::DeclarationKind::Record,
                hir::ResolvedTypeDeclarationKind::Variant { .. } => hir::DeclarationKind::Variant,
                hir::ResolvedTypeDeclarationKind::Resource { .. }
                    if hir::admitted_ri06_regex_resource(declaration, &interfaces) =>
                {
                    hir::DeclarationKind::Resource
                }
                hir::ResolvedTypeDeclarationKind::Class { .. }
                | hir::ResolvedTypeDeclarationKind::Resource { .. } => {
                    return Err(vec![graph_error(
                        "SPX-G172",
                        "owned-data type projection escaped the record/variant profile",
                    )]);
                }
            };
            retain_fact(
                &self.hir.declarations,
                &mut declaration_facts,
                &declaration.id,
                kind,
                None,
            )?;
            match &declaration.kind {
                hir::ResolvedTypeDeclarationKind::Record { fields } => {
                    for field in fields {
                        retain_fact(
                            &self.hir.declarations,
                            &mut declaration_facts,
                            &field.id,
                            hir::DeclarationKind::Field,
                            Some(&declaration.id),
                        )?;
                    }
                }
                hir::ResolvedTypeDeclarationKind::Variant { cases } => {
                    for case in cases {
                        retain_fact(
                            &self.hir.declarations,
                            &mut declaration_facts,
                            &case.id,
                            hir::DeclarationKind::VariantCase,
                            Some(&declaration.id),
                        )?;
                        for field in &case.fields {
                            retain_fact(
                                &self.hir.declarations,
                                &mut declaration_facts,
                                &field.id,
                                hir::DeclarationKind::CaseField,
                                Some(&case.id),
                            )?;
                        }
                    }
                }
                hir::ResolvedTypeDeclarationKind::Resource { drop }
                    if hir::admitted_ri06_regex_resource(declaration, &interfaces) =>
                {
                    retain_fact(
                        &self.hir.declarations,
                        &mut declaration_facts,
                        &drop.id,
                        hir::DeclarationKind::ResourceDrop,
                        Some(&declaration.id),
                    )?;
                }
                hir::ResolvedTypeDeclarationKind::Class { .. }
                | hir::ResolvedTypeDeclarationKind::Resource { .. } => {
                    unreachable!("rejected above")
                }
            }
        }
        for interface in &interfaces {
            retain_fact(
                &self.hir.declarations,
                &mut declaration_facts,
                &interface.id,
                hir::DeclarationKind::Interface,
                None,
            )?;
            for import in &interface.imports {
                retain_fact(
                    &self.hir.declarations,
                    &mut declaration_facts,
                    &import.id,
                    hir::DeclarationKind::Import,
                    Some(&interface.id),
                )?;
            }
        }
        let permits = functions
            .iter()
            .flat_map(|linked| linked.function.effects.iter().cloned())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        hir::link_owned_data_api_workspace(
            entry_module.to_owned(),
            entrypoint,
            functions,
            hir::LinkedOwnedDataParts {
                permits,
                types,
                interfaces,
                declaration_facts,
                function_templates,
                function_instances,
            },
        )
        .map_err(|error| vec![error])
    }

    /// Consume one Phase-A graph after deriving both requested closures.
    pub(crate) fn into_linked_scalar_programs(
        self,
        entry_module: &str,
        test_module: &str,
    ) -> Result<(hir::ResolvedProgram, hir::ResolvedProgram), Vec<Diagnostic>> {
        self.validate_entire_scalar_workspace(entry_module, test_module)?;
        let entry = self.linked_scalar_program(entry_module)?;
        let test = self.linked_scalar_program(test_module)?;
        Ok((entry, test))
    }
}
