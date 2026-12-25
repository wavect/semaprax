//! The operation facts of a Project that is already checked.
//!
//! A rename compares its base with its candidate. Both are complete checked
//! Projects, so their retained modules, declarations and edges are read here
//! and no graph is built again for them. The occurrence join and the
//! fingerprints are those of a graph built for the Operations route.
use super::{
    authenticated_declaration_fingerprints, dependency_pruning, graph_error, hir,
    project_operation_sidecar, Diagnostic, Program, WorkspaceDeclarationFact,
    WorkspaceGraphChangeDeclaration, WorkspaceGraphChangeModule,
    WorkspaceGraphProjectionDeclaration, WorkspaceGraphProjectionModule, WorkspaceOperationSidecar,
    WorkspaceSource,
};
use std::collections::BTreeMap;

pub(crate) struct RetainedOperationModule {
    path: String,
    pub(crate) module: String,
    source_graph_schema: String,
    permits: Vec<String>,
}

pub(crate) struct RetainedOperationFacts {
    pub(crate) modules: Vec<RetainedOperationModule>,
    pub(crate) declarations: Vec<WorkspaceGraphChangeDeclaration>,
    pub(crate) sidecar: WorkspaceOperationSidecar,
}

impl RetainedOperationFacts {
    /// Whether a graph built from other sources has these modules.
    pub(crate) fn same_modules(&self, modules: &[WorkspaceGraphChangeModule]) -> bool {
        self.modules.iter().eq(modules.iter())
    }
}

impl PartialEq<WorkspaceGraphChangeModule> for RetainedOperationModule {
    fn eq(&self, module: &WorkspaceGraphChangeModule) -> bool {
        self.path == module.path
            && self.module == module.module
            && self.source_graph_schema == module.source_graph_schema
            && self.permits == module.permits
    }
}

/// `programs` and `sources` are the complete parsed sources of the Project in
/// one order. The functions of a dependency that its build left out are left
/// out here by the same rule.
pub(crate) fn retained_operation_facts(
    mut programs: Vec<Program>,
    sources: &[WorkspaceSource],
    modules: &[WorkspaceGraphProjectionModule],
    declarations: &[WorkspaceGraphProjectionDeclaration],
) -> Result<RetainedOperationFacts, Vec<Diagnostic>> {
    dependency_pruning::prune(&mut programs, sources);
    let facts = declarations
        .iter()
        .map(|declaration| {
            let fact = WorkspaceDeclarationFact {
                kind: declaration.kind,
                origin: declaration.origin,
                owner: declaration.owner.clone(),
                path: declaration.path.clone(),
                module: declaration.module.clone(),
            };
            (declaration.id.clone(), fact)
        })
        .collect::<BTreeMap<_, _>>();
    let mut fingerprints = authenticated_declaration_fingerprints(&programs, sources, &facts)?;
    let declarations = facts
        .into_iter()
        .map(|(id, fact)| {
            let semantic_fingerprint = if fact.origin == hir::IdentityOrigin::CompilerOwned {
                String::new()
            } else {
                fingerprints.remove(&id).ok_or_else(|| {
                    vec![graph_error(
                        "SPX-G173",
                        "retained declaration fingerprint is absent",
                    )]
                })?
            };
            Ok(WorkspaceGraphChangeDeclaration {
                id,
                kind: fact.kind,
                origin: fact.origin,
                owner: fact.owner,
                path: fact.path,
                module: fact.module,
                semantic_fingerprint,
            })
        })
        .collect::<Result<Vec<_>, Vec<Diagnostic>>>()?;
    if !fingerprints.is_empty() {
        return Err(vec![graph_error(
            "SPX-G173",
            "retained fingerprints contain unknown declarations",
        )]);
    }
    Ok(RetainedOperationFacts {
        modules: modules
            .iter()
            .map(|module| RetainedOperationModule {
                path: module.path().to_owned(),
                module: module.module().to_owned(),
                source_graph_schema: module.source_graph_schema().to_owned(),
                permits: module.permits().to_vec(),
            })
            .collect(),
        declarations,
        sidecar: project_operation_sidecar(&programs, sources, modules, true)?,
    })
}
