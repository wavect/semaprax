//! Independent retained AST/HIR/edge replay under the parent bounded ledger.
//! Read-only proof code with no publication, backend or runtime authority.

use crate::ast::{ModuleUseKind, Program, TypeDeclarationKind};
use crate::diagnostic::Diagnostic;
use crate::hir;
use std::collections::{BTreeMap, BTreeSet};

mod authority;
mod capability_projection;
pub(super) use authority::{permits_admitted, project_effects_admitted};
mod compact_calls;
mod dependency_closure;
mod edge_projection;
#[cfg(test)]
mod method_call_tests;
mod profile_names;
mod resolved_calls;
mod scalar_link;
pub(super) use scalar_link::linked_parts;
mod stream_admission;
mod traversal_type_sites;
mod type_projection;
mod type_reference;
pub(super) use profile_names::project_linker_name;
pub(super) use stream_admission::{
    command_link, data_project_shape, entry_link, has_separate_command_root, owned_stream_command,
    owned_stream_entry, record_project_shape, reject_unselected_owned_collections,
    stream_parameter_admitted, stream_return_admitted, stream_test_program, text_project_shape,
};

pub(super) use dependency_closure::{
    retain_legacy_useful_data_dependency_closure, useful_data_v1_dependency_fallback,
};

use super::{
    graph_error, limit_error, push_edge, reserve_builder_structure, CallOccurrenceKey,
    WorkspaceDeclarationFact, WorkspaceEdge, WorkspaceResolvedModule, MAX_CALLS,
};
use edge_projection::push_edge_reference;
use resolved_calls::visit_resolved_calls;

/// Type imports are admitted only by the selected owned API or the exact
/// record-bearing stream successors. Their type closure is replayed separately.
pub(super) fn project_type_imports_admitted(profile: crate::project::ProjectProfile) -> bool {
    profile.is_owned_api()
        || matches!(
            profile,
            crate::project::ProjectProfile::StdinStreamDataCommandIoV2
                | crate::project::ProjectProfile::StdinStreamOwnedDataCommandIoV1
                | crate::project::ProjectProfile::StdinStreamCollectionRecordCommandIoV1
                | crate::project::ProjectProfile::StdinStreamNestedOutcomeCommandIoV1
        )
}

pub(super) fn validate_retained_facts(
    programs: &[Program],
    modules: &[WorkspaceResolvedModule],
    edges: &[WorkspaceEdge],
) -> Result<(), Vec<Diagnostic>> {
    validate_retained_facts_inner(programs, modules, edges, false)
}

pub(super) fn validate_core_facts(
    programs: &[Program],
    modules: &[WorkspaceResolvedModule],
    edges: &[WorkspaceEdge],
    compact: bool,
) -> Result<(), Vec<Diagnostic>> {
    if compact {
        validate_retained_facts_inner(programs, modules, edges, true)
    } else {
        validate_retained_facts(programs, modules, edges)
    }
}

#[cfg(test)]
pub(super) fn validate_retained_facts_compact(
    programs: &[Program],
    modules: &[WorkspaceResolvedModule],
    edges: &[WorkspaceEdge],
) -> Result<(), Vec<Diagnostic>> {
    validate_retained_facts_inner(programs, modules, edges, true)
}

