//! Collect opt-in advice while the checked sources are held. Publish only
//! after the project loader has rechecked its inputs.
use super::super::report_workspace;
use super::project::{listed, manifest_of, unlisted};
use super::*;
use semaprax::project::{with_authenticated_project_reporting, ProjectManifest, ProjectProgram};

type Inspect<T> = fn(&[CheckedModule<'_>], &dyn Fn(&str) -> bool, Option<&ProjectProgram>) -> T;

pub(super) fn checked<T>(
    path: &Path,
    manifest: bool,
    json: bool,
    inspect: Inspect<T>,
) -> Result<(String, T), u8> {
    if manifest {
        return project(path, None, json, inspect);
    }
    let program = load(path).map_err(|errors| report(&errors, json))?;
    if !program.module_uses.is_empty() {
        if let Some(manifest) = manifest_of(path) {
            return project(&manifest, Some(path), json, inspect);
        }
    }
    let analysis = semaprax::verify::analyze(&program);
    let Some(resolved) = analysis.resolved else {
        publish_diagnostics(&analysis.diagnostics, json).map_err(lost_report)?;
        return Err(1);
    };
    let mut module = CheckedModule::from(&resolved);
    module.path = &program.path;
    Ok((
        graph::revision(&program),
        inspect(&[module], &|_| true, None),
    ))
}

/// The report on every source that the manifest lists, or only on `only`.
fn project<T>(
    manifest: &Path,
    only: Option<&Path>,
    json: bool,
    inspect: Inspect<T>,
) -> Result<(String, T), u8> {
    let named = only.unwrap_or(manifest);
    let file = only.map(|path| path.canonicalize().unwrap_or_else(|_| path.to_owned()));
    let chosen = |manifest: &ProjectManifest, root: &Path, path: &str| {
        listed(manifest, path)
            && file.as_ref().is_none_or(|file| {
                let source = root.join(path).canonicalize();
                source.is_ok_and(|source| source == *file)
            })
    };
    let checked = with_authenticated_project_reporting(
        manifest,
        |snapshot| {
            snapshot.check()?;
            let revision = snapshot.retain_revision();
            let chosen = |path: &str| chosen(snapshot.manifest(), snapshot.root(), path);
            if !snapshot.sources().iter().any(|s| chosen(s.path())) {
                return Ok(None);
            }
            let checked = revision.checked_modules()?;
            Ok(Some((
                snapshot.project_revision().to_owned(),
                inspect(&checked.modules(), &chosen, None),
            )))
        },
        |errors| cli::manifest_hint::hint_missing_manifest(errors, manifest),
    );
    let found = match checked {
        Ok(found) => found,
        // `check` joins the modules after the same refusals.
        Err(failure) if failure.reported().is_some_and(ProjectProgram::may_follow) => {
            let errors = failure.into_legacy_unfunded();
            ProjectProgram::with_after_refusal(manifest, errors, |linked| {
                let chosen = |path: &str| chosen(linked.manifest(), linked.root(), path);
                if !linked.joined_sources().iter().any(|s| chosen(s.path)) {
                    return Ok(None);
                }
                Ok(Some((
                    linked.revision().to_owned(),
                    inspect(&linked.checked_modules(), &chosen, Some(&linked)),
                )))
            })
            .map_err(|errors| report(&errors, json))?
        }
        Err(failure) => return Err(report_workspace(&failure, json)),
    };
    let Some(found) = found else {
        return Err(unlisted(named, json));
    };
    Ok(found)
}
