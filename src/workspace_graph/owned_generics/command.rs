//! Generic functions in Projects with a Useful Data command profile.
use super::*;
use crate::project::ProjectProfile;

/// The profiles whose linker keeps generic functions of the Project's modules.
pub(in crate::workspace_graph) fn links_generics(profile: ProjectProfile) -> bool {
    matches!(
        profile,
        ProjectProfile::UsefulDataCommandV1 | ProjectProfile::UsefulDataCommandV2
    )
}

/// Whether a module declares only functions, and each generic one, with each of
/// its instances, stays inside the command profile.
pub(in crate::workspace_graph) fn shape_admitted(
    profile: ProjectProfile,
    module: &WorkspaceResolvedModule,
) -> bool {
    links_generics(profile)
        && module.types.is_empty()
        && module.interfaces.is_empty()
        && module
            .function_templates
            .iter()
            .all(hir::command_generic_template_admitted)
        && module
            .function_instances
            .iter()
            .all(hir::command_generic_instance_admitted)
}

fn declares_generics(modules: &[WorkspaceResolvedModule]) -> bool {
    modules
        .iter()
        .any(|module| module.function_templates.iter().next().is_some())
}

/// The closure of the entry's functions and the selected roots, through generic
/// calls too. A Project without a generic function keeps its plain walk.
pub(in crate::workspace_graph) fn select_roots(
    profile: ProjectProfile,
    modules: &[WorkspaceResolvedModule],
    declarations: &BTreeMap<String, WorkspaceDeclarationFact>,
    available: &BTreeMap<hir::DeclarationId, hir::LinkedScalarFunction>,
    entry_functions: &[hir::ResolvedFunction],
    additional_roots: &[String],
) -> Result<Option<OwnedGenericClosure>, Vec<Diagnostic>> {
    if !links_generics(profile) || !declares_generics(modules) {
        return Ok(None);
    }
    let mut roots = entry_functions
        .iter()
        .map(|function| function.id.clone())
        .collect::<BTreeSet<_>>();
    roots.extend(
        additional_roots
            .iter()
            .map(|root| selected_root_identity(available, root)),
    );
    select_scalar_generic_closure(modules, declarations, available, roots).map(Some)
}

/// The templates and instances that these functions reach.
pub(in crate::workspace_graph) fn retained(
    modules: &[WorkspaceResolvedModule],
    declarations: &BTreeMap<String, WorkspaceDeclarationFact>,
    functions: &[hir::LinkedScalarFunction],
) -> Result<hir::LinkedCommandGenerics, Vec<Diagnostic>> {
    if !declares_generics(modules) {
        return Ok(hir::LinkedCommandGenerics::default());
    }
    let parts = retained_scalar_generics(modules, declarations, functions, Vec::new())?;
    let templates = parts
        .function_templates
        .into_iter()
        .map(|template| {
            declarations
                .get(template.id.as_str())
                .map(|fact| (template, fact.origin))
                .ok_or_else(|| {
                    vec![graph_error(
                        "SPX-G173",
                        "workspace generic function is absent from declaration facts",
                    )]
                })
        })
        .collect::<Result<_, _>>()?;
    Ok(hir::LinkedCommandGenerics {
        templates,
        instances: parts.function_instances,
    })
}