fn validate_retained_facts_inner(
    programs: &[Program],
    modules: &[WorkspaceResolvedModule],
    edges: &[WorkspaceEdge],
    compact: bool,
) -> Result<(), Vec<Diagnostic>> {
    for program in programs {
        let resolved = modules
            .iter()
            .find(|item| item.module == program.module)
            .ok_or_else(|| {
                vec![graph_error(
                    "SPX-G173",
                    "retained workspace module is missing",
                )]
            })?;
        if resolved.permits != program.permits || resolved.path != program.path {
            return Err(vec![graph_error(
                "SPX-G173",
                "workspace module permit/path facts disagree with retained HIR",
            )]);
        }
    }
    super::record_traversal::validate(programs, modules)?;
    let classes = super::class_shapes::Classes::derive(programs);
    let mut actual_type_sites = Vec::new();
    for module in modules {
        let source = programs
            .iter()
            .find(|program| program.module == module.module)
            .expect("retained module belongs to parsed source");
        let imported_type_ids = source
            .module_uses
            .iter()
            .filter(|item| item.kind == ModuleUseKind::Type)
            .map(|item| item.persistent_id.as_str())
            .collect::<BTreeSet<_>>();
        if imported_type_ids.is_empty() {
            continue;
        }
        for declaration in &module.types {
            match &declaration.kind {
                hir::ResolvedTypeDeclarationKind::Resource { .. } => {}
                hir::ResolvedTypeDeclarationKind::Record { fields }
                | hir::ResolvedTypeDeclarationKind::Class { fields, .. } => {
                    let parent = module.class_parent(&declaration.id);
                    if let Some(parent) =
                        parent.filter(|parent| imported_type_ids.contains(parent.as_str()))
                    {
                        let path = crate::bounded_output::budgeted_format(format_args!(
                            "type.{}.extends",
                            declaration.id
                        ));
                        type_projection::TypeSite::push(
                            &mut actual_type_sites,
                            declaration.id.as_str(),
                            None,
                            &path,
                            parent.as_str(),
                        )?;
                    }
                    // The class that declares a member owns its type site.
                    let inherited = classes.inherited(declaration.id.as_str());
                    for (index, field) in fields.iter().skip(inherited).enumerate() {
                        let path = crate::bounded_output::budgeted_format(format_args!(
                            "type.{}.field.{index}",
                            declaration.id
                        ));
                        collect_resolved_type_sites(
                            declaration.id.as_str(),
                            &field.ty,
                            &path,
                            None,
                            &imported_type_ids,
                            &mut actual_type_sites,
                        )?;
                    }
                }
                hir::ResolvedTypeDeclarationKind::Variant { cases } => {
                    for (case_index, case) in cases.iter().enumerate() {
                        for (field_index, field) in case.fields.iter().enumerate() {
                            let path = crate::bounded_output::budgeted_format(format_args!(
                                "type.{}.case.{case_index}.field.{field_index}",
                                declaration.id
                            ));
                            collect_resolved_type_sites(
                                declaration.id.as_str(),
                                &field.ty,
                                &path,
                                None,
                                &imported_type_ids,
                                &mut actual_type_sites,
                            )?;
                        }
                    }
                }
            }
        }
        let first = actual_type_sites.len();
        for function in &module.functions {
            collect_resolved_signature_sites(
                &function.id,
                &function.params,
                &function.return_type,
                &imported_type_ids,
                &mut actual_type_sites,
            )?;
            collect_resolved_function_type_sites(
                &function.id,
                &function.requires,
                &function.body,
                &function.ensures,
                &imported_type_ids,
                &mut actual_type_sites,
            )?;
        }
        for template in &module.function_templates {
            collect_resolved_signature_sites(
                &template.id,
                &template.params,
                &template.return_type,
                &imported_type_ids,
                &mut actual_type_sites,
            )?;
            collect_resolved_function_type_sites(
                &template.id,
                &template.requires,
                &template.body,
                &template.ensures,
                &imported_type_ids,
                &mut actual_type_sites,
            )?;
        }
        let sites = invariant_sites(source, module)?;
        for site in &mut actual_type_sites[first..] {
            site.bind_source(&sites, None);
        }
        for function in module.invariants() {
            // Field types are already sites of the record itself.
            let Some(record) = super::invariant_functions::invariant_owner(function) else {
                continue;
            };
            let first = actual_type_sites.len();
            collect_resolved_function_type_sites(
                &function.id,
                &function.requires,
                &function.body,
                &function.ensures,
                &imported_type_ids,
                &mut actual_type_sites,
            )?;
            for site in &mut actual_type_sites[first..] {
                site.bind_source(&sites, Some(record));
            }
        }
        // The traversal replay above authenticates compiler-introduced row
        // reads and length calls. Their inferred element arguments are emitted
        // as authored-projection edges too, so each must remain exactly once.
        traversal_type_sites::require(source, programs, &imported_type_ids, &actual_type_sites)?;
    }
    let mut expected_type_sites = Vec::new();
    for edge in edges.iter().filter(|edge| edge.kind == "type_reference") {
        reserve_builder_structure(std::mem::size_of::<(&str, &str, &str, &str)>())?;
        expected_type_sites.push((
            edge.caller.as_str(),
            edge.expression.as_str(),
            edge.ast_path.as_str(),
            edge.target.as_str(),
        ));
    }
    expected_type_sites.sort();
    actual_type_sites.sort();
    if !expected_type_sites.into_iter().eq(actual_type_sites
        .iter()
        .map(type_projection::TypeSite::projection))
    {
        return Err(vec![graph_error(
            "SPX-G173",
            "workspace explicit type-reference facts disagree with retained HIR",
        )]);
    }
    // Release the validated type paths before constructing call and effect evidence.
    drop(actual_type_sites);
    // The edge proof is the independent replay below. No discarded text
    // projection is constructed after these exact source/HIR comparisons.
    crate::bounded_output::with_reservation_stage(
        crate::bounded_output::ReservationStage::EdgeProof,
        || {
            if compact {
                let calls = compact_calls::reconstruct(programs, modules, edges)?;
                validate_retained_call_projection(programs, modules, calls.iter().copied())?;
                validate_effect_and_capability_edges_against_calls(
                    modules,
                    edges,
                    calls.iter().copied(),
                )?;
                return Ok(());
            }
            let authenticated_calls = reconstruct_authenticated_call_edges(programs, modules)?;
            validate_retained_call_projection(programs, modules, &authenticated_calls)?;
            let mut emitted_calls = Vec::new();
            for edge in edges.iter().filter(|edge| edge.kind == "call") {
                push_edge_reference(&mut emitted_calls, edge)?;
            }
            emitted_calls.sort();
            if !emitted_calls.into_iter().eq(authenticated_calls.iter()) {
                return Err(vec![graph_error(
                    "SPX-G173",
                    "emitted workspace call edges disagree with authenticated AST/HIR occurrences",
                )]);
            }
            validate_effect_and_capability_edges_against_calls(
                modules,
                edges,
                authenticated_calls.iter(),
            )?;
            Ok(())
        },
    )
}

fn invariant_sites(
    source: &Program,
    module: &WorkspaceResolvedModule,
) -> Result<super::invariant_functions::Sites, Vec<Diagnostic>> {
    let mut sites = super::invariant_functions::Sites::default();
    for function in module.linked_functions() {
        sites.function(source, function)?;
    }
    for template in &module.function_templates {
        sites.template(source, template)?;
    }
    Ok(sites)
}

/// Reconstruct occurrences from authenticated source only. The compact and
/// owning validators consume the same occurrences independently of emitted edges.
struct AuthenticatedCall<'a> {
    caller_path: &'a str,
    caller: &'a str,
    /// The function whose expression identities these are: the caller, or the
    /// `#invariant` function of a calling record.
    owner: &'a str,
    target_path: &'a str,
    target: &'a str,
    site: &'static str,
    path: &'a str,
    alias: &'a str,
    ordinal: usize,
}

