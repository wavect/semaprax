//! The lint pass over the sources of a Project.
use super::super::report_workspace;
use super::*;
use semaprax::project::with_authenticated_project_reporting;
use std::path::PathBuf;

/// The nearest manifest above `path`, which may list it as a source.
pub(super) fn manifest_of(path: &Path) -> Option<PathBuf> {
    let path = path.canonicalize().ok()?;
    let mut directories = path.ancestors().skip(1);
    directories.find_map(|directory| {
        let manifest = directory.join(cli::project::DEFAULT_MANIFEST);
        manifest.is_file().then_some(manifest)
    })
}

/// Report the findings of every source that the manifest lists, or only those
/// of the file `only`. Flows are followed through dependencies, but the
/// findings inside a dependency belong to its own Project.
pub(super) fn run(manifest: &Path, only: Option<&Path>, json: bool, fatal: bool) -> Result<(), u8> {
    let only = only.map(|path| (path, path.canonicalize().ok()));
    let checked = with_authenticated_project_reporting(
        manifest,
        |snapshot| {
            snapshot.check()?;
            let listed = |paths: &[String], path: &str| paths.iter().any(|listed| listed == path);
            let sources: Vec<_> = snapshot
                .sources()
                .iter()
                .filter(|source| {
                    listed(snapshot.manifest().sources(), source.path())
                        && !listed(snapshot.manifest().law_sources(), source.path())
                })
                .filter(|source| match &only {
                    Some((_, file)) => {
                        *file == snapshot.root().join(source.path()).canonicalize().ok()
                    }
                    None => true,
                })
                .collect();
            if only.is_some() && sources.is_empty() {
                return Ok(None);
            }
            let revision = snapshot.retain_revision();
            let checked = revision.checked_modules()?;
            let modules = checked.modules();
            let names: Vec<_> = modules.iter().map(|module| module.path).collect();
            let flows = flow::collect_all(&modules);
            let functions = unread::Functions::new(&modules);
            let mut shown = Vec::new();
            let mut totals = Vec::new();
            let mut unfollowed = 0;
            for source in sources {
                let index = checked.position(source.path())?;
                let program = semaprax::parse(source.source(), Path::new(source.path()))
                    .map_err(|error| vec![error])?;
                let unread = unread::collect(&program, &modules[index], &functions);
                let findings = findings(&program, &modules[index], &flows[index], &unread);
                totals.push((source.path().to_owned(), findings.len()));
                unfollowed += flows[index].ends.len();
                let limit = MAX_SHOWN - shown.len();
                shown.extend(warnings(
                    &program,
                    findings,
                    &flows[index],
                    &unread,
                    &names,
                    limit,
                ));
            }
            Ok(Some((
                snapshot.project_revision().to_owned(),
                shown,
                totals,
                unfollowed,
            )))
        },
        |errors| cli::manifest_hint::hint_missing_manifest(errors, manifest),
    )
    .map_err(|failure| report_workspace(&failure, json))?;
    let Some((revision, shown, totals, unfollowed)) = checked else {
        // The file belongs to no Project, so its imports have no meaning here.
        let (path, _) = only.unwrap_or((manifest, None));
        let program = load(path).map_err(|errors| report(&errors, json))?;
        return Err(report(&hir::analyze(&program).diagnostics, json));
    };
    report_all(&shown, json);
    let shown = shown.len();
    let total: usize = totals.iter().map(|(_, count)| count).sum();
    let omitted = total - shown;
    let path = only.map_or(manifest, |(path, _)| path);
    let path = path.display().to_string();
    if json {
        let modules: Vec<_> = totals
            .iter()
            .map(|(path, total)| serde_json::json!({"path":path,"total":total}))
            .collect();
        let mut lint = serde_json::json!({"schema":"semaprax.lint.v1","total":total,
            "shown":shown,"omitted":omitted,"modules":modules});
        if unfollowed != 0 {
            lint["unfollowed"] = unfollowed.into();
        }
        println!(
            "{}",
            serde_json::json!({
                "status":"verified", "path":path, "revision":revision, "lint":lint
            })
        );
    } else {
        println!("verified {} ({revision})", terminal_field(&path));
        for (path, total) in totals.iter().filter(|(_, total)| *total != 0) {
            println!("  {} lint warnings {total}", terminal_field(path));
        }
        println!("lint warnings {total}, shown {shown}, omitted {omitted}");
        if unfollowed != 0 {
            println!("{}", unfollowed_line(unfollowed));
        }
    }
    if fatal && total != 0 {
        return Err(1);
    }
    Ok(())
}
