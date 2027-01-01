//! The lint pass over the sources of a Project.
use super::super::report_workspace;
use super::*;
use semaprax::ast::TypeDeclarationKind;
use semaprax::project::{
    observing_checked_modules, sampled_counterexamples, with_authenticated_project_reporting,
    ProjectDecidedClause, ProjectDecidedClauses, ProjectManifest, ProjectProgram, ProjectRevision,
};
use semaprax::properties::LawSample;
use std::borrow::Cow;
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
pub(super) fn listed(manifest: &ProjectManifest, path: &str) -> bool {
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
    let sources = texts(revision);
    let sources = borrowed(&sources).filter(|(path, _)| chosen(path));
    judge_modules(
        revision.manifest(),
        sources,
        &modules,
        &Joining::default(),
        each,
    )
}

/// What the modules of a joined program have that linked ones have not.
#[derive(Default)]
struct Joining {
    /// The line breaks in front of each module. The spans count them.
    lines: Vec<usize>,
    /// The effects that the entry module, which is the first, permits for the
    /// functions of the others.
    lent: Vec<String>,
}

/// `sources` as [`judge_modules`] takes them.
fn borrowed<'a>(
    sources: &'a [(&'a str, &'a str)],
) -> impl Iterator<Item = (&'a str, Cow<'a, str>)> {
    let sources = sources.iter();
    sources.map(|&(path, text)| (path, Cow::Borrowed(text)))
}