fn visit_authenticated_calls(
    programs: &[Program],
    modules: &[WorkspaceResolvedModule],
    mut visit: impl FnMut(AuthenticatedCall<'_>) -> Result<(), Vec<Diagnostic>>,
) -> Result<(), Vec<Diagnostic>> {
    let module_paths = modules
        .iter()
        .map(|module| (module.module.as_str(), module.path.as_str()))
        .collect::<BTreeMap<_, _>>();
    for program in programs {
        let function_uses = program
            .module_uses
            .iter()
            .filter(|item| item.kind == ModuleUseKind::Function)
            .map(|item| (item.alias.as_str(), item))
            .collect::<BTreeMap<_, _>>();
        if function_uses.is_empty() {
            continue;
        }
        let records = super::invariant_functions::derive(program)
            .map(|derived| (derived.invariant_id(), derived.record))
            .collect::<Vec<_>>();
        // A class owns its method bodies. Retained HIR lists them as functions,
        // so a body left out here is refused by the HIR comparison.
        let mut bodies = program.functions.iter().collect::<Vec<_>>();
        for class in &program.types {
            if let TypeDeclarationKind::Class { methods, .. } = &class.kind {
                bodies.extend(methods);
            }
        }
        let functions = bodies.iter().map(|function| {
            // Keep the historical per-function debit even for an unused import.
            let caller = crate::bounded_output::borrowed_clone_view(&function.stable_id);
            let sites = [
                ("requires", function.requires.as_slice()),
                ("body", std::slice::from_ref(&function.body)),
                ("ensures", function.ensures.as_slice()),
            ];
            (caller, caller, sites, function.params.as_slice())
        });
        let clauses = records.iter().map(|(owner, record)| {
            let sites = [
                ("requires", record.invariants()),
                ("body", &[][..]),
                ("ensures", &[][..]),
            ];
            (record.stable_id.as_str(), owner.as_str(), sites, &[][..])
        });
        for (caller, owner, sites, params) in functions.chain(clauses) {
            for (site, expressions) in sites {
                for (root_index, expression) in expressions.iter().enumerate() {
                    let root = match site {
                        "requires" => crate::bounded_output::budgeted_format(format_args!(
                            "requires.{root_index}"
                        )),
                        "body" => crate::bounded_output::budgeted_clone("body"),
                        "ensures" => crate::bounded_output::budgeted_format(format_args!(
                            "ensures.{root_index}"
                        )),
                        _ => unreachable!(),
                    };
                    let mut ordinal = 0usize;
                    super::source_callables::visit_import_sites(
                        expression,
                        &root,
                        params,
                        &function_uses,
                        false,
                        &mut |import, path| {
                            let call_ordinal = ordinal;
                            ordinal = ordinal
                                .checked_add(1)
                                .ok_or_else(|| vec![limit_error("calls", MAX_CALLS)])?;
                            let Some(module_use) = import else {
                                return Ok(());
                            };
                            let target_path = module_paths
                                .get(module_use.target_module.as_str())
                                .ok_or_else(|| {
                                vec![graph_error(
                                    "SPX-G173",
                                    "authenticated call target module has no retained path",
                                )]
                            })?;
                            visit(AuthenticatedCall {
                                caller_path: &program.path,
                                caller,
                                owner,
                                target_path,
                                target: &module_use.persistent_id,
                                site,
                                path,
                                alias: &module_use.alias,
                                ordinal: call_ordinal,
                            })
                        },
                    )?;
                }
            }
        }
    }
    Ok(())
}

fn reconstruct_authenticated_call_edges(
    programs: &[Program],
    modules: &[WorkspaceResolvedModule],
) -> Result<Vec<WorkspaceEdge>, Vec<Diagnostic>> {
    use crate::bounded_output::budgeted_clone;
    let mut calls = Vec::new();
    visit_authenticated_calls(programs, modules, |call| {
        push_edge(
            &mut calls,
            WorkspaceEdge {
                caller_path: budgeted_clone(call.caller_path),
                caller: budgeted_clone(call.caller),
                target_path: budgeted_clone(call.target_path),
                target: budgeted_clone(call.target),
                kind: "call",
                site: call.site,
                expression: call.expression().into_boxed_str().into_string(),
                ast_path: budgeted_clone(call.path),
                alias: budgeted_clone(call.alias),
                ordinal: call.ordinal,
            },
        )
    })?;
    calls.sort();
    Ok(calls)
}

fn validate_retained_call_projection<'a>(
    programs: &[Program],
    modules: &[WorkspaceResolvedModule],
    authenticated_calls: impl IntoIterator<Item = &'a WorkspaceEdge>,
) -> Result<(), Vec<Diagnostic>> {
    let mut actual = Vec::new();
    for module in modules {
        let source = programs
            .iter()
            .find(|program| program.module == module.module)
            .expect("retained module belongs to authenticated source");
        let sites = invariant_sites(source, module)?;
        let imported_targets = source
            .module_uses
            .iter()
            .filter(|item| item.kind == ModuleUseKind::Function)
            .map(|item| item.persistent_id.as_str())
            .collect::<BTreeSet<_>>();
        for function in &module.functions {
            collect_retained_call_projection(
                function.id.as_str(),
                &function.requires,
                &function.body,
                &function.ensures,
                &imported_targets,
                &sites,
                &mut actual,
            )?;
        }
        for function in module.invariants() {
            collect_retained_call_projection(
                super::invariant_functions::invariant_owner(function)
                    .unwrap_or(function.id.as_str()),
                &function.requires,
                &function.body,
                &function.ensures,
                &imported_targets,
                &sites,
                &mut actual,
            )?;
        }
        for template in &module.function_templates {
            collect_retained_call_projection(
                template.id.as_str(),
                &template.requires,
                &template.body,
                &template.ensures,
                &imported_targets,
                &sites,
                &mut actual,
            )?;
        }
    }
    let mut expected = Vec::new();
    for edge in authenticated_calls {
        reserve_builder_structure(std::mem::size_of::<(&str, &str, &str)>())?;
        expected.push((
            edge.caller.as_str(),
            std::borrow::Cow::Borrowed(edge.expression.as_str()),
            edge.target.as_str(),
        ));
    }
    expected.sort();
    actual.sort();
    if actual != expected {
        return Err(vec![graph_error(
            "SPX-G173",
            "authenticated workspace call occurrences disagree with retained HIR",
        )]);
    }
    Ok(())
}

