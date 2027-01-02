//! Typed program authority for retained lexical exits outside the closed scalar
//! family: a `return` beside a call, a `match`, a record or an import.
//!
//! The retained modules are linked again into one validated program, which
//! derives every loan, cleanup and lexical fact from the typed bodies. That
//! program answers for a module only if each retained function it uses equals
//! its linked counterpart, so a changed plan, target or latch has no authority
//! and the module keeps its refusal.
use super::*;
use crate::workspace_graph::static_text::{
    primitive::{self, records},
    scalar_helpers,
};
use std::rc::Rc;

/// The linked workspace, linked at most once for all of its modules.
#[derive(Default)]
pub(in crate::workspace_graph) enum Linked {
    #[default]
    Unasked,
    /// `None` when the modules do not link as a whole; then whether that
    /// program agrees with every module, once that was asked.
    Workspace(Option<Rc<hir::ResolvedProgram>>, Option<bool>),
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
            *self = Self::Workspace(link(modules, modules, facts)?, None);
        }
        let Self::Workspace(workspace, agreed) = self else {
            return Ok(None);
        };
        // Relinking derives fresh cleanup plans. Before relying on that
        // program, compare the retained plans of its imported callees too.
        // Another module's schema may be selected by an earlier profile.
        let program = match workspace {
            Some(program) if *agreed.get_or_insert_with(|| agrees(program, modules)) => {
                Some(Rc::clone(program))
            }
            Some(_) => None,
            None => link(std::slice::from_ref(module), modules, facts)?
                .filter(|linked| agrees(linked, modules)),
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
    let Some(permits) = permitted_effects(modules, &functions, &parts) else {
        return Ok(None);
    };
    let interfaces = modules
        .iter()
        .flat_map(|module| module.interfaces.iter().cloned())
        .collect();
    let linked = retained_validation::linked_parts(interfaces, &functions, parts, facts)
        .and_then(|parts| hir::link_retained_closure(functions, parts, permits));
    Ok(linked.ok().map(Rc::new))
}