/// [`judge`] over the checked `modules` of a Project and the paths and texts
/// of the chosen sources. Each text is taken when its turn comes.
fn judge_modules<'s>(
    manifest: &ProjectManifest,
    sources: impl Iterator<Item = (&'s str, Cow<'s, str>)>,
    modules: &[CheckedModule<'_>],
    joining: &Joining,
    mut each: impl FnMut(&str, &str, &Judged<'_, '_>),
) -> Result<(), Vec<Diagnostic>> {
    let names: Vec<_> = modules.iter().map(|module| module.path).collect();
    let mut flows = flow::collect_all(modules);
    for flows in &mut flows {
        flows.relocate(&joining.lines);
    }
    let functions = unread::Functions::new(modules);
    for (path, text) in sources.filter(|(path, _)| listed(manifest, path)) {
        let text: &str = &text;
        let index = names.iter().position(|name| *name == path).ok_or_else(|| {
            let message = "a Project source has no checked module";
            vec![Diagnostic::io("SPX-G173", message)]
        })?;
        let program = semaprax::parse(text, Path::new(path)).map_err(|error| vec![error])?;
        let mut required = manifest.capabilities().to_vec();
        if index == 0 {
            required.extend(joining.lent.iter().cloned());
        }
        let before = joining.lines.get(index).copied().unwrap_or_default();
        let module = &modules[index];
        let advice = advise(&program, module, &functions, text, Some(&required), before);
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
fn law_proofs(modules: Vec<CheckedModule<'_>>) -> std::collections::BTreeMap<String, &'static str> {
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
            law.prove(reasoning);
        }
    }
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
/// Without its parsed `program`, the source is parsed here.
fn samples(
    path: &str,
    source: &str,
    program: Option<&Program>,
    budget: &mut usize,
) -> impl Iterator<Item = (String, usize, String)> {
    let found = if source.contains("ensures") {
        sampled_counterexamples(path, source, program, budget)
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
    refutations_of(path, source, None, program)
}

/// [`file_refutations`] of a joined Project, in the terms of its sources. Its
/// text holds several modules and does not parse, so its program is sampled.
pub(in super::super) fn joined_refutations(linked: &ProjectProgram) -> Vec<Diagnostic> {
    let parsed = linked.joined();
    let found = refutations_of(&parsed.path, linked.text(), Some(parsed), linked.whole());
    linked.locate(found)
}

fn refutations_of(
    path: &str,
    source: &str,
    parsed: Option<&Program>,
    program: &hir::ResolvedProgram,
) -> Vec<Diagnostic> {
    let mut module = CheckedModule::from(program);
    module.path = path;
    let modules = [module];
    let mut found = certain_stops(&modules, |_| true);
    if states_contracts(source) {
        let mut budget = SAMPLE_STEPS;
        let sampled = samples(path, source, parsed, &mut budget).collect();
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
            sampled.extend(samples(path, text, None, &mut budget));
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
                    let chosen = borrowed(&sources).filter(|(path, _)| chosen(path));
                    let joining = Joining::default();
                    let (more, ..) = module_warnings(manifest, chosen, &modules, &joining, *limit)?;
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
    let sources = borrowed(&sources).filter(|(path, _)| chosen(path));
    let joining = Joining::default();
    module_warnings(revision.manifest(), sources, &modules, &joining, limit)
}

/// [`warnings`] over the chosen `sources` of checked `modules`.
fn module_warnings<'s>(
    manifest: &ProjectManifest,
    sources: impl Iterator<Item = (&'s str, Cow<'s, str>)>,
    modules: &[CheckedModule<'_>],
    joining: &Joining,
    limit: usize,
) -> Result<(Vec<Diagnostic>, Totals, usize), Vec<Diagnostic>> {
    let mut shown = Vec::new();
    let mut totals = Vec::new();
    let mut unfollowed = 0;
    judge_modules(manifest, sources, modules, joining, |path, _, judged| {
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
    let named = only.as_ref().map_or(manifest, |(path, _)| *path);
    let checked = match checked {
        Ok(checked) => checked,
        // `check` joins the modules after the same refusals.
        Err(failure) if failure.reported().is_some_and(ProjectProgram::may_follow) => {
            let errors = failure.into_legacy_unfunded();
            let file = only.as_ref().map(|(_, file)| file.as_deref());
            let found = ProjectProgram::with_after_refusal(manifest, errors, |linked| {
                joined(&linked, file, MAX_SHOWN)
            })
            .map_err(|errors| report(&errors, json))?;
            return match found {
                Some(found) => publish(named, &found, json, fatal),
                None => Err(unlisted(named, json)),
            };
        }
        Err(failure) => return Err(report_workspace(&failure, json)),
    };
    let Some((revision, shown, totals, unfollowed, paths)) = checked else {
        return Err(unlisted(named, json));
    };
    let mut refuted = refuted.map_err(|errors| report(&errors, json))?;
    if only.is_some() {
        refuted.retain(|warning| {
            let path = warning.path.as_deref();
            paths.iter().any(|source| Some(source.as_str()) == path)
        });
    }
    let found = Found {
        revision,
        refuted,
        shown,
        totals,
        unfollowed,
    };
    publish(named, &found, json, fatal)
}

/// Refuse a file that belongs to no Project, so its imports have no meaning.
pub(super) fn unlisted(path: &Path, json: bool) -> u8 {
    match load(path) {
        Ok(program) => report(&semaprax::verify::analyze(&program).diagnostics, json),
        Err(errors) => report(&errors, json),
    }
}

/// The report on a Project.
struct Found {
    revision: String,
    refuted: Vec<Diagnostic>,
    shown: Vec<Diagnostic>,
    totals: Totals,
    unfollowed: usize,
}

/// The same diagnostics in the editor and SARIF as on the command line.
/// A selected file must be a canonical path listed by this project. A caller
/// that needs to signal truncation can ask for one more than its limit.
pub(in super::super) fn joined_warnings(
    linked: &ProjectProgram,
    only: Option<&Path>,
    limit: usize,
) -> Result<Vec<Diagnostic>, Vec<Diagnostic>> {
    let Some(found) = joined(linked, only.map(Some), limit)? else {
        return Err(vec![Diagnostic::io(
            "SPX-G172",
            "the selected source does not belong to this Project",
        )]);
    };
    Ok(found
        .refuted
        .into_iter()
        .chain(found.shown)
        .take(limit)
        .collect())
}

/// The findings of a Project that runs as one joined program, for every source
/// that its manifest lists or only for `file`. `None` where the manifest does
/// not list that file. The checked program and the texts are those of `linked`.
fn joined(
    linked: &ProjectProgram,
    file: Option<Option<&Path>>,
    limit: usize,
) -> Result<Option<Found>, Vec<Diagnostic>> {
    let manifest = linked.manifest();
    let chosen = |path: &str| {
        listed(manifest, path)
            && file.is_none_or(|file| {
                let source = linked.root().join(path).canonicalize().ok();
                source.as_deref() == file
            })
    };
    let all = linked.joined_sources();
    let mut sources: Vec<_> = all.iter().filter(|source| chosen(source.path)).collect();
    if file.is_some() && sources.is_empty() {
        return Ok(None);
    }
    sources.sort_unstable_by_key(|source| source.path);
    let modules = linked.checked_modules();
    let others = modules.iter().skip(1).flat_map(|module| &module.functions);
    let lent: BTreeSet<_> = others.flat_map(|function| &function.effects).collect();
    let joining = Joining {
        lines: all.iter().map(|source| source.lines).collect(),
        lent: lent.into_iter().cloned().collect(),
    };
    let texts = sources
        .iter()
        .map(|source| (source.path, Cow::Owned(source.placed())));
    let (shown, totals, unfollowed) = module_warnings(manifest, texts, &modules, &joining, limit)?;
    // The same reading as in `check` of this Project.
    let mut refuted = joined_refutations(linked);
    refuted.retain(|warning| {
        let path = warning.path.as_deref();
        sources.iter().any(|source| Some(source.path) == path)
    });
    Ok(Some(Found {
        revision: linked.revision().to_owned(),
        refuted,
        shown: linked.locate(shown),
        totals,
        unfollowed,
    }))
}

/// Write the report on the Project or file that the command names.
fn publish(path: &Path, found: &Found, json: bool, fatal: bool) -> Result<(), u8> {
    let Found {
        revision,
        refuted,
        shown,
        totals,
        unfollowed,
    } = found;
    let unfollowed = *unfollowed;
    publish_diagnostics(refuted, json).map_err(lost_report)?;
    publish_diagnostics(shown, json).map_err(lost_report)?;
    let shown = shown.len();
    let total: usize = totals.iter().map(|(_, count)| count).sum();
    let omitted = total - shown;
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
        publish_line(format_args!(
            "{}",
            serde_json::json!({
                "status":"verified", "path":path, "revision":revision, "lint":lint
            })
        ))
        .map_err(lost_report)?;
    } else {
        publish_line(format_args!(
            "verified {} ({revision})",
            terminal_field(&path)
        ))
        .map_err(lost_report)?;
        for (path, total) in totals.iter().filter(|(_, total)| *total != 0) {
            publish_line(format_args!(
                "  {} lint warnings {total}",
                terminal_field(path)
            ))
            .map_err(lost_report)?;
        }
        publish_line(format_args!(
            "lint warnings {total}, shown {shown}, omitted {omitted}"
        ))
        .map_err(lost_report)?;
        if unfollowed != 0 {
            publish_line(format_args!("{}", unfollowed_line(unfollowed))).map_err(lost_report)?;
        }
    }
    if fatal && (total != 0 || !refuted.is_empty()) {
        return Err(1);
    }
    Ok(())
}