fn collect_retained_call_projection<'a>(
    owner: &'a str,
    requires: &'a [hir::ResolvedExpr],
    body: &'a hir::ResolvedExpr,
    ensures: &'a [hir::ResolvedExpr],
    imported_targets: &BTreeSet<&str>,
    sites: &super::invariant_functions::Sites,
    output: &mut Vec<(&'a str, std::borrow::Cow<'a, str>, &'a str)>,
) -> Result<(), Vec<Diagnostic>> {
    let mut error = None;
    for expression in requires.iter().chain(std::iter::once(body)).chain(ensures) {
        visit_resolved_calls(expression, &mut |expression, target| {
            if error.is_none() && imported_targets.contains(target.as_str()) {
                if let Err(diagnostics) =
                    reserve_builder_structure(std::mem::size_of::<(&str, &str, &str)>())
                {
                    error = Some(diagnostics);
                    return;
                }
                output.push((owner, sites.source(expression.id.as_str()), target.as_str()));
            }
        });
    }
    match error {
        Some(diagnostics) => Err(diagnostics),
        None => Ok(()),
    }
}

pub(super) fn validate_effect_and_capability_edges(
    modules: &[WorkspaceResolvedModule],
    edges: &[WorkspaceEdge],
) -> Result<(), Vec<Diagnostic>> {
    let mut calls = Vec::new();
    for edge in edges.iter().filter(|edge| edge.kind == "call") {
        push_edge_reference(&mut calls, edge)?;
    }
    validate_effect_and_capability_edges_against_calls(modules, edges, calls)
}

fn validate_effect_and_capability_edges_against_calls<'a>(
    modules: &[WorkspaceResolvedModule],
    edges: &[WorkspaceEdge],
    authenticated_calls: impl IntoIterator<Item = &'a WorkspaceEdge>,
) -> Result<(), Vec<Diagnostic>> {
    let mut modules_by_path = BTreeMap::new();
    let mut target_functions = BTreeMap::new();
    let mut target_effects = BTreeMap::new();
    let mut caller_effects = BTreeMap::new();
    let mut module_permits = BTreeMap::new();
    for module in modules {
        if modules_by_path
            .insert(module.path.as_str(), module)
            .is_some()
        {
            return Err(vec![graph_error(
                "SPX-G173",
                "retained workspace module paths are not unique",
            )]);
        }
        let permits = module
            .permits
            .iter()
            .map(String::as_str)
            .collect::<BTreeSet<_>>();
        if permits.len() != module.permits.len()
            || module_permits
                .insert(module.module.as_str(), permits)
                .is_some()
        {
            return Err(vec![graph_error(
                "SPX-G173",
                "retained workspace module capability authority is not canonical",
            )]);
        }
        for function in &module.functions {
            let effects = function
                .effects
                .iter()
                .map(String::as_str)
                .collect::<BTreeSet<_>>();
            if effects.len() != function.effects.len() {
                return Err(vec![graph_error(
                    "SPX-G173",
                    "retained workspace function effects are not canonical",
                )]);
            }
            if target_functions
                .insert(function.id.as_str(), module)
                .is_some()
                || target_effects
                    .insert(function.id.as_str(), function.effects.as_slice())
                    .is_some()
                || caller_effects
                    .insert((module.module.as_str(), function.id.as_str()), effects)
                    .is_some()
            {
                return Err(vec![graph_error(
                    "SPX-G173",
                    "retained workspace function authority is duplicated",
                )]);
            }
        }
        // A record owns the calls of its own clauses, which have no effects.
        for record in module
            .invariants()
            .filter_map(super::invariant_functions::invariant_owner)
        {
            if caller_effects
                .insert((module.module.as_str(), record), BTreeSet::new())
                .is_some()
            {
                return Err(vec![graph_error(
                    "SPX-G173",
                    "retained workspace record invariant authority is duplicated",
                )]);
            }
        }
        for template in &module.function_templates {
            let effects = template
                .effects
                .iter()
                .map(String::as_str)
                .collect::<BTreeSet<_>>();
            if effects.len() != template.effects.len() {
                return Err(vec![graph_error(
                    "SPX-G173",
                    "retained workspace template effects are not canonical",
                )]);
            }
            if target_functions
                .insert(template.id.as_str(), module)
                .is_some()
                || target_effects
                    .insert(template.id.as_str(), template.effects.as_slice())
                    .is_some()
                || caller_effects
                    .insert((module.module.as_str(), template.id.as_str()), effects)
                    .is_some()
            {
                return Err(vec![graph_error(
                    "SPX-G173",
                    "retained workspace callable authority is duplicated",
                )]);
            }
        }
    }

    let mut calls = BTreeMap::new();
    let mut actual_effects = BTreeMap::<CallOccurrenceKey<'_>, BTreeSet<&str>>::new();
    for call in authenticated_calls {
        if calls
            .insert(CallOccurrenceKey::from_edge(call), call)
            .is_some()
        {
            return Err(vec![graph_error(
                "SPX-G173",
                "authenticated workspace call occurrence is duplicated",
            )]);
        }
    }
    for edge in edges {
        if edge.kind == "effect_requirement"
            && !actual_effects
                .entry(CallOccurrenceKey::from_edge(edge))
                .or_default()
                .insert(edge.target.as_str())
        {
            return Err(vec![graph_error(
                "SPX-G173",
                "workspace call effect requirement is duplicated",
            )]);
        }
    }

    for (occurrence, call) in calls {
        let caller_module = modules_by_path.get(occurrence.caller_path).ok_or_else(|| {
            vec![graph_error(
                "SPX-G173",
                "workspace call path has no retained module authority",
            )]
        })?;
        let target_module = target_functions.get(call.target.as_str()).ok_or_else(|| {
            vec![graph_error(
                "SPX-G173",
                "workspace call target has no retained function authority",
            )]
        })?;
        let required = target_effects
            .get(call.target.as_str())
            .expect("retained target effect authority was indexed");
        if target_module.path != call.target_path {
            return Err(vec![graph_error(
                "SPX-G173",
                "workspace call target path disagrees with retained authority",
            )]);
        }
        let actual = actual_effects.remove(&occurrence).unwrap_or_default();
        if actual.len() != required.len()
            || required
                .iter()
                .any(|effect| !actual.contains(effect.as_str()))
        {
            return Err(vec![graph_error(
                "SPX-G173",
                "workspace call effect requirements disagree with retained target HIR",
            )]);
        }
        let declared = caller_effects
            .get(&(caller_module.module.as_str(), occurrence.caller))
            .ok_or_else(|| {
                vec![graph_error(
                    "SPX-G173",
                    "workspace call owner has no retained callable authority",
                )]
            })?;
        let permits = module_permits
            .get(caller_module.module.as_str())
            .expect("retained module permit authority was indexed");
        if required
            .iter()
            .any(|effect| !declared.contains(effect.as_str()) || !permits.contains(effect.as_str()))
        {
            return Err(vec![graph_error(
                "SPX-G173",
                "workspace caller effect/capability authority join disagrees",
            )]);
        }
    }
    if !actual_effects.is_empty() {
        return Err(vec![graph_error(
            "SPX-G173",
            "workspace effect requirement has no exact call occurrence",
        )]);
    }

    capability_projection::validate(modules, edges)
}

