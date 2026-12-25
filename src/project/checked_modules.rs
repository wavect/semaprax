//! Every checked function of a Project's sources, for advisory reviews.
//!
//! The entry, test and public programs of a [`ProjectRevision`] hold only the
//! functions they reach. A review reads all of them, so [`CheckedModules`]
//! resolves the retained sources once more. It has no other authority.
use super::ProjectRevision;
use crate::diagnostic::Diagnostic;
use crate::hir::{
    ResolvedExpr, ResolvedExprKind, ResolvedFunction, ResolvedFunctionInstance, ResolvedProgram,
    ResolvedTypeDeclaration,
};
use crate::semantic_workspace::{preflight_owned, render_path_set, SemanticWorkspaceSource};
use crate::workspace_graph::WorkspaceGraphBuild;

/// The checked declarations of one source file.
pub struct CheckedModule<'a> {
    pub path: &'a str,
    pub functions: Vec<&'a ResolvedFunction>,
    pub instances: Vec<&'a ResolvedFunctionInstance>,
    pub types: Vec<&'a ResolvedTypeDeclaration>,
}

impl<'a> From<&'a ResolvedProgram> for CheckedModule<'a> {
    /// A standalone file, whose path its caller knows.
    fn from(program: &'a ResolvedProgram) -> Self {
        Self {
            path: "",
            functions: program.functions.iter().collect(),
            instances: program.function_instances.iter().collect(),
            types: program.types.iter().collect(),
        }
    }
}

pub struct CheckedModules(WorkspaceGraphBuild);

impl CheckedModules {
    /// One entry for each source, dependencies included.
    pub fn modules(&self) -> Vec<CheckedModule<'_>> {
        self.0.checked_modules().collect()
    }

    /// The index in [`Self::modules`] of the source at `path`.
    pub fn position(&self, path: &str) -> Result<usize, Vec<Diagnostic>> {
        let mut modules = self.0.checked_modules();
        modules
            .position(|module| module.path == path)
            .ok_or_else(|| {
                let message = "a Project source has no checked module";
                vec![Diagnostic::io("SPX-G173", message)]
            })
    }
}

impl ProjectRevision {
    /// [`Self::checked_modules`] with the dependency functions that no call
    /// reaches too. A Project whose dependencies are too large to check in
    /// full gets only the reached ones.
    pub fn whole_checked_modules(&self) -> Result<CheckedModules, Vec<Diagnostic>> {
        crate::workspace_graph::keeping_all(|| self.checked_modules())
            .or_else(|_| self.checked_modules())
    }

    pub fn checked_modules(&self) -> Result<CheckedModules, Vec<Diagnostic>> {
        let sources: Vec<_> = self
            .sources()
            .iter()
            .filter(|source| {
                let law = |path: &String| path == source.path();
                !self.manifest().law_sources().iter().any(law)
            })
            .map(|source| {
                SemanticWorkspaceSource::new(source.path().to_owned(), source.source().to_owned())
            })
            .collect();
        let paths: Vec<_> = sources.iter().map(|source| source.path.clone()).collect();
        let checked = preflight_owned(&render_path_set(&paths)?, sources)?;
        let (_, _, _, graph) = checked.into_snapshot_parts();
        Ok(CheckedModules(graph))
    }
}

/// The effects that a call of a host operation needs. `None` for every other
/// expression, a call of a declared function included.
pub fn operation_effects(expression: &ResolvedExpr) -> Option<Vec<&'static str>> {
    match &expression.kind {
        ResolvedExprKind::HostCommandCall(call) => {
            Some(crate::command_io_ops::required_effects(call.operation).collect())
        }
        ResolvedExprKind::Call { callee, .. } => crate::host_io_ops::by_id(callee.as_str())
            .map(|operation| vec![operation.effect()])
            .or_else(|| {
                let operation = crate::string_ops::by_id(callee.as_str())?;
                operation.effect().map(|effect| vec![effect])
            }),
        _ => None,
    }
}
