//! A Project is refused when an implementation bound in `[interfaces]` states a
//! weaker contract than its interface, or one that cannot be shown.

use crate::diagnostic::Diagnostic;
use crate::hir::ResolvedFunction;
use crate::proof_export::contract::weaker_contract;
use crate::workspace_graph::WorkspaceGraphProjectionModule;

use super::super::ProjectManifest;

const CODE: &str = "SPX-J146";

pub(in super::super) fn require(
    manifest: &ProjectManifest,
    modules: &[WorkspaceGraphProjectionModule],
) -> Result<(), Vec<Diagnostic>> {
    if manifest.interface_bindings().is_empty() {
        return Ok(());
    }
    let functions: Vec<&ResolvedFunction> = modules
        .iter()
        .flat_map(|module| module.functions().into_iter())
        .collect();
    let find = |id: &str| functions.iter().find(|function| function.id.as_str() == id);
    let mut refusals = Vec::new();
    for (interface, implementation) in manifest.interface_bindings() {
        let reasons = match (find(interface), find(implementation)) {
            (Some(required), Some(bound)) => weaker_contract(required, bound),
            (required, _) => {
                let missing = if required.is_none() {
                    interface
                } else {
                    implementation
                };
                vec![format!("no source declares a function `{missing}`")]
            }
        };
        refusals.extend(reasons.into_iter().map(|reason| {
            Diagnostic::io(
                CODE,
                format!("`{implementation}` does not implement `{interface}`: {reason}"),
            )
        }));
    }
    if refusals.is_empty() {
        Ok(())
    } else {
        Err(refusals)
    }
}