fn collect_resolved_signature_sites<'a>(
    owner: &'a hir::DeclarationId,
    params: &'a [hir::ResolvedParam],
    result: &'a hir::ResolvedType,
    imported: &BTreeSet<&str>,
    out: &mut Vec<type_projection::TypeSite<'a>>,
) -> Result<(), Vec<Diagnostic>> {
    for (index, param) in params.iter().enumerate() {
        let path =
            crate::bounded_output::budgeted_format(format_args!("function.{owner}.param.{index}"));
        collect_resolved_type_sites(owner.as_str(), &param.ty, &path, None, imported, out)?;
    }
    let path = crate::bounded_output::budgeted_format(format_args!("function.{owner}.return"));
    collect_resolved_type_sites(owner.as_str(), result, &path, None, imported, out)?;
    Ok(())
}

fn collect_resolved_type_sites<'a>(
    owner: &'a str,
    ty: &'a hir::ResolvedType,
    path: &str,
    expression: Option<&'a str>,
    imported: &BTreeSet<&str>,
    out: &mut Vec<type_projection::TypeSite<'a>>,
) -> Result<(), Vec<Diagnostic>> {
    let hir::ResolvedType::Nominal {
        declaration,
        arguments,
    } = ty
    else {
        return Ok(());
    };
    if imported.contains(declaration.as_str()) {
        type_projection::TypeSite::push(out, owner, expression, path, declaration.as_str())?;
    }
    for (index, argument) in arguments.iter().enumerate() {
        collect_resolved_type_sites(
            owner,
            argument,
            &crate::bounded_output::budgeted_format(format_args!("{path}.argument.{index}")),
            expression,
            imported,
            out,
        )?;
    }
    Ok(())
}

fn collect_resolved_function_type_sites<'a>(
    owner: &'a hir::DeclarationId,
    requires: &'a [hir::ResolvedExpr],
    body: &'a hir::ResolvedExpr,
    ensures: &'a [hir::ResolvedExpr],
    imported: &BTreeSet<&str>,
    out: &mut Vec<type_projection::TypeSite<'a>>,
) -> Result<(), Vec<Diagnostic>> {
    for (root, expression) in requires
        .iter()
        .enumerate()
        .map(|(index, expression)| {
            (
                crate::bounded_output::budgeted_format(format_args!("requires.{index}")),
                expression,
            )
        })
        .chain(std::iter::once((
            crate::bounded_output::budgeted_clone("body"),
            body,
        )))
        .chain(ensures.iter().enumerate().map(|(index, expression)| {
            (
                crate::bounded_output::budgeted_format(format_args!("ensures.{index}")),
                expression,
            )
        }))
    {
        collect_resolved_expression_type_sites(owner, expression, &root, imported, out)?;
    }
    Ok(())
}