/// The effects that the closure declares, or `None` when the module that
/// retains a member does not permit one of them. The linked program has one
/// flat permit list, so this is the only place where a permit of one module
/// cannot answer for a member of another.
fn permitted_effects(
    modules: &[WorkspaceResolvedModule],
    functions: &[hir::LinkedScalarFunction],
    parts: &owned_generics::RetainedScalarParts,
) -> Option<BTreeSet<String>> {
    let mut permitted = BTreeSet::new();
    for module in modules {
        // The closure lists its functions and templates in identity order.
        let members = module.linked_functions().filter(|function| {
            functions
                .binary_search_by(|linked| linked.function.id.cmp(&function.id))
                .is_ok()
        });
        let templates = module.function_templates.iter().filter(|template| {
            parts
                .function_templates
                .binary_search_by(|linked| linked.id.cmp(&template.id))
                .is_ok()
        });
        let instances = module.function_instances.iter().filter(|instance| {
            let mut linked = parts.function_instances.iter();
            linked.any(|linked| linked.id == instance.id)
        });
        let effects = members
            .map(|function| &function.effects)
            .chain(templates.map(|template| &template.effects))
            .chain(instances.map(|instance| &instance.function.effects));
        for effect in effects.flatten() {
            // `unsafe` permits a boundary in a body. As an effect it would
            // permit the boundaries of every other module too.
            if effect == "unsafe" || !module.permits.contains(effect) {
                return None;
            }
            if !permitted.contains(effect) {
                permitted.insert(effect.clone());
            }
        }
    }
    Some(permitted)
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

/// Everything the program holds is what its module retains.
fn agrees(program: &hir::ResolvedProgram, modules: &[WorkspaceResolvedModule]) -> bool {
    modules.iter().all(|module| {
        module.linked_functions().all(|function| {
            program
                .functions
                .binary_search_by(|linked| linked.id.cmp(&function.id))
                .map_or(true, |index| program.functions[index] == *function)
        }) && module.function_instances.iter().all(|instance| {
            let mut linked = program.function_instances.iter();
            linked
                .find(|linked| linked.id == instance.id)
                .is_none_or(|linked| linked == instance)
        })
    })
}

/// Whether the linked program is the authority for a module with static text
/// that the closed replay does not cover. The retained declarations must show
/// why it does not: an own declaration or signature, an imported helper or an
/// imported type outside the closed profile. Everything that has source facts
/// is compared with them first, so a refusal of the closed replay for any other
/// reason stays one.
pub(super) fn answers_beside_text(
    module: &WorkspaceResolvedModule,
    modules: &[WorkspaceResolvedModule],
    facts: &BTreeMap<String, WorkspaceDeclarationFact>,
    linked: &mut Linked,
) -> Result<bool, Vec<Diagnostic>> {
    let Some(inventory) = module.static_text.as_deref() else {
        return Ok(false);
    };
    let own = match inventory.lexical.as_deref() {
        None if inventory.declined && outside_closed_profile(module) => true,
        Some(sources) if !inventory.declined && own_sources(module, sources, facts) => false,
        _ => return Ok(false),
    };
    let count = modules.iter().map(|module| module.functions.len()).sum();
    let bytes = std::mem::size_of::<(&str, Member<'_>, Vec<usize>)>()
        .checked_mul(count)
        .ok_or_else(|| vec![limit_error("builder_bytes", active_builder_limit())])?;
    reserve_builder_structure(bytes)?;
    let Some(imports) = Imports::discover(module, modules, facts) else {
        return Ok(false);
    };
    Ok((own || imports.outside) && linked.program(module, modules, facts)?.is_some())
}

/// Why the capture of the closed profile declines, read again from what the
/// module retains.
fn outside_closed_profile(module: &WorkspaceResolvedModule) -> bool {
    !module.permits.is_empty()
        || !module.agents.is_empty()
        || !module.interfaces.is_empty()
        || !module.session_protocol_facts.is_empty()
        || !module.link_facts.is_empty()
        || !module.function_templates.is_empty()
        || !records::retained_are_flat(&module.types)
        || module.functions.iter().any(|function| {
            !function.effects.is_empty()
                || function.yields.is_some()
                || !closed_signature_type(&function.return_type)
                || function.params.iter().any(|param| {
                    param.ownership == hir::OwnershipMode::Shared
                        || !closed_signature_type(&param.ty)
                })
                || !primitive::body_is_closed(function)
        })
}

fn closed_signature_type(ty: &hir::ResolvedType) -> bool {
    match ty {
        hir::ResolvedType::Nominal {
            declaration,
            arguments,
        } if declaration.as_str() == crate::prelude::VEC_ID => {
            matches!(arguments.as_slice(), [element] if crate::vec_ops::resolved_element_is_admitted(element)
                || matches!(element, hir::ResolvedType::String | hir::ResolvedType::Bytes)
                || matches!(element, hir::ResolvedType::Nominal { .. }) && closed_signature_type(element))
        }
        hir::ResolvedType::Nominal { arguments, .. } => arguments.is_empty(),
        hir::ResolvedType::Function { .. } => false,
        _ => true,
    }
}

fn origin(explicit: bool) -> hir::IdentityOrigin {
    if explicit {
        hir::IdentityOrigin::Explicit
    } else {
        hir::IdentityOrigin::Automatic
    }
}

/// The one declaration of this identity, kind and owner in this module.
fn declared(
    id: &str,
    kind: hir::DeclarationKind,
    owner: Option<&str>,
    explicit: bool,
    module: &WorkspaceResolvedModule,
    facts: &BTreeMap<String, WorkspaceDeclarationFact>,
) -> bool {
    facts.get(id).is_some_and(|fact| {
        fact.kind == kind
            && fact.owner.as_deref() == owner
            && fact.origin == origin(explicit)
            && fact.path.as_deref() == Some(module.path.as_str())
            && fact.module.as_deref() == Some(module.module.as_str())
    })
}

/// Every own function and record is the one captured from the source.
fn own_sources(
    module: &WorkspaceResolvedModule,
    sources: &primitive::Inventory,
    facts: &BTreeMap<String, WorkspaceDeclarationFact>,
) -> bool {
    let kind = hir::DeclarationKind::Function;
    let records = sources.records.as_deref();
    let records = records.map_or(&[][..], |records| records.records.as_slice());
    module.functions.len() == sources.functions.len()
        && module.types.len() == records.len()
        && !outside_closed_profile(module)
        && module
            .functions
            .iter()
            .zip(&sources.functions)
            .all(|(function, source)| {
                function.id == source.id
                    && primitive::body_matches(sources, source, function)
                    && declared(
                        source.id.as_str(),
                        kind,
                        None,
                        source.explicit,
                        module,
                        facts,
                    )
            })
        && module
            .types
            .iter()
            .zip(records)
            .all(|(current, source)| record_source(module, current, source, facts))
}

fn record_source(
    module: &WorkspaceResolvedModule,
    current: &hir::ResolvedTypeDeclaration,
    source: &records::RecordFact,
    facts: &BTreeMap<String, WorkspaceDeclarationFact>,
) -> bool {
    let hir::ResolvedTypeDeclarationKind::Record { fields } = &current.kind else {
        return false;
    };
    let id = current.id.as_str();
    let record = hir::DeclarationKind::Record;
    *current == source.declaration
        && declared(id, record, None, source.explicit, module, facts)
        && fields.len() == source.field_explicit.len()
        && fields
            .iter()
            .zip(&source.field_explicit)
            .all(|(field, explicit)| {
                let kind = hir::DeclarationKind::Field;
                declared(field.id.as_str(), kind, Some(id), *explicit, module, facts)
            })
}

type Member<'a> = (&'a WorkspaceResolvedModule, &'a hir::ResolvedFunction);

/// The imported functions and types that a module reaches. Each that has source
/// facts equals them; one without them must be outside the closed profile.
struct Imports {
    outside: bool,
}

impl Imports {
    fn discover(
        module: &WorkspaceResolvedModule,
        modules: &[WorkspaceResolvedModule],
        facts: &BTreeMap<String, WorkspaceDeclarationFact>,
    ) -> Option<Self> {
        let mut members = BTreeMap::new();
        for owner in modules {
            for function in &owner.functions {
                if members
                    .insert(function.id.as_str(), (owner, function))
                    .is_some()
                {
                    return None;
                }
            }
        }
        let mut outside = false;
        let mut reached = Vec::<Member<'_>>::new();
        let mut ordinals = BTreeMap::new();
        for function in &module.functions {
            ordinals.insert(function.id.as_str(), reached.len());
            reached.push((module, function));
        }
        let mut edges = Vec::<Vec<usize>>::new();
        while let Some((owner, function)) = reached.get(edges.len()).copied() {
            let own = std::ptr::eq(owner, module);
            let mut targets = Vec::new();
            let mut pending = function
                .requires
                .iter()
                .chain(std::iter::once(&function.body))
                .chain(&function.ensures)
                .collect::<Vec<_>>();
            if own {
                let params = function.params.iter().map(|param| &param.ty);
                for ty in params.chain(std::iter::once(&function.return_type)) {
                    outside |= imported_type_is_outside(ty, module, modules, facts)?;
                }
            }
            while let Some(expression) = pending.pop() {
                pending.extend(hir::lexical_exit::ChildCursor::new(expression));
                if own {
                    outside |= imported_type_is_outside(&expression.ty, module, modules, facts)?;
                }
                let hir::ResolvedExprKind::Call {
                    callee, instance, ..
                } = &expression.kind
                else {
                    continue;
                };
                let id = callee.as_str();
                let member = members.get(id).filter(|_| instance.is_none());
                let Some((owner, target)) = member.copied() else {
                    // A generic function, or an operation the closed graph
                    // does not name. The linked program resolves it.
                    outside |= own && !static_text::closed_operation(callee);
                    continue;
                };
                let ordinal = match ordinals.get(id) {
                    Some(ordinal) => *ordinal,
                    None => {
                        outside |= imported_function_is_outside(owner, target, facts)?;
                        ordinals.insert(id, reached.len());
                        reached.push((owner, target));
                        reached.len() - 1
                    }
                };
                targets.push(ordinal);
            }
            edges.push(targets);
        }
        Some(Self {
            outside: outside || recursive(&edges),
        })
    }
}

/// `None` when the function is not the one its source facts state, or has none
/// although it is inside the closed profile.
fn imported_function_is_outside(
    owner: &WorkspaceResolvedModule,
    function: &hir::ResolvedFunction,
    facts: &BTreeMap<String, WorkspaceDeclarationFact>,
) -> Option<bool> {
    let id = function.id.as_str();
    if !declared(id, hir::DeclarationKind::Function, None, true, owner, facts) {
        return None;
    }
    let mut work = crate::cache_codec::MAX_NODES;
    let pure = if hir::borrowed_scalar::signature(function) {
        scalar_helpers::pure(function, &mut work)
    } else if records::retained_are_flat(&owner.types) && owner.link_facts.is_empty() {
        scalar_helpers::pure_records_metered(function, &owner.types, &mut work, &mut |_| Ok(()))
    } else {
        Ok(false)
    }
    .ok()?;
    let mut sources = owner.scalar_helpers.iter().flat_map(|held| {
        let functions = held.functions.iter();
        functions.map(move |source| (held.as_ref(), source))
    });
    let source = sources.find(|(_, source)| source.id == function.id);
    match source {
        None => (!pure).then_some(true),
        Some((held, source)) => (pure
            && source.explicit
            && scalar_helpers::matches_metered(held, source, function, &mut |_| Some(())))
        .then_some(false),
    }
}

/// `None` when an imported record is not the one its source facts state, or has
/// none although its module is inside the closed profile.
fn imported_type_is_outside(
    ty: &hir::ResolvedType,
    module: &WorkspaceResolvedModule,
    modules: &[WorkspaceResolvedModule],
    facts: &BTreeMap<String, WorkspaceDeclarationFact>,
) -> Option<bool> {
    let hir::ResolvedType::Nominal {
        declaration,
        arguments,
    } = ty
    else {
        return Some(false);
    };
    if declaration.as_str() == crate::prelude::VEC_ID {
        let [element] = arguments.as_slice() else {
            return None;
        };
        return match element {
            hir::ResolvedType::Nominal { arguments, .. } if !arguments.is_empty() => Some(true),
            _ => imported_type_is_outside(element, module, modules, facts),
        };
    }
    if !arguments.is_empty() {
        return Some(true);
    }
    let mut owners = modules.iter().flat_map(|owner| {
        let types = owner.types.iter();
        types.map(move |current| (owner, current))
    });
    let (owner, current) = owners.find(|(_, current)| current.id == *declaration)?;
    if owners.any(|(_, other)| other.id == *declaration) {
        return None;
    }
    if std::ptr::eq(owner, module) {
        return Some(false);
    }
    let Some(held) = owner.record_closure.as_deref() else {
        let flat = records::retained_are_flat(&owner.types) && owner.link_facts.is_empty();
        return (!flat).then_some(true);
    };
    let source = held.records.records.iter();
    let source = source
        .filter(|source| source.declaration.id == current.id)
        .collect::<Vec<_>>();
    let [source] = source.as_slice() else {
        return None;
    };
    (owner.record_source_revision == Some(held.revision())
        && record_source(owner, current, source, facts))
    .then_some(false)
}

/// Whether a call graph has a cycle.
fn recursive(edges: &[Vec<usize>]) -> bool {
    let mut callers = vec![0usize; edges.len()];
    for target in edges.iter().flatten() {
        callers[*target] += 1;
    }
    let mut free = (0..edges.len())
        .filter(|ordinal| callers[*ordinal] == 0)
        .collect::<Vec<_>>();
    let mut ordered = 0;
    while let Some(ordinal) = free.pop() {
        ordered += 1;
        for target in &edges[ordinal] {
            callers[*target] -= 1;
            if callers[*target] == 0 {
                free.push(*target);
            }
        }
    }
    ordered != edges.len()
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
