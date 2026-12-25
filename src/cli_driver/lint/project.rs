//! The lint pass over the sources of a Project.
use super::super::report_workspace;
use super::*;
use semaprax::ast::TypeDeclarationKind;
use semaprax::project::{
    observing_checked_modules, sampled_counterexamples, with_authenticated_project_reporting,
    ProjectDecidedClause, ProjectDecidedClauses, ProjectManifest, ProjectRevision,
};
use semaprax::properties::LawSample;
use std::cell::RefCell;
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::rc::Rc;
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
    each: impl FnMut(&str, &str, &Judged<'_, '_>),
) -> Result<(), Vec<Diagnostic>> {
    let checked = revision.checked_modules()?;
    let modules = checked.modules();
    judge_modules(
        revision.manifest(),
        &texts(revision),
        &modules,
        chosen,
        each,
    )
}

/// [`judge`] over the checked `modules` of a Project and the paths and texts
/// of its sources.
fn judge_modules(
    manifest: &ProjectManifest,
    sources: &[(&str, &str)],
    modules: &[CheckedModule<'_>],
    chosen: impl Fn(&str) -> bool,
    mut each: impl FnMut(&str, &str, &Judged<'_, '_>),
) -> Result<(), Vec<Diagnostic>> {
    let names: Vec<_> = modules.iter().map(|module| module.path).collect();
    let flows = flow::collect_all(modules);
    let functions = unread::Functions::new(modules);
    let sources = sources.iter().copied();
    for (path, text) in sources.filter(|&(path, _)| listed(manifest, path) && chosen(path)) {
        let index = names.iter().position(|name| *name == path).ok_or_else(|| {
            let message = "a Project source has no checked module";
            vec![Diagnostic::io("SPX-G173", message)]
        })?;
        let program = semaprax::parse(text, Path::new(path)).map_err(|error| vec![error])?;
        let required = Some(manifest.capabilities());
        let module = &modules[index];
        let advice = advise(&program, module, &functions, text, required);
        let findings = findings(&program, &modules[index], &flows[index], &advice);
        each(
            path,
            text,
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
/// `dependencies` judges the sources that the manifest does not list too.
pub(in super::super) fn proved_clauses(
    revision: &ProjectRevision,
    dependencies: bool,
) -> Result<ProjectDecidedClauses, Vec<Diagnostic>> {
    let checked = if dependencies {
        revision.whole_checked_modules()?
    } else {
        revision.checked_modules()?
    };
    let chosen = |path: &str| dependencies || listed(revision.manifest(), path);
    Ok(decided_clauses(checked.modules(), chosen))
}

/// The proofs that the bodies give (#3072), by the stable identity of a
/// function with one `ensures` clause, as a law is: the clause holds on every
/// path through the function and those that it calls. Nothing is refuted
/// here: only an input that the interpreter evaluated refutes a law.
pub(in super::super) fn law_proofs(
    modules: Vec<CheckedModule<'_>>,
) -> std::collections::BTreeMap<String, &'static str> {
    let mut places = Vec::new();
    for module in &modules {
        for function in &module.functions {
            if let [clause] = function.ensures.as_slice() {
                let place = (module.path.to_owned(), clause.span.start, clause.span.end);
                places.push((function.id.as_str().to_owned(), place));
            }
        }
    }
    let decided = decided_clauses(modules, |_| true);
    let proved = places.into_iter().filter_map(|(id, place)| {
        let proof = decided.get(&place).filter(|decision| {
            decision.witness.is_none()
                && decision.rests_on.is_empty()
                && decision.reasoning.starts_with("body_")
        })?;
        Some((id, proof.reasoning))
    });
    proved.collect()
}

/// Record on each sampled law the proof that [`law_proofs`] has for it.
pub(in super::super) fn prove_laws(modules: Vec<CheckedModule<'_>>, laws: &mut [LawSample]) {
    if laws.is_empty() {
        return;
    }
    let proofs = law_proofs(modules);
    for law in laws {
        if let Some(reasoning) = proofs.get(law.stable_id()) {
            law.prove(*reasoning);
        }
    }
}

/// [`law_proofs`] for a Project. Where its modules cannot be read again,
/// every law stays undecided.
pub(in super::super) fn project_law_proofs(
    revision: &ProjectRevision,
) -> std::collections::BTreeMap<String, &'static str> {
    let checked = revision.checked_modules();
    checked.map_or_else(
        |_| Default::default(),
        |checked| law_proofs(checked.modules()),
    )
}

/// [`prove_laws`] for the laws of a Project.
pub(in super::super) fn prove_project_laws(revision: &ProjectRevision, laws: &mut [LawSample]) {
    if laws.is_empty() {
        return;
    }
    if let Ok(checked) = revision.checked_modules() {
        prove_laws(checked.modules(), laws);
    }
}

/// The paths of the sources whose clauses [`proved_clauses`] leaves out.
pub(in super::super) fn dependencies(revision: &ProjectRevision) -> BTreeSet<String> {
    let manifest = revision.manifest();
    let sources = revision.sources().iter();
    sources
        .filter(|source| !listed(manifest, source.path()))
        .filter(|source| source.source_graph_schema() != "semaprax.native-law.v1")
        .map(|source| source.path().to_owned())
        .collect()
}

/// The clauses of one checked file that are decided without running it.
pub(in super::super) fn file_clauses(
    path: &str,
    program: &hir::ResolvedProgram,
) -> ProjectDecidedClauses {
    let mut module = CheckedModule::from(program);
    module.path = path;
    decided_clauses(vec![module], |_| true)
}

/// The clauses that a run refutes, as warnings in path and byte order.
fn refutation_warnings(
    modules: &[CheckedModule<'_>],
    chosen: impl Fn(&str) -> bool,
    sampled: Vec<(String, usize, String)>,
) -> Vec<Diagnostic> {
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
    let spans: std::collections::BTreeMap<_, _> = functions
        .iter()
        .flat_map(|&(path, function)| {
            let clauses = function.requires.iter().chain(&function.ensures);
            clauses.map(move |clause| {
                let place = (path.to_owned(), clause.span.start, clause.span.end);
                (place, clause.span)
            })
        })
        .collect();
    let mut refuted = body::refutations(&functions, chosen);
    // A sample finds what no body reading does, such as `result > x` of `x`.
    for (path, start, witness) in sampled {
        let mut from = spans.range((path.clone(), start, 0)..);
        let place = from.next().map(|(place, _)| place.clone());
        if let Some(place) = place.filter(|place| place.0 == path && place.1 == start) {
            refuted.entry(place).or_insert(witness);
        }
    }
    refuted
        .into_iter()
        .filter_map(|(place, witness)| {
            let span = *spans.get(&place)?;
            let message = format!("a run refutes this contract clause: {witness}");
            let help = "fix the body, the clause or the `requires`; a test that makes \
                        the call in the message fails";
            let warning = Diagnostic::warning("SPX-S114", message, span).with_help(help);
            Some(warning.at_path(&place.0))
        })
        .collect()
}

/// The stops that are certain when `main` runs (#3071), as warnings: a
/// division by zero or a result that does not fit, at the operation.
fn certain_stops(modules: &[CheckedModule<'_>], chosen: impl Fn(&str) -> bool) -> Vec<Diagnostic> {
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
    let stops = body::certain(&functions, chosen);
    stops
        .into_iter()
        .map(|(path, span, failure)| {
            let message = format!("this operation stops the program: {failure}");
            let help = "pass a value for which the operation is defined, or state the \
                        condition in `requires` and handle the other case before the call";
            let warning = Diagnostic::warning("SPX-S114", message, span).with_help(help);
            warning.at_path(&path)
        })
        .collect()
}

/// Whether the source may state a `requires` or `ensures` clause. Without one
/// there is nothing to refute, so nothing is judged or run.
fn states_contracts(source: &str) -> bool {
    source.contains("requires") || source.contains("ensures")
}

/// The steps that the samples behind the warnings of one Project may take.
const SAMPLE_STEPS: usize = 1_000_000;

/// The sampled counterexamples of the source at `path`, taking from `budget`.
fn samples(
    path: &str,
    source: &str,
    budget: &mut usize,
) -> impl Iterator<Item = (String, usize, String)> {
    let found = if source.contains("ensures") {
        sampled_counterexamples(path, source, budget)
    } else {
        Vec::new()
    };
    let path = path.to_owned();
    found
        .into_iter()
        .map(move |(start, witness)| (path.clone(), start, witness))
}

/// [`refutation_warnings`] of one checked file with the text `source`.
pub(in super::super) fn file_refutations(
    path: &str,
    source: &str,
    program: &hir::ResolvedProgram,
) -> Vec<Diagnostic> {
    let mut module = CheckedModule::from(program);
    module.path = path;
    let modules = [module];
    let mut found = certain_stops(&modules, |_| true);
    if states_contracts(source) {
        let mut budget = SAMPLE_STEPS;
        let sampled = samples(path, source, &mut budget).collect();
        found.extend(refutation_warnings(&modules, |_| true, sampled));
    }
    found
}

/// Every function of a source, methods included.
fn functions_of(program: &Program) -> impl Iterator<Item = &semaprax::ast::Function> {
    let methods = program
        .types
        .iter()
        .flat_map(|declared| match &declared.kind {
            TypeDeclarationKind::Class { methods, .. } => methods.as_slice(),
            _ => &[],
        });
    program.functions.iter().chain(methods)
}

/// Whether a run could refute a clause: a listed function states one, or calls
/// lead from a listed function to a `requires`, through imports. This reads the
/// parsed sources only, so no other Project is checked a second time.
fn reaches_contracts(
    manifest: &ProjectManifest,
    sources: &[(&str, &str)],
) -> Result<bool, Vec<Diagnostic>> {
    if !sources.iter().any(|(_, text)| states_contracts(text)) {
        return Ok(false);
    }
    let mut programs = Vec::new();
    for &(path, text) in sources {
        if manifest.law_sources().iter().any(|law| law == path) {
            continue;
        }
        let program = semaprax::parse(text, Path::new(path)).map_err(|error| vec![error])?;
        programs.push((listed(manifest, path), program));
    }
    let by_id: std::collections::BTreeMap<_, _> = programs
        .iter()
        .enumerate()
        .flat_map(|(at, (_, program))| {
            functions_of(program).map(move |function| (function.stable_id.as_str(), (at, function)))
        })
        .collect();
    let mut pending = Vec::new();
    for (at, (listed, program)) in programs.iter().enumerate() {
        if !*listed {
            continue;
        }
        for function in functions_of(program) {
            if !function.requires.is_empty() || !function.ensures.is_empty() {
                return Ok(true);
            }
            pending.push((at, function));
        }
    }
    let mut seen = BTreeSet::new();
    while let Some((at, function)) = pending.pop() {
        if !function.requires.is_empty() {
            return Ok(true);
        }
        if !seen.insert(function.stable_id.as_str()) {
            continue;
        }
        let program = &programs[at].1;
        function.body.visit_calls(&mut |name, _| {
            let local = program.functions.iter().find(|local| local.name == name);
            let called = local.map(|local| (at, local)).or_else(|| {
                let imported = program.module_uses.iter().find(|used| used.alias == name)?;
                by_id.get(imported.persistent_id.as_str()).copied()
            });
            pending.extend(called);
        });
    }
    Ok(false)
}

/// The paths and texts of the sources of a revision.
fn texts(revision: &ProjectRevision) -> Vec<(&str, &str)> {
    let sources = revision.sources().iter();
    sources
        .map(|source| (source.path(), source.source()))
        .collect()
}

/// [`refutation_warnings`] of the listed sources among checked `modules`.
fn listed_refutations(
    manifest: &ProjectManifest,
    sources: &[(&str, &str)],
    modules: &[CheckedModule<'_>],
) -> Vec<Diagnostic> {
    let chosen = |path: &str| listed(manifest, path);
    let mut budget = SAMPLE_STEPS;
    let mut sampled = Vec::new();
    for &(path, text) in sources {
        if chosen(path) {
            sampled.extend(samples(path, text, &mut budget));
        }
    }
    let mut found = certain_stops(modules, chosen);
    found.extend(refutation_warnings(modules, chosen, sampled));
    found
}

/// [`refutation_warnings`] of the sources of a checked Project. A Project in
/// which no run could refute a clause is not checked a second time.
pub(in super::super) fn project_refutations(
    revision: &ProjectRevision,
) -> Result<Vec<Diagnostic>, Vec<Diagnostic>> {
    let sources = texts(revision);
    if !reaches_contracts(revision.manifest(), &sources)? {
        return Ok(Vec::new());
    }
    let checked = revision.checked_modules()?;
    let modules = checked.modules();
    Ok(listed_refutations(revision.manifest(), &sources, &modules))
}

/// What [`observing`] read from the checked Project of a load.
pub(in super::super) struct Observed {
    /// The paths and texts of the sources that were checked, by path.
    sources: Vec<(String, String)>,
    pub(in super::super) rows: Vec<Diagnostic>,
}

impl Observed {
    /// Whether the observed Project has the sources of `revision`.
    pub(in super::super) fn is_of(&self, revision: &ProjectRevision) -> bool {
        let laws = revision.manifest().law_sources();
        let ordinary = texts(revision)
            .into_iter()
            .filter(|(path, _)| !laws.iter().any(|law| law == path));
        ordinary.eq(self.sources.iter().map(|(path, text)| (&**path, &**text)))
    }
}

/// Which sources to choose.
pub(in super::super) type Chosen = Box<dyn Fn(&str) -> bool>;

/// `load`, and the warnings for the Project that it builds, read from what that
/// build checked: those of [`project_refutations`], and with `lint` those of
/// [`warnings`] after them, for the chosen sources and at most that many.
/// Nothing is checked twice. There is no reading when
/// `load` builds no Project on this thread; the last Project that it builds is
/// the one read.
pub(in super::super) fn observing<T>(
    lint: Option<(Chosen, usize)>,
    load: impl FnOnce() -> T,
) -> (T, Option<Result<Observed, Vec<Diagnostic>>>) {
    let found = Rc::new(RefCell::new(None));
    let into = Rc::clone(&found);
    let loaded = observing_checked_modules(
        move |manifest, sources, modules| {
            let mut sources = sources.to_vec();
            sources.sort_unstable();
            let read = || -> Result<Observed, Vec<Diagnostic>> {
                let mut rows = if reaches_contracts(manifest, &sources)? {
                    listed_refutations(manifest, &sources, &modules)
                } else {
                    Vec::new()
                };
                if let Some((chosen, limit)) = &lint {
                    rows.retain(|warning| warning.path.as_deref().is_none_or(chosen));
                    let (more, ..) = module_warnings(manifest, &sources, &modules, chosen, *limit)?;
                    rows.extend(more);
                }
                let owned = |&(path, text): &(&str, &str)| (path.to_owned(), text.to_owned());
                Ok(Observed {
                    sources: sources.iter().map(owned).collect(),
                    rows,
                })
            };
            *into.borrow_mut() = Some(read());
        },
        load,
    );
    (loaded, found.take())
}

/// `load`, and the warnings of [`project_refutations`] for the Project that it
/// builds, read from what that build checked.
pub(in super::super) fn with_refutations<T>(
    load: impl FnOnce() -> T,
) -> (T, Result<Vec<Diagnostic>, Vec<Diagnostic>>) {
    let (loaded, observed) = observing(None, load);
    if let Some(errors) = cli::project_lock::take_evidence_failure() {
        return (loaded, Err(errors));
    }
    let rows = observed.map_or(Ok(Vec::new()), |read| read.map(|read| read.rows));
    (loaded, rows)
}

/// The clauses of the chosen modules that are decided without running them.
/// The callees of a chosen function may be in any of `modules`.
pub(in super::super) fn decided_clauses(
    modules: Vec<CheckedModule<'_>>,
    chosen: impl Fn(&str) -> bool,
) -> ProjectDecidedClauses {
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
    let mut decided: ProjectDecidedClauses =
        body::decide(&functions, &chosen).into_iter().collect();
    for &(path, function) in functions.iter().filter(|(path, _)| chosen(path)) {
        // A clause that holds by itself needs nothing from the body.
        for clause in function.requires.iter().chain(&function.ensures) {
            if let Some(reasoning) = vacuous::proof(clause) {
                let decision = ProjectDecidedClause {
                    reasoning,
                    derivation: Vec::new(),
                    witness: None,
                    rests_on: Vec::new(),
                };
                let place = (path.to_owned(), clause.span.start, clause.span.end);
                decided.insert(place, decision);
            }
        }
    }
    decided
}

type Totals = Vec<(String, usize)>;

/// The warnings of the chosen sources, at most `limit`, the number of findings
/// in each source, and the number of flows in them that no analysis follows.
pub(in super::super) fn warnings(
    revision: &ProjectRevision,
    chosen: impl Fn(&str) -> bool,
    limit: usize,
) -> Result<(Vec<Diagnostic>, Totals, usize), Vec<Diagnostic>> {
    let checked = revision.checked_modules()?;
    let modules = checked.modules();
    let sources = texts(revision);
    module_warnings(revision.manifest(), &sources, &modules, chosen, limit)
}

/// [`warnings`] over checked `modules`.
fn module_warnings(
    manifest: &ProjectManifest,
    sources: &[(&str, &str)],
    modules: &[CheckedModule<'_>],
    chosen: impl Fn(&str) -> bool,
    limit: usize,
) -> Result<(Vec<Diagnostic>, Totals, usize), Vec<Diagnostic>> {
    let mut shown = Vec::new();
    let mut totals = Vec::new();
    let mut unfollowed = 0;
    judge_modules(manifest, sources, modules, chosen, |path, _, judged| {
        totals.push((path.to_owned(), judged.findings.len()));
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
        |_, text, judged| {
            let functions = &judged.module.functions;
            let (findings, advice) = (&judged.findings, &judged.advice);
            candidates = repair::candidates(text, functions, findings, advice, &range);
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
            |_, _, judged| kept = fix.keeps(&judged.findings),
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
    let load_project = || {
        with_authenticated_project_reporting(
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
                let paths: Vec<_> = sources
                    .iter()
                    .map(|source| source.path().to_owned())
                    .collect();
                Ok(Some((
                    snapshot.project_revision().to_owned(),
                    shown,
                    totals,
                    unfollowed,
                    paths,
                )))
            },
            |errors| cli::manifest_hint::hint_missing_manifest(errors, manifest),
        )
    };
    let (checked, refuted) = with_refutations(load_project);
    let checked = checked.map_err(|failure| report_workspace(&failure, json))?;
    let Some((revision, shown, totals, unfollowed, paths)) = checked else {
        // The file belongs to no Project, so its imports have no meaning here.
        let (path, _) = only.unwrap_or((manifest, None));
        let program = load(path).map_err(|errors| report(&errors, json))?;
        return Err(report(
            &semaprax::verify::analyze(&program).diagnostics,
            json,
        ));
    };
    let mut refuted = refuted.map_err(|errors| report(&errors, json))?;
    if only.is_some() {
        refuted.retain(|warning| {
            let path = warning.path.as_deref();
            paths.iter().any(|source| Some(source.as_str()) == path)
        });
    }
    report_all(&refuted, json);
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
    if fatal && (total != 0 || !refuted.is_empty()) {
        return Err(1);
    }
    Ok(())
}