fn collect_resolved_expression_type_sites<'a>(
    owner: &'a hir::DeclarationId,
    expression: &'a hir::ResolvedExpr,
    path: &str,
    imported: &BTreeSet<&str>,
    out: &mut Vec<type_projection::TypeSite<'a>>,
) -> Result<(), Vec<Diagnostic>> {
    let expression_id = expression.id.as_str();
    match &expression.kind {
        hir::ResolvedExprKind::Closure {
            parameters, body, ..
        } => {
            for (index, parameter) in parameters.iter().enumerate() {
                collect_resolved_type_sites(
                    owner.as_str(),
                    &parameter.ty,
                    &crate::bounded_output::budgeted_format(format_args!(
                        "{path}.closure.param.{index}"
                    )),
                    Some(expression_id),
                    imported,
                    out,
                )?;
            }
            if let hir::ResolvedType::Function { result, .. } = &expression.ty {
                collect_resolved_type_sites(
                    owner.as_str(),
                    result,
                    &crate::bounded_output::budgeted_format(format_args!("{path}.closure.result")),
                    Some(expression_id),
                    imported,
                    out,
                )?;
            }
            collect_resolved_expression_type_sites(
                owner,
                body,
                &crate::bounded_output::budgeted_format(format_args!("{path}.closure.body")),
                imported,
                out,
            )?;
        }
        hir::ResolvedExprKind::ByteRange {
            source, start, end, ..
        } => {
            collect_resolved_expression_type_sites(
                owner,
                source,
                &crate::bounded_output::budgeted_format(format_args!("{path}.source")),
                imported,
                out,
            )?;
            collect_resolved_expression_type_sites(
                owner,
                start,
                &crate::bounded_output::budgeted_format(format_args!("{path}.start")),
                imported,
                out,
            )?;
            collect_resolved_expression_type_sites(
                owner,
                end,
                &crate::bounded_output::budgeted_format(format_args!("{path}.end")),
                imported,
                out,
            )?;
        }
        hir::ResolvedExprKind::String(_) | hir::ResolvedExprKind::BorrowedUtf8Literal(_) => {}
        hir::ResolvedExprKind::ArrayU8(_)
        | hir::ResolvedExprKind::RepeatArrayU8 { .. }
        | hir::ResolvedExprKind::BorrowPlace { .. }
        | hir::ResolvedExprKind::FunctionReference { .. } => {}
        hir::ResolvedExprKind::Call {
            type_arguments,
            args,
            ..
        } => {
            for (index, argument) in type_arguments.iter().enumerate() {
                collect_resolved_type_sites(
                    owner.as_str(),
                    argument,
                    &crate::bounded_output::budgeted_format(format_args!(
                        "{path}.type_argument.{index}"
                    )),
                    Some(expression_id),
                    imported,
                    out,
                )?;
            }
            for (index, argument) in args.iter().enumerate() {
                collect_resolved_expression_type_sites(
                    owner,
                    argument,
                    &crate::vec_ops::string_slot::argument_path(expression, path, index),
                    imported,
                    out,
                )?;
            }
        }
        hir::ResolvedExprKind::VecFieldRead {
            element,
            bytes,
            args,
            ..
        } => {
            let call_path = if *bytes {
                std::borrow::Cow::Owned(crate::bounded_output::budgeted_format(format_args!(
                    "{path}.arg.0"
                )))
            } else {
                std::borrow::Cow::Borrowed(path)
            };
            let type_path =
                crate::bounded_output::budgeted_format(format_args!("{call_path}.type_argument.0"));
            if *bytes {
                let inner_identity = hir::budgeted_workspace_expression_identity(owner, &call_path);
                if crate::bounded_output::active_refused() {
                    return Err(vec![limit_error(
                        "builder_bytes",
                        super::active_builder_limit(),
                    )]);
                }
                type_projection::collect_reconstructed_sites(
                    owner,
                    element,
                    &type_path,
                    &inner_identity,
                    imported,
                    out,
                )?;
            } else {
                collect_resolved_type_sites(
                    owner.as_str(),
                    element,
                    &type_path,
                    Some(expression_id),
                    imported,
                    out,
                )?;
            }
            for (index, argument) in args.iter().enumerate() {
                collect_resolved_expression_type_sites(
                    owner,
                    argument,
                    &crate::bounded_output::budgeted_format(format_args!(
                        "{call_path}.arg.{index}"
                    )),
                    imported,
                    out,
                )?;
            }
        }
        // A lent row is authored as a bare name: no type spelling, and its
        // two children are synthetic places of existing bindings.
        hir::ResolvedExprKind::RowLoan { .. } => {}
        hir::ResolvedExprKind::LiteralFormat { args, .. } => {
            for (index, argument) in args.iter().enumerate() {
                collect_resolved_expression_type_sites(
                    owner,
                    argument,
                    &crate::bounded_output::budgeted_format(format_args!(
                        "{path}.arg.{}",
                        index + 1
                    )),
                    imported,
                    out,
                )?;
            }
        }
        hir::ResolvedExprKind::Invoke { callable, args } => {
            collect_resolved_expression_type_sites(
                owner,
                callable,
                &crate::bounded_output::budgeted_format(format_args!("{path}.callable")),
                imported,
                out,
            )?;
            for (index, argument) in args.iter().enumerate() {
                collect_resolved_expression_type_sites(
                    owner,
                    argument,
                    &crate::bounded_output::budgeted_format(format_args!("{path}.arg.{index}")),
                    imported,
                    out,
                )?;
            }
        }
        hir::ResolvedExprKind::NativeRustImportCall(call) => {
            for (index, argument) in call.args.iter().enumerate() {
                collect_resolved_expression_type_sites(
                    owner,
                    argument,
                    &crate::bounded_output::budgeted_format(format_args!(
                        "{path}.native_rust_arg.{index}"
                    )),
                    imported,
                    out,
                )?;
            }
        }
        hir::ResolvedExprKind::HostCommandCall(call) => {
            for (index, argument) in call.args.iter().enumerate() {
                collect_resolved_expression_type_sites(
                    owner,
                    argument,
                    &crate::bounded_output::budgeted_format(format_args!(
                        "{path}.host_command_arg.{index}"
                    )),
                    imported,
                    out,
                )?;
            }
        }
        hir::ResolvedExprKind::LexicalExit { value: None, .. } => {}
        hir::ResolvedExprKind::LexicalExit {
            value: Some(value), ..
        }
        | hir::ResolvedExprKind::Unary { value, .. } => collect_resolved_expression_type_sites(
            owner,
            value,
            &crate::bounded_output::budgeted_format(format_args!("{path}.value")),
            imported,
            out,
        )?,
        hir::ResolvedExprKind::Binary { left, right, .. } => {
            collect_resolved_expression_type_sites(
                owner,
                left,
                &crate::bounded_output::budgeted_format(format_args!("{path}.left")),
                imported,
                out,
            )?;
            collect_resolved_expression_type_sites(
                owner,
                right,
                &crate::bounded_output::budgeted_format(format_args!("{path}.right")),
                imported,
                out,
            )?;
        }
        hir::ResolvedExprKind::Block { statements, tail }
        | hir::ResolvedExprKind::VecConstructor {
            statements, tail, ..
        } => {
            for (index, statement) in statements.iter().enumerate() {
                let statement_path =
                    crate::bounded_output::budgeted_format(format_args!("{path}.s{index}"));
                if type_reference::collect_authored_for_own(
                    owner,
                    statement,
                    &statement_path,
                    imported,
                    out,
                )? {
                    continue;
                }
                for child_index in 0..statement.child_count() {
                    let segment = if hir::lexical_exit::is_loop_statement(statement) {
                        if child_index == 0 {
                            "condition"
                        } else {
                            "body"
                        }
                    } else {
                        "value"
                    };
                    collect_resolved_expression_type_sites(
                        owner,
                        statement
                            .child(child_index)
                            .expect("resolved statement child count is canonical"),
                        &crate::bounded_output::budgeted_format(format_args!(
                            "{path}.s{index}.{segment}"
                        )),
                        imported,
                        out,
                    )?;
                }
            }
            collect_resolved_expression_type_sites(
                owner,
                tail,
                &crate::bounded_output::budgeted_format(format_args!("{path}.tail")),
                imported,
                out,
            )?;
        }
        hir::ResolvedExprKind::If {
            condition,
            then_branch,
            else_branch,
        } => {
            for (suffix, child) in [
                ("condition", condition.as_ref()),
                ("then", then_branch.as_ref()),
                ("else", else_branch.as_ref()),
            ] {
                collect_resolved_expression_type_sites(
                    owner,
                    child,
                    &crate::bounded_output::budgeted_format(format_args!("{path}.{suffix}")),
                    imported,
                    out,
                )?;
            }
        }
        hir::ResolvedExprKind::ConstructRecord { fields, .. }
        | hir::ResolvedExprKind::ConstructVariant { fields, .. } => {
            collect_resolved_type_sites(
                owner.as_str(),
                &expression.ty,
                &crate::bounded_output::budgeted_format(format_args!("{path}.type")),
                Some(expression_id),
                imported,
                out,
            )?;
            for (index, field) in fields.iter().enumerate() {
                collect_resolved_expression_type_sites(
                    owner,
                    &field.value,
                    &crate::bounded_output::budgeted_format(format_args!(
                        "{path}.field.{index}.value"
                    )),
                    imported,
                    out,
                )?;
            }
        }
        hir::ResolvedExprKind::Match {
            scrutinee, arms, ..
        } => {
            collect_resolved_expression_type_sites(
                owner,
                scrutinee,
                &crate::bounded_output::budgeted_format(format_args!("{path}.scrutinee")),
                imported,
                out,
            )?;
            for (index, arm) in arms.iter().enumerate() {
                collect_resolved_pattern_type_sites(
                    owner.as_str(),
                    &arm.pattern,
                    &crate::bounded_output::budgeted_format(format_args!(
                        "{path}.arm.{index}.pattern"
                    )),
                    expression_id,
                    imported,
                    out,
                )?;
                if let Some(guard) = &arm.guard {
                    collect_resolved_expression_type_sites(
                        owner,
                        guard,
                        &crate::bounded_output::budgeted_format(format_args!(
                            "{path}.arm.{index}.guard"
                        )),
                        imported,
                        out,
                    )?;
                }
                collect_resolved_expression_type_sites(
                    owner,
                    &arm.value,
                    &crate::bounded_output::budgeted_format(format_args!(
                        "{path}.arm.{index}.value"
                    )),
                    imported,
                    out,
                )?;
            }
        }
        hir::ResolvedExprKind::Try { operand, .. }
        | hir::ResolvedExprKind::TryOption { operand, .. } => {
            collect_resolved_expression_type_sites(
                owner,
                operand,
                &crate::bounded_output::budgeted_format(format_args!("{path}.operand")),
                imported,
                out,
            )?;
        }
        hir::ResolvedExprKind::UpdateRecord { base, fields, .. } => {
            collect_resolved_expression_type_sites(
                owner,
                base,
                &crate::bounded_output::budgeted_format(format_args!("{path}.base")),
                imported,
                out,
            )?;
            for (index, field) in fields.iter().enumerate() {
                collect_resolved_expression_type_sites(
                    owner,
                    &field.value,
                    &crate::bounded_output::budgeted_format(format_args!(
                        "{path}.field.{index}.value"
                    )),
                    imported,
                    out,
                )?;
            }
        }
        hir::ResolvedExprKind::Project { base, .. } => collect_resolved_expression_type_sites(
            owner,
            base,
            &crate::bounded_output::budgeted_format(format_args!("{path}.base")),
            imported,
            out,
        )?,
        hir::ResolvedExprKind::Upcast { source }
        | hir::ResolvedExprKind::Yield { request: source } => {
            collect_resolved_expression_type_sites(
                owner,
                source,
                &crate::bounded_output::budgeted_format(format_args!("{path}.source")),
                imported,
                out,
            )?
        }
        hir::ResolvedExprKind::Int(_)
        | hir::ResolvedExprKind::Int32(_)
        | hir::ResolvedExprKind::Uint32(_)
        | hir::ResolvedExprKind::Char(_)
        | hir::ResolvedExprKind::Uint8(_)
        | hir::ResolvedExprKind::Usize(_)
        | hir::ResolvedExprKind::Float32(_)
        | hir::ResolvedExprKind::Float64(_)
        | hir::ResolvedExprKind::Bool(_)
        | hir::ResolvedExprKind::Place(_) => {}
    }
    Ok(())
}

