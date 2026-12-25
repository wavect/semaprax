//! The lint pass over the sources of a Project.
use super::super::report_workspace;
use super::*;
use semaprax::project::{
    with_authenticated_project_reporting, ProjectDecidedClause, ProjectDecidedClauses,
    ProjectManifest, ProjectRevision, ProjectSource,
};
use std::path::PathBuf;
use std::sync::Arc;

/// The nearest manifest above `path`, which may list it as a source.
pub(in super::super) fn manifest_of(path: &Path) -> Option<PathBuf> {
    let path = path.canonicalize().ok()?;
    let mut directories = path.ancestors().skip(1);
    directories.find_map(|directory| {
        let manifest = directory.join(cli::project::DEFAULT_MANIFEST);
        manifest.is_file().then_some(manifest)
    })
}

/// The sources whose findings belong to the Project: those that the manifest
/// lists, without its native laws.
fn listed(manifest: &ProjectManifest, path: &str) -> bool {
    let named = |paths: &[String]| paths.iter().any(|listed| listed == path);
    named(manifest.sources()) && !named(manifest.law_sources())
}

/// Judge every chosen source of a checked Project in turn.
fn judge(
    revision: &ProjectRevision,
    chosen: impl Fn(&str) -> bool,
    mut each: impl FnMut(&ProjectSource, &Judged<'_, '_>),
) -> Result<(), Vec<Diagnostic>> {
    let checked = revision.checked_modules()?;
    let modules = checked.modules();
    let names: Vec<_> = modules.iter().map(|module| module.path).collect();
    let flows = flow::collect_all(&modules);
    let functions = unread::Functions::new(&modules);
    let sources = revision.sources().iter();
    for source in sources.filter(|s| listed(revision.manifest(), s.path()) && chosen(s.path())) {
        let index = checked.position(source.path())?;
        let program = semaprax::parse(source.source(), Path::new(source.path()))
            .map_err(|error| vec![error])?;
        let required = Some(revision.manifest().capabilities());
        let (module, text) = (&modules[index], source.source());
        let advice = advise(&program, module, &functions, text, required);
        let findings = findings(&program, &modules[index], &flows[index], &advice);
        each(
            source,
            &Judged {
                program: &program,
                module: &modules[index],
                flows: &flows[index],
                names: &names,
                advice,
                findings,
            },
        );
    }
    Ok(())
}

struct Judged<'a, 'm> {
    program: &'a Program,
    module: &'a CheckedModule<'m>,
    flows: &'a flow::Flows,
    names: &'a [&'m str],
    advice: Advices,
    findings: Findings,
}

/// The contract clauses of a Project that are decided without running it.
pub(in super::super) fn proved_clauses(
    revision: &ProjectRevision,
) -> Result<ProjectDecidedClauses, Vec<Diagnostic>> {
    let checked = revision.checked_modules()?;
    let modules = checked.modules();
    let functions: Vec<_> = modules
        .iter()
        .flat_map(|module| {
            let path = module.path;
            module
                .functions
                .iter()
                .map(move |function| (path, *function))
        })
        .collect();
    let chosen = |path: &str| listed(revision.manifest(), path);
    let mut decided: ProjectDecidedClauses = body::decide(&functions, chosen).into_iter().collect();
    let sources = revision.sources().iter();
    for source in sources.filter(|s| listed(revision.manifest(), s.path())) {
        for function in &modules[checked.position(source.path())?].functions {
            // A clause that holds by itself needs nothing from the body.
            for clause in function.requires.iter().chain(&function.ensures) {
                if let Some(reasoning) = vacuous::proof(clause) {
                    let decision = ProjectDecidedClause {
                        reasoning,
                        derivation: Vec::new(),
                        witness: None,
                        rests_on: Vec::new(),
                    };
                    let place = (source.path().to_owned(), clause.span.start, clause.span.end);
                    decided.insert(place, decision);
                }
            }
        }
    }
    Ok(decided)
}

type Totals = Vec<(String, usize)>;

/// The warnings of the chosen sources, at most `limit`, the number of findings
/// in each source, and the number of flows in them that no analysis follows.
pub(in super::super) fn warnings(
    revision: &ProjectRevision,
    chosen: impl Fn(&str) -> bool,
    limit: usize,
) -> Result<(Vec<Diagnostic>, Totals, usize), Vec<Diagnostic>> {
    let mut shown = Vec::new();
    let mut totals = Vec::new();
    let mut unfollowed = 0;
    judge(revision, chosen, |source, judged| {
        totals.push((source.path().to_owned(), judged.findings.len()));
        unfollowed += judged.flows.ends.len();
        shown.extend(super::warnings(
            judged.program,
            judged.findings.clone(),
            judged.flows,
            &judged.advice,
            judged.names,
            limit - shown.len(),
        ));
    })?;
    Ok((shown, totals, unfollowed))
}

/// The checked edits for the findings in `range` of one source. `rebuild`
/// checks the Project with another text of that source.
pub(in super::super) fn fixes(
    revision: &ProjectRevision,
    path: &str,
    range: std::ops::Range<usize>,
    mut rebuild: impl FnMut(&str) -> Option<Arc<ProjectRevision>>,
) -> Vec<Fix> {
    let mut candidates = Vec::new();
    let read = judge(
        revision,
        |source| source == path,
        |source, judged| {
            let functions = &judged.module.functions;
            let (findings, advice) = (&judged.findings, &judged.advice);
            candidates = repair::candidates(source.source(), functions, findings, advice, &range);
        },
    );
    if read.is_err() {
        return Vec::new();
    }
    candidates.retain(|fix| {
        let mut kept = false;
        let Some(revision) = rebuild(&fix.text) else {
            return false;
        };
        let read = judge(
            &revision,
            |source| source == path,
            |_, judged| kept = fix.keeps(&judged.findings),
        );
        read.is_ok() && kept
    });
    candidates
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
            let sources: Vec<_> = snapshot
                .sources()
                .iter()
                .filter(|source| listed(snapshot.manifest(), source.path()))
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
            let chosen = |path: &str| sources.iter().any(|source| source.path() == path);
            let (shown, totals, unfollowed) = self::warnings(&revision, chosen, MAX_SHOWN)?;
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
        return Err(report(
            &semaprax::verify::analyze(&program).diagnostics,
            json,
        ));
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
