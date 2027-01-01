//! Joining a Project from source texts that the caller holds, such as the open
//! documents of an editor. Package sources still come from the authenticated
//! loader, and the saved text of an own source never replaces the given one.

use std::path::Path;
use std::sync::Arc;

use super::{explain_permits, joinable, link_sources, ProjectProgram, Refusal};
use crate::diagnostic::Diagnostic;
use crate::project::{
    authentication, snapshot_building, standard_dependencies, with_snapshot_operation,
    ProjectFrontendSource, ProjectHostAccess, ProjectManifest,
};
use crate::semantic_workspace::SemanticWorkspaceSource;

// A caller supplies the complete ordered set of its own modules. It may
// neither substitute a dependency nor omit a buffer to fall back to disk.
fn check_inputs(manifest: &ProjectManifest, own: &[ProjectFrontendSource]) -> Result<(), Refusal> {
    if !own
        .iter()
        .map(ProjectFrontendSource::path)
        .eq(manifest.sources().iter().map(String::as_str))
    {
        return Err(authentication(
            "overlay sources differ from the Project source list",
        ));
    }
    let bound = crate::project::MAX_TOTAL_SOURCE_BYTES;
    let total = own.iter().fold(0usize, |size, input| {
        size.saturating_add(input.source().len())
    });
    if total > bound {
        return Err(crate::project::capacity("total_source_bytes", bound));
    }
    Ok(())
}

impl ProjectProgram {
    /// [`Self::with_after_refusal`] for the texts `own` of the sources that
    /// `manifest` lists, after their ordinary link gave `errors`. Files are read
    /// only for a Project with package files. Those are held around `operation`.
    pub fn with_overlay_after_refusal<T>(
        manifest_path: &Path,
        manifest: &ProjectManifest,
        own: &[ProjectFrontendSource],
        errors: Vec<Diagnostic>,
        operation: impl FnOnce(Self) -> Result<T, Vec<Diagnostic>>,
    ) -> Result<T, Vec<Diagnostic>> {
        if !Self::may_follow(&errors) {
            return Err(errors);
        }
        check_inputs(manifest, own)?;
        let link = |root: &Path, mut sources: Vec<SemanticWorkspaceSource>| {
            standard_dependencies::extend_sources(manifest, &mut sources)?;
            operation(link_sources(manifest, &sources, root.to_owned())?)
        };
        let linked = if !joinable(manifest) {
            Err(Refusal::new())
        } else if manifest.dependency_sources().is_empty() {
            let root = manifest_path.parent().unwrap_or(Path::new(""));
            let sources = own.iter().map(|source| SemanticWorkspaceSource {
                path: source.path().to_owned(),
                source: source.source().to_owned(),
            });
            link(root, sources.collect())
        } else {
            with_held_overlay(manifest_path, manifest, own, link)
        };
        linked.map_err(|refusal| {
            if refusal.is_empty() {
                errors.into_iter().map(explain_permits).collect()
            } else {
                refusal
            }
        })
    }
}

/// The texts `own` with the authenticated package sources of their Project.
/// The saved own sources are read but not checked, so errors in them do not
/// matter.
pub fn overlay_sources(
    manifest_path: &Path,
    manifest: &ProjectManifest,
    own: &[ProjectFrontendSource],
) -> Result<Vec<ProjectFrontendSource>, Vec<Diagnostic>> {
    check_inputs(manifest, own)?;
    with_held_overlay(manifest_path, manifest, own, |_, sources| {
        sources
            .into_iter()
            .map(|source| ProjectFrontendSource::from_owned(source.path, source.source))
            .collect()
    })
}

/// Hold the inputs of the Project, put `own` in place of the saved texts, and
/// recheck the inputs after `operation`.
fn with_held_overlay<T>(
    manifest_path: &Path,
    manifest: &ProjectManifest,
    own: &[ProjectFrontendSource],
    operation: impl FnOnce(&Path, Vec<SemanticWorkspaceSource>) -> Result<T, Refusal>,
) -> Result<T, Refusal> {
    let (snapshot, sources) = snapshot_building::load_snapshot_building_with_controls(
        manifest_path,
        ProjectHostAccess::Generic,
        |held, mut sources, _| {
            if held != *manifest {
                return Err(authentication(
                    "semaprax.toml changed while the Project was checked",
                ));
            }
            for source in &mut sources {
                if let Some(open) = own.iter().find(|open| open.path() == source.path) {
                    source.source = open.source().to_owned();
                }
            }
            Ok::<_, Refusal>((Arc::new(()), sources))
        },
    )?;
    with_snapshot_operation(snapshot, |held| operation(&held.root, sources))
}