fn collect_resolved_pattern_type_sites<'a>(
    owner: &'a str,
    pattern: &'a hir::ResolvedMatchPattern,
    path: &str,
    expression: &'a str,
    imported: &BTreeSet<&str>,
    out: &mut Vec<type_projection::TypeSite<'a>>,
) -> Result<(), Vec<Diagnostic>> {
    match pattern {
        hir::ResolvedMatchPattern::Variant { variant, .. } => {
            if imported.contains(variant.as_str()) {
                type_projection::TypeSite::push(
                    out,
                    owner,
                    Some(expression),
                    path,
                    variant.as_str(),
                )?;
            }
        }
        hir::ResolvedMatchPattern::Record { record, fields, .. } => {
            if imported.contains(record.as_str()) {
                type_projection::TypeSite::push(
                    out,
                    owner,
                    Some(expression),
                    path,
                    record.as_str(),
                )?;
            }
            for (index, field) in fields.iter().enumerate() {
                collect_resolved_record_pattern_type_sites(
                    owner,
                    &field.pattern,
                    &crate::bounded_output::budgeted_format(format_args!(
                        "{path}.field.{index}.pattern"
                    )),
                    expression,
                    imported,
                    out,
                )?;
            }
        }
        hir::ResolvedMatchPattern::Wildcard => {}
        // Refutable Match v1: scalar patterns contribute no named-type sites.
        hir::ResolvedMatchPattern::Literal(_) | hir::ResolvedMatchPattern::Binding(_) => {}
        hir::ResolvedMatchPattern::Or(alternatives) => {
            for (index, alternative) in alternatives.iter().enumerate() {
                collect_resolved_pattern_type_sites(
                    owner,
                    alternative,
                    &crate::bounded_output::budgeted_format(format_args!(
                        "{path}.alternative.{index}"
                    )),
                    expression,
                    imported,
                    out,
                )?;
            }
        }
    }
    Ok(())
}

fn collect_resolved_record_pattern_type_sites<'a>(
    owner: &'a str,
    pattern: &'a hir::ResolvedRecordMatchFieldPattern,
    path: &str,
    expression: &'a str,
    imported: &BTreeSet<&str>,
    out: &mut Vec<type_projection::TypeSite<'a>>,
) -> Result<(), Vec<Diagnostic>> {
    let hir::ResolvedRecordMatchFieldPattern::Record { record, fields, .. } = pattern else {
        return Ok(());
    };
    if imported.contains(record.as_str()) {
        type_projection::TypeSite::push(out, owner, Some(expression), path, record.as_str())?;
    }
    for (index, field) in fields.iter().enumerate() {
        collect_resolved_record_pattern_type_sites(
            owner,
            &field.pattern,
            &crate::bounded_output::budgeted_format(format_args!("{path}.field.{index}.pattern")),
            expression,
            imported,
            out,
        )?;
    }
    Ok(())
}

/// Exact Native Rust interfaces one scalar Project closure retains, with the
/// union of their imports' declared effects.
///
/// The scalar linker profile has no callable ABI for an ordinary interface
/// import, so this inventory is empty for every other Project profile and the
/// admission and linking of those profiles is unchanged.
pub(super) struct ScalarNativeImports {
    interfaces: Vec<hir::ResolvedInterface>,
    effects: BTreeSet<String>,
}

/// Select the Native Rust import inventory the scalar Project profile retains
/// beside its linked closure.
pub(super) fn scalar_native_imports<'a>(
    profile: crate::project::ProjectProfile,
    interfaces: impl IntoIterator<Item = &'a hir::ResolvedInterface>,
) -> ScalarNativeImports {
    if profile != crate::project::ProjectProfile::ScalarV1 {
        return ScalarNativeImports {
            interfaces: Vec::new(),
            effects: BTreeSet::new(),
        };
    }
    let interfaces = interfaces.into_iter().cloned().collect::<Vec<_>>();
    let effects = interfaces
        .iter()
        .flat_map(|interface| &interface.imports)
        .filter(|import| import.native_rust)
        .flat_map(|import| import.effects.iter().cloned())
        .collect();
    ScalarNativeImports {
        interfaces,
        effects,
    }
}

pub(super) fn scalar_web_entrypoint(
    profile: crate::project::ProjectProfile,
    available: &BTreeMap<hir::DeclarationId, hir::LinkedScalarFunction>,
    ordinary_entrypoint: &hir::DeclarationId,
    selected_root: &str,
) -> hir::DeclarationId {
    if profile != crate::project::ProjectProfile::ScalarV1 {
        return ordinary_entrypoint.clone();
    }
    available
        .get_key_value(selected_root)
        .filter(|(_, linked)| {
            linked.function.params.is_empty()
                && linked.function.return_type == hir::ResolvedType::I64
        })
        .map(|(id, _)| id.clone())
        .unwrap_or_else(|| ordinary_entrypoint.clone())
}

/// Bind one retained declaration to its authenticated Phase-A fact. Both an
/// absent fact and a disagreeing or repeated one fail closed.
#[cfg(test)]
mod environment_profile_tests {
    use super::{project_effects_admitted, scalar_native_imports};
    use crate::project::ProjectProfile;

    #[test]
    fn environment_workspace_effect_lane_is_explicit_and_closed() {
        let profile = ProjectProfile::EnvironmentIoV1;
        let natives = scalar_native_imports(profile, std::iter::empty());
        for effect in crate::project::PROJECT_ENVIRONMENT_CAPABILITIES_V1 {
            assert!(project_effects_admitted(
                profile,
                &[effect.to_owned()],
                &natives
            ));
        }
        for effect in [
            "fs.read",
            "fs.write",
            "net.connect",
            "process.environment.write",
        ] {
            assert!(!project_effects_admitted(
                profile,
                &[effect.to_owned()],
                &natives
            ));
        }
        for old in [
            ProjectProfile::ScalarV1,
            ProjectProfile::UsefulDataV1,
            ProjectProfile::UsefulDataV2,
            ProjectProfile::OwnedDataApiV1,
            ProjectProfile::LanguageCommandIoV1,
            ProjectProfile::LineCommandIoV1,
            ProjectProfile::FilesystemIoV1,
            ProjectProfile::FilesystemIoV2,
        ] {
            let natives = scalar_native_imports(old, std::iter::empty());
            assert!(!project_effects_admitted(
                old,
                &[crate::environment_ops::EFFECT.to_owned()],
                &natives
            ));
        }
    }
}

#[cfg(test)]
mod profile_join_tests;
