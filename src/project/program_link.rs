//! A Project whose `main` is an ordinary program
//! (`docs/PROJECT-PROGRAM-V1.md`).
//!
//! The scalar Project profile links functions over Copy scalars without
//! effects. A Project without a `profile` that needs more is joined here into
//! the one program that a single file with the same declarations would be. The
//! single-file pipeline then checks, runs and builds it.
//!
//! Joining decides three things and nothing else:
//!
//! - **Names.** Each `use` is resolved by its persistent identity. A name keeps
//!   its spelling unless another module spells the same word for something
//!   else; then the declaration gets a spelling that no source contains
//!   (`names`), and every report turns it back into the authored one.
//! - **Places.** Each module is parsed behind blank text as long as the modules
//!   before it. Its spans are therefore those of the concatenated text, no two
//!   modules share one, and a line names its file.
//! - **Authority.** A module may use only what it permits itself, and the
//!   program permits what its entry module permits. Nothing is added. A
//!   provider mode in the `permit` of a dependency is not dropped with that
//!   row: the program must permit it too.
//!
//! The modules of a dependency are joined like those of the Project, from the
//! authenticated sources that the ordinary link takes. Only the functions that
//! the Project can call are, so an effect that it does not reach asks for no
//! authority.
//!
//! No new meaning comes from here: the joined program passes the ordinary
//! verifier, and what this module cannot join keeps the ordinary refusal.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::{ProjectHostAccess, ProjectManifest, ProjectProfile, TEST_CASE_PREFIX};
use crate::ast::{Function, ModuleUse, ModuleUseKind, ParamMode, Program, Span, Type};
use crate::ast::{TypeDeclaration, TypeDeclarationKind};
use crate::diagnostic::Diagnostic;
use crate::hir::ResolvedProgram;
use crate::lexer::{lex, TokenKind};
use crate::semantic_workspace::SemanticWorkspaceSource;
use crate::source_verify::provider_mode;

mod producer;
pub(crate) use producer::producer_projection;
pub(super) mod contracts;
pub(super) mod evidence;
mod exports;
mod handoff;
mod inventory;
mod modules;
mod names;
mod overlay;
mod readable;
mod session;
mod testing;
mod unreached;
pub use modules::JoinedSource;
use names::Names;
pub use overlay::overlay_sources;
pub use readable::{with_readable_project, ReadablePlaces};
pub use session::{with_session_inputs, ProjectSessionEntry, ProjectSessionInputs};

/// Conservative function dependencies of a checked expression entry, in source order.
/// The linker keeps the complete module when protocol dispatch requires it.
pub fn session_dependencies(program: &crate::ast::Program, entry: &str) -> Vec<String> {
    exports::selected(program, &[entry.to_owned()], false)
        .functions
        .iter()
        .filter(|f| f.stable_id != entry)
        .map(|f| f.stable_id.clone())
        .collect()
}
pub use unreached::{reached_yield, without_unreached, without_untested};

/// The refusals of the scalar profile. Another code is an error in the Project
/// that no other way to link it would lift.
const PROFILE_REFUSALS: [&str; 2] = ["SPX-G172", "SPX-G174"];
const PERMITS_REFUSAL: &str = "declares capabilities outside the selected project linker profile";
const PERMITS_HELP: &str = "a Project without a `profile` runs as one program when its modules \
     permit only what a single file may permit: `clock.read`, `fs.read`, `fs.write`, \
     `process.args.read`, `process.environment.read`, `process.stderr.write`, \
     `process.stdin.read` and `process.stdout.write`; for another effect select a `profile` in \
     semaprax.toml";

/// The checked program of a Project, with the places its reports need.
pub struct ProjectProgram {
    checked_revision: Option<String>,
    manifest: ProjectManifest,
    name: String,
    root: PathBuf,
    revision: String,
    program: Program,
    /// All modules, before and after their check.
    joined: Program,
    whole: ResolvedProgram,
    /// How many functions of `joined` are the Project's own. They come first.
    own: usize,
    test_module: String,
    /// The identity of the test module's `main`.
    test_main: Option<String>,
    web_exports: Vec<String>,
    warnings: Vec<Diagnostic>,
    layout: Layout,
}

/// Where each module lies in the joined text.
struct Layout {
    text: String,
    parts: Vec<Part>,
    /// Each changed spelling with the authored one, longest first.
    respelled: Vec<(String, String)>,
}

struct Part {
    module: String,
    path: String,
    /// The bytes and the line breaks before the module.
    bytes: usize,
    lines: usize,
}

struct Module {
    program: Program,
    /// Whether the Project lists it. The others are those of a dependency.
    own: bool,
    /// Every word of the source.
    words: BTreeSet<String>,
}

/// The declaration that an identity names.
#[derive(Clone, Copy)]
struct Target<'a> {
    module: usize,
    name: &'a str,
    declared: Declared<'a>,
}

#[derive(Clone, Copy)]
enum Declared<'a> {
    Function(&'a Function),
    Type(&'a TypeDeclaration),
    Protocol,
}

impl Declared<'_> {
    fn kind(self) -> ModuleUseKind {
        match self {
            Self::Function(_) => ModuleUseKind::Function,
            Self::Type(_) => ModuleUseKind::Type,
            Self::Protocol => ModuleUseKind::Protocol,
        }
    }
}

/// Refusals of the joining. An empty list says that the refusal of the
/// ordinary link already names the problem.
type Refusal = Vec<Diagnostic>;

impl ProjectProgram {
    /// The Project of `manifest_path` as one program, whether or not the scalar
    /// profile would link it. A Project with another profile has its own entry
    /// and is refused.
    pub fn load(manifest_path: &Path) -> Result<Self, Vec<Diagnostic>> {
        Self::with_loaded(manifest_path, Ok)
    }

    /// Like [Self::load], holding and rechecking the inputs around the operation.
    pub(crate) fn with_loaded<T>(
        manifest_path: &Path,
        operation: impl FnOnce(Self) -> Result<T, Vec<Diagnostic>>,
    ) -> Result<T, Vec<Diagnostic>> {
        match super::with_authenticated_project(manifest_path, |_| Ok(())) {
            Err(errors) => Self::with_after_refusal(manifest_path, errors, operation),
            Ok(()) => with_held_program(manifest_path, |_, program| operation(program)).map_err(
                |errors| {
                    if !errors.is_empty() {
                        return errors;
                    }
                    vec![Diagnostic::io(
                        "SPX-G172",
                        "this Project does not run as one program, so it takes no program option",
                    )
                    .with_help(
                        "a Project without a `profile`, native law sources, interfaces and agents \
                     does; run this one without `--native`, `--allow-*` and arguments",
                    )]
                },
            ),
        }
    }

    /// Join exactly the sources held by a checked snapshot, including its
    /// resolved dependencies. A second load by pathname could bind a different
    /// set of inputs to the revision of the first load.
    pub fn join_checked(
        snapshot: &super::ProjectSnapshot,
        unjoined: impl FnOnce() -> Diagnostic,
    ) -> Result<Self, Vec<Diagnostic>> {
        let manifest = snapshot.manifest();
        if !joinable(manifest) {
            return Err(vec![unjoined()]);
        }
        let sources = snapshot
            .sources()
            .iter()
            .map(|source| SemanticWorkspaceSource {
                path: source.path().to_owned(),
                source: source.source().to_owned(),
            })
            .collect::<Vec<_>>();
        let mut linked = link_sources(manifest, &sources, snapshot.root().to_owned())?;
        linked.checked_revision = Some(snapshot.project_revision().to_owned());
        Ok(linked)
    }

    /// The revision emitted by a checked Project report, or the join revision when no snapshot exists.
    pub fn report_revision(&self) -> &str {
        self.checked_revision.as_deref().unwrap_or(&self.revision)
    }

    /// The Project as one program, after the ordinary link gave `errors`. They
    /// are returned where they are no refusal of the scalar profile, and where
    /// the modules cannot be joined.
    pub fn after_refusal(
        manifest_path: &Path,
        errors: Vec<Diagnostic>,
    ) -> Result<Self, Vec<Diagnostic>> {
        Self::with_after_refusal(manifest_path, errors, Ok)
    }

    /// [`Self::after_refusal`], and `operation` on the program while its inputs
    /// are held. They are rechecked when it returns, so no result describes
    /// sources that changed in the meantime.
    pub fn with_after_refusal<T>(
        manifest_path: &Path,
        errors: Vec<Diagnostic>,
        operation: impl FnOnce(Self) -> Result<T, Vec<Diagnostic>>,
    ) -> Result<T, Vec<Diagnostic>> {
        if !Self::may_follow(&errors) {
            return Err(errors);
        }
        with_held_program(manifest_path, |_, program| operation(program)).map_err(|refusal| {
            if refusal.is_empty() {
                errors.into_iter().map(explain_permits).collect()
            } else {
                refusal
            }
        })
    }

    /// Whether `errors` are refusals of the scalar profile and nothing else.
    pub fn may_follow(errors: &[Diagnostic]) -> bool {
        !errors.is_empty()
            && errors
                .iter()
                .all(|error| PROFILE_REFUSALS.contains(&error.code))
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    /// The canonical directory of the manifest.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The revision of all modules of the Project, joined.
    pub fn revision(&self) -> &str {
        &self.revision
    }

    /// The manifest that was read with the sources.
    pub fn manifest(&self) -> &ProjectManifest {
        &self.manifest
    }

    /// The file of `span`, which points into [`Self::text`], and its place there.
    pub fn place_span(&self, span: Span) -> Option<(String, Span)> {
        self.layout.placed(span)
    }

    /// The entry module and the modules it reaches, verified.
    pub fn program(&self) -> &Program {
        &self.program
    }

    /// All modules of the Project, checked as one program.
    pub fn whole(&self) -> &ResolvedProgram {
        &self.whole
    }

    /// The program of which [`Self::whole`] is the checked form.
    pub fn joined(&self) -> &Program {
        &self.joined
    }

    /// The functions that a Web package offers, with the part of the program that
    /// they reach. `None` where the manifest names no function but `main`: that
    /// package is the page of the whole program.
    pub fn web_exports(&self) -> Option<(Program, &[String])> {
        let functions = &self.program.functions;
        let main = functions.iter().find(|item| item.name == "main");
        let main = main.map(|item| item.stable_id.as_str());
        let exports = self.web_exports.as_slice();
        if exports.iter().all(|id| Some(id.as_str()) == main) {
            return None;
        }
        Some((exports::reached(&self.program, exports), exports))
    }

    /// The warnings of the check, in the terms of the sources.
    pub fn warnings(&self) -> &[Diagnostic] {
        &self.warnings
    }

    /// The text that the spans of [`Self::program`] point into. It holds each
    /// module whole, so it is not itself one source.
    pub fn text(&self) -> &str {
        &self.layout.text
    }

    /// The file and the line there of a line of [`Self::text`].
    pub fn place(&self, line: usize) -> (&str, usize) {
        let part = self.layout.part(line);
        (part.path.as_str(), line.saturating_sub(part.lines))
    }

    /// `errors` about [`Self::program`] in the terms of the sources.
    pub fn locate(&self, errors: Vec<Diagnostic>) -> Vec<Diagnostic> {
        self.layout.locate(errors)
    }

    /// `report` with the authored spelling of each name.
    pub fn authored(&self, report: &str) -> String {
        self.layout.authored(report)
    }

    /// The C text of [`Self::program`] with the authored names in what a failed
    /// contract prints. Elsewhere C has identities and numbers for names, and
    /// words of its own that may read like a new spelling.
    pub fn authored_c(&self, c_source: &str) -> String {
        let mut text = String::with_capacity(c_source.len());
        for line in c_source.split_inclusive('\n') {
            let contract = line.contains("spx_rt_contract")
                || line.contains("spx_contract_arguments_written = snprintf(");
            match line.find('"').filter(|_| contract) {
                Some(start) => {
                    text.push_str(&line[..start]);
                    text.push_str(&self.authored(&line[start..]));
                }
                None => text.push_str(line),
            }
        }
        text
    }
}

fn explain_permits(error: Diagnostic) -> Diagnostic {
    if error.help.is_none() && error.message.ends_with(PERMITS_REFUSAL) {
        return error.with_help(PERMITS_HELP);
    }
    error
}

impl Layout {
    /// The index of the part that holds `line`, which counts from 1.
    fn index(&self, line: usize) -> usize {
        let after = self.parts.partition_point(|part| part.lines < line);
        after.saturating_sub(1)
    }

    fn part(&self, line: usize) -> &Part {
        &self.parts[self.index(line)]
    }

    fn authored(&self, text: &str) -> String {
        let mut text = text.to_owned();
        for (new, old) in &self.respelled {
            if text.contains(new.as_str()) {
                text = text.replace(new.as_str(), old);
            }
        }
        text
    }

    /// `span` in its own file. Synthesized code has no place to move.
    fn placed(&self, span: Span) -> Option<(String, Span)> {
        if span.line == 0 {
            return None;
        }
        let part = self.part(span.line);
        let moved = Span {
            start: span.start.saturating_sub(part.bytes),
            end: span.end.saturating_sub(part.bytes),
            line: span.line - part.lines,
            column: span.column,
        };
        Some((part.path.clone(), moved))
    }

    /// One provider may have several local aliases. Recover only the spelling
    /// at this call, while the span still addresses the joined source and the
    /// module's checked name map is available.
    fn locate_calls(&self, mut errors: Vec<Diagnostic>, names: &[Names]) -> Vec<Diagnostic> {
        for error in &mut errors {
            if error.code != "SPX-T225" {
                continue;
            }
            let Some(span) = error.span.filter(|span| span.line > 0) else {
                continue;
            };
            let Some(call) = self.text.get(span.start..span.end) else {
                continue;
            };
            let Some((word, _)) = call.split_once(['<', '(']) else {
                continue;
            };
            let local = word.trim();
            let module = self.parts.partition_point(|part| part.lines < span.line);
            let Some(joined) = names
                .get(module.saturating_sub(1))
                .and_then(|n| n.values.get(local))
            else {
                continue;
            };
            error.message = error
                .message
                .replace(&format!("`{joined}`"), &format!("`{local}`"))
                .into();
            if let Some(help) = &mut error.help {
                *help = help.replace(&format!("`{joined}<"), &format!("`{local}<"));
            }
        }
        self.locate(errors)
    }

    fn locate(&self, errors: Vec<Diagnostic>) -> Vec<Diagnostic> {
        errors
            .into_iter()
            .map(|mut error| {
                if let Some((path, span)) = error.span.and_then(|span| self.placed(span)) {
                    error.path = Some(path);
                    error.span = Some(span);
                }
                if let Some(related) = &mut error.related {
                    related.update(|locations| {
                        for location in locations {
                            if let Some((path, span)) = self.placed(location.span) {
                                location.path = Some(path);
                                location.span = span;
                            }
                            location.label = self.authored(&location.label);
                        }
                    });
                }
                if !self.respelled.is_empty() {
                    error.message = self.authored(&error.message).into();
                    error.help = error.help.map(|help| self.authored(&help));
                }
                error
            })
            .collect()
    }
}

struct Inputs {
    manifest: ProjectManifest,
    sources: Vec<SemanticWorkspaceSource>,
}

/// Whether the joined linker takes a Project with this manifest. It joins the
/// test module with the rest, so it cannot keep test packages out of artifacts.
fn joinable(manifest: &ProjectManifest) -> bool {
    manifest.project_profile() == ProjectProfile::ScalarV1
        && manifest.test_dependencies().is_empty()
        && manifest.law_sources().is_empty()
        && manifest.rust_async_exports().is_empty()
}

fn with_held_program<T>(
    manifest_path: &Path,
    operation: impl FnOnce(&mut super::ProjectSnapshot<Inputs>, ProjectProgram) -> Result<T, Refusal>,
) -> Result<T, Refusal> {
    let (snapshot, ()) = super::snapshot_building::load_snapshot_building_with_controls(
        manifest_path,
        ProjectHostAccess::Generic,
        |manifest, mut sources, _| {
            if !joinable(&manifest) {
                return Err(Refusal::new());
            }
            // The modules of `std.*` are in the compiler, those of other packages in
            // the files that the manifest lists.
            super::standard_dependencies::extend_sources(&manifest, &mut sources)?;
            Ok::<_, Refusal>((Arc::new(Inputs { manifest, sources }), ()))
        },
    )?;
    operate(snapshot, operation)
}

/// Join the held inputs and lend them to `operation` between two rechecks.
fn operate<T>(
    snapshot: super::ProjectSnapshot<Inputs>,
    operation: impl FnOnce(&mut super::ProjectSnapshot<Inputs>, ProjectProgram) -> Result<T, Refusal>,
) -> Result<T, Refusal> {
    super::with_snapshot_operation(snapshot, |held| {
        let inputs = &held.revision;
        let program = link_sources(&inputs.manifest, &inputs.sources, held.root.clone())?;
        held.recheck()?;
        operation(held, program)
    })
}

fn link_sources(
    manifest: &ProjectManifest,
    sources: &[SemanticWorkspaceSource],
    root: PathBuf,
) -> Result<ProjectProgram, Refusal> {
    let (own, dependencies): (Vec<_>, Vec<_>) = sources
        .iter()
        .partition(|source| manifest.sources().contains(&source.path));
    let dependencies = imported(&own, dependencies)?;
    let (modules, mut layout) = parse(manifest, own, dependencies)?;
    let targets = targets(&modules);
    check_modules(manifest, &modules)?;
    check_exports(manifest, &modules, &targets)?;
    // The joined program keeps no `permit` of a dependency, so the verifier
    // would not see a mistake in it.
    let misplaced: Vec<_> = modules
        .iter()
        .flat_map(|module| provider_mode::check(&module.program))
        .collect();
    if !misplaced.is_empty() {
        return Err(layout.locate(misplaced));
    }
    let providers = modules
        .iter()
        .enumerate()
        .map(|(index, _)| check_uses(index, &modules, &targets))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|errors| layout.locate(errors))?;
    let mut reached = reachable(&providers).ok_or_else(Refusal::new)?;
    reached.retain(|index| modules[*index].own);
    let needed = used(&modules, &targets, &reached);
    check_authority(&modules, &reached, &needed).map_err(|errors| layout.locate(errors))?;
    let entry = &modules[0].program;
    check_provider_modes(&modules, &needed, &entry.permits.iter().collect(), entry)
        .map_err(|errors| layout.locate(errors))?;

    let test_main = check_test_main(manifest, &modules).map_err(|errors| layout.locate(errors))?;
    let (names, respelled) = spellings(&modules, &targets, &layout.text);
    layout.respelled = respelled;
    // Every module of the Project is checked, as the ordinary link does it.
    let all: Vec<usize> = (0..modules.len())
        .filter(|index| modules[*index].own)
        .collect();
    let permitted: BTreeSet<&String> = modules
        .iter()
        .filter(|module| module.own)
        .flat_map(|module| &module.program.permits)
        .collect();
    let needed_by_all = used(&modules, &targets, &all);
    // What the entry module does not reach, the test module does.
    let tests = modules
        .iter()
        .map(|module| &module.program)
        .find(|program| program.module == manifest.test_module())
        .unwrap_or(entry);
    check_provider_modes(&modules, &needed_by_all, &permitted, tests)
        .map_err(|errors| layout.locate(errors))?;
    let whole = join(
        &modules,
        &names,
        &all,
        &needed_by_all,
        permitted.into_iter().cloned().collect(),
    );
    let program = join(
        &modules,
        &names,
        &reached,
        &needed,
        modules[0].program.permits.clone(),
    );
    let failed =
        |diagnostics: &[Diagnostic]| diagnostics.iter().any(|item| item.severity.is_error());
    let analysis = crate::verify::analyze(&whole);
    if failed(&analysis.diagnostics) {
        return Err(layout.locate_calls(analysis.diagnostics, &names));
    }
    let checked = analysis.resolved.ok_or_else(Refusal::new)?;
    // The checked whole applies its helpers, perhaps only from the test module.
    // A smaller entry join may keep a helper and no call: that projection alone
    // drops it, checked, before the ordinary verification. `whole` is untouched.
    let mut program = program;
    if reached.len() < all.len() && crate::inline_views::present(&whole) {
        crate::inline_views::prune_unused_selection(&mut program)
            .map_err(|errors| layout.locate_calls(errors, &names))?;
    }
    let selected = crate::verify::verify(&program);
    if failed(&selected) {
        return Err(layout.locate_calls(selected, &names));
    }
    Ok(ProjectProgram {
        checked_revision: None,
        manifest: manifest.clone(),
        name: manifest.name().to_owned(),
        root,
        revision: crate::graph::revision(&whole),
        program,
        joined: whole,
        own: modules
            .iter()
            .filter(|module| module.own)
            .map(|module| module.program.functions.len())
            .sum(),
        whole: checked,
        test_module: manifest.test_module().to_owned(),
        test_main,
        web_exports: manifest.web_exports().to_vec(),
        warnings: layout.locate(analysis.diagnostics),
        layout,
    })
}

/// The sources of `dependencies` that the modules of `own` import, also
/// through each other.
fn imported<'a>(
    own: &[&SemanticWorkspaceSource],
    dependencies: Vec<&'a SemanticWorkspaceSource>,
) -> Result<Vec<&'a SemanticWorkspaceSource>, Refusal> {
    if dependencies.is_empty() {
        return Ok(dependencies);
    }
    let read = |source: &SemanticWorkspaceSource| {
        #[cfg(test)]
        tests::import_read(source);
        let mut program = crate::parse(&source.source, &source.path).map_err(|_| Refusal::new())?;
        let imports: Vec<String> = program
            .module_uses
            .drain(..)
            .map(|import| import.target_module)
            .collect();
        Ok::<_, Refusal>((std::mem::take(&mut program.module), imports))
    };
    // Parse every offering before any project source, even unused duplicates.
    let (offered, targets): (Vec<_>, Vec<_>) = dependencies
        .iter()
        .map(|source| read(source))
        .collect::<Result<_, _>>()?;
    let mut pending = Vec::new();
    for source in own {
        pending.extend(read(source)?.1);
    }
    if pending.is_empty() {
        return Ok(Vec::new());
    }
    // Only the first provider expands a name. Taking its list both marks
    // the name reached (even for an empty list) and moves the imports once.
    let mut index = BTreeMap::new();
    for (module, imports) in offered.iter().zip(targets) {
        #[cfg(test)]
        tests::import_probe(0);
        index.entry(module.as_str()).or_insert(Some(imports));
    }
    while let Some(name) = pending.pop() {
        #[cfg(test)]
        tests::import_probe(1);
        if let Some(imports) = index.get_mut(name.as_str()).and_then(Option::take) {
            pending.extend(imports);
        }
    }
    // Keep every matching source in its original slot order. Later link
    // checks still see duplicates and retain their original refusal.
    Ok(dependencies
        .into_iter()
        .zip(&offered)
        .filter(|(_, module)| {
            #[cfg(test)]
            tests::import_probe(2);
            matches!(index.get(module.as_str()), Some(None))
        })
        .map(|(source, _)| source)
        .collect())
}

/// `source` behind blank text of `bytes` bytes with `lines` line breaks. Every
/// module ends with a line break, so there are never more line breaks than
/// bytes, and the first module has neither before it.
fn placed_source(bytes: usize, lines: usize, source: &str) -> String {
    let mut placed = " ".repeat(bytes - lines);
    placed.extend(std::iter::repeat_n('\n', lines));
    placed.push_str(source);
    placed
}

/// The own modules of the Project, the entry module first, so that its spans
/// are those of its file, then those of the dependencies.
fn parse<'a>(
    manifest: &ProjectManifest,
    sources: Vec<&'a SemanticWorkspaceSource>,
    dependencies: Vec<&'a SemanticWorkspaceSource>,
) -> Result<(Vec<Module>, Layout), Refusal> {
    let header = format!("module {};", manifest.entry());
    let (mut ordered, others): (Vec<_>, Vec<_>) = sources
        .into_iter()
        .partition(|source| source.source.lines().any(|line| line == header));
    ordered.extend(others);
    let own = ordered.len();
    ordered.extend(dependencies);
    let mut modules: Vec<Module> = Vec::with_capacity(ordered.len());
    let mut layout = Layout {
        text: String::new(),
        parts: Vec::with_capacity(ordered.len()),
        respelled: Vec::new(),
    };
    let mut lines = 0;
    for source in ordered {
        let bytes = layout.text.len();
        let placed = placed_source(bytes, lines, &source.source);
        let program = crate::parse(&placed, &source.path).map_err(|_| Refusal::new())?;
        let words = lex(&source.source, &source.path)
            .map_err(|_| Refusal::new())?
            .into_iter()
            .filter_map(|token| match token.kind {
                TokenKind::Ident(word) => Some(word),
                _ => None,
            })
            .collect();
        layout.parts.push(Part {
            module: program.module.clone(),
            path: source.path.clone(),
            bytes,
            lines,
        });
        layout.text.push_str(&source.source);
        layout.text.push('\n');
        lines += source.source.matches('\n').count() + 1;
        modules.push(Module {
            program,
            own: modules.len() < own,
            words,
        });
    }
    let distinct: BTreeSet<&str> = modules
        .iter()
        .map(|module| module.program.module.as_str())
        .collect();
    let entry = modules.first().map(|module| module.program.module.as_str());
    if distinct.len() != modules.len() || entry != Some(manifest.entry()) {
        return Err(Refusal::new());
    }
    Ok((modules, layout))
}

/// The declarations with a written identity. The verifier refuses an identity
/// that two modules declare.
fn targets(modules: &[Module]) -> BTreeMap<&str, Target<'_>> {
    let mut targets = BTreeMap::new();
    for (index, module) in modules.iter().enumerate() {
        let program = &module.program;
        let functions = program.functions.iter().filter(|item| item.explicit_id);
        let types = program.types.iter().filter(|item| item.explicit_id);
        let protocols = program.protocols.iter().filter(|item| item.explicit_id);
        let declared = functions
            .map(|item| (&item.stable_id, &item.name, Declared::Function(item)))
            .chain(types.map(|item| (&item.stable_id, &item.name, Declared::Type(item))))
            .chain(protocols.map(|item| (&item.stable_id, &item.name, Declared::Protocol)));
        for (id, name, declared) in declared {
            targets.entry(id.as_str()).or_insert(Target {
                module: index,
                name: name.as_str(),
                declared,
            });
        }
    }
    targets
}

/// What a joined program cannot hold, or a Project may not contain.
fn check_modules(manifest: &ProjectManifest, modules: &[Module]) -> Result<(), Refusal> {
    let main = |program: &Program| {
        program
            .functions
            .iter()
            .any(|function| function.name == "main")
    };
    let joinable = modules.iter().enumerate().all(|(index, module)| {
        let program = &module.program;
        program.interfaces.is_empty()
            && program.agents.is_empty()
            && (index == 0
                || !module.own
                || program.module == manifest.test_module()
                || !main(program))
    });
    // What a dependency permits says nothing about what the Project calls.
    let permitted = modules
        .iter()
        .filter(|module| module.own)
        .all(|module| single_file_permits(&module.program.permits));
    if joinable && permitted && main(&modules[0].program) {
        Ok(())
    } else {
        Err(Refusal::new())
    }
}

/// The test module's `main` runs as a test, which its identity selects.
fn check_test_main(
    manifest: &ProjectManifest,
    modules: &[Module],
) -> Result<Option<String>, Refusal> {
    let main = modules
        .iter()
        .map(|module| &module.program)
        .filter(|program| program.module == manifest.test_module())
        .find_map(|program| {
            let main = program.functions.iter().find(|item| item.name == "main")?;
            Some((program, main))
        });
    match main {
        Some((program, main)) if !main.explicit_id => Err(vec![Diagnostic::error(
            "SPX-G172",
            "the `main` of the test module has no `@id`",
            main.name_span,
        )
        .at_path(&program.path)
        .with_help(format!("write `@id(\"{}.main\")` above it", program.module))]),
        main => Ok(main.map(|(_, main)| main.stable_id.clone())),
    }
}

/// Whether a single file with these permits runs. A provider mode is no
/// capability, so it does not decide this; the program keeps it for the host.
fn single_file_permits(permits: &[String]) -> bool {
    let permits: Vec<String> = permits
        .iter()
        .filter(|effect| provider_mode::restricted(effect).is_none())
        .cloned()
        .collect();
    permits.is_empty()
        || crate::source_command::runs_as_command(&permits)
        || crate::source_grants::selects(&permits)
}

/// A Web export keeps the signature that the host boundary takes.
fn check_exports(
    manifest: &ProjectManifest,
    modules: &[Module],
    targets: &BTreeMap<&str, Target<'_>>,
) -> Result<(), Refusal> {
    let scalar = |ty: &Type| {
        matches!(
            ty,
            Type::I64 | Type::I32 | Type::U8 | Type::Char | Type::F32 | Type::F64 | Type::Bool
        )
    };
    let admitted = manifest.web_exports().iter().all(|id| {
        let own = targets
            .get(id.as_str())
            .filter(|target| modules[target.module].own);
        matches!(
            own.map(|target| target.declared),
            Some(Declared::Function(function)) if function.type_parameters.is_empty()
                && scalar(&function.return_type)
                && function
                    .params
                    .iter()
                    .all(|param| param.mode == ParamMode::Value && scalar(&param.ty))
        )
    });
    admitted.then_some(()).ok_or_else(Refusal::new)
}

/// Check each `use` of module `index`. Returns the modules it names.
fn check_uses(
    index: usize,
    modules: &[Module],
    targets: &BTreeMap<&str, Target<'_>>,
) -> Result<BTreeSet<usize>, Refusal> {
    let program = &modules[index].program;
    let own = modules[index].own;
    let mut providers = BTreeSet::new();
    let mut aliases = BTreeSet::new();
    let mut identities = BTreeSet::new();
    for import in &program.module_uses {
        // The index holds every written identity. A package may hide some.
        if let Some(provider) = modules
            .iter()
            .find(|module| module.program.module == import.target_module)
        {
            crate::package_interface::check_import(program, import, &provider.program)
                .map_err(|error| vec![error])?;
        }
        let known = targets.get(import.persistent_id.as_str()).filter(|target| {
            target.declared.kind() == import.kind
                && target.module != index
                && modules[target.module].program.module == import.target_module
                // A dependency knows nothing of the Project.
                && (own || !modules[target.module].own)
        });
        let taken = !aliases.insert((import.kind, import.alias.as_str()))
            || !identities.insert((import.kind, import.persistent_id.as_str()))
            || declares(program, import);
        let Some(target) = known.filter(|_| !taken) else {
            return Err(Refusal::new());
        };
        providers.insert(target.module);
        if own {
            check_exposed(program, import, target, modules, targets)?;
        }
    }
    Ok(providers)
}

/// The operation of the language that the imported function of `std.collections`
/// or `std.mem` is another name for. The compiler reserves the declarations for
/// their own module, so the operation takes the place of the call.
fn builtin(import: &ModuleUse) -> Option<&'static str> {
    if import.kind != ModuleUseKind::Function {
        return None;
    }
    let id = import.persistent_id.as_str();
    if import.target_module == crate::vec_ops::MODULE {
        crate::vec_ops::wrapper_by_id(id).map(|operation| operation.name())
    } else if import.target_module == crate::box_ops::MODULE {
        crate::box_ops::wrapper_by_id(id).map(|operation| operation.name())
    } else {
        None
    }
}

/// Whether the alias of `import` already means something in `program`.
fn declares(program: &Program, import: &ModuleUse) -> bool {
    let alias = import.alias.as_str();
    match import.kind {
        ModuleUseKind::Function => {
            alias == "main"
                || crate::vec_ops::by_name(alias).is_some()
                || program.functions.iter().any(|item| item.name == alias)
        }
        ModuleUseKind::Type | ModuleUseKind::Protocol => {
            crate::prelude::is_reserved_type_name(alias)
                || program.types.iter().any(|item| item.name == alias)
                || program.protocols.iter().any(|item| item.name == alias)
        }
    }
}

/// A module names every type that an imported signature shows it, and each
/// class that an imported class extends. Joining would otherwise give it types
/// that it never asked for.
fn check_exposed(
    program: &Program,
    import: &ModuleUse,
    target: &Target<'_>,
    modules: &[Module],
    targets: &BTreeMap<&str, Target<'_>>,
) -> Result<(), Refusal> {
    let mut shown = Vec::new();
    match target.declared {
        Declared::Function(function) => {
            for param in &function.params {
                named(&param.ty, &mut shown);
            }
            named(&function.return_type, &mut shown);
            shown.retain(|name| {
                !function
                    .type_parameters
                    .iter()
                    .any(|parameter| parameter.name == *name)
            });
        }
        Declared::Type(declaration) => {
            if let (Some(parent), TypeDeclarationKind::Class { .. }) =
                (&declaration.extends, &declaration.kind)
            {
                named(parent, &mut shown);
            }
        }
        Declared::Protocol => {}
    }
    let provider = &modules[target.module].program;
    for name in shown {
        // A name that the provider neither declares nor imports is the
        // compiler's own.
        let (id, explicit) = if let Some(own) = provider.types.iter().find(|ty| ty.name == name) {
            (own.stable_id.as_str(), own.explicit_id)
        } else if let Some(other) = provider
            .module_uses
            .iter()
            .find(|other| other.kind == ModuleUseKind::Type && other.alias == name)
        {
            (other.persistent_id.as_str(), true)
        } else {
            continue;
        };
        let imported = program
            .module_uses
            .iter()
            .any(|other| other.kind == ModuleUseKind::Type && other.persistent_id == id);
        let own = program.types.iter().any(|ty| ty.stable_id == id);
        if imported || own {
            continue;
        }
        let owner = targets
            .get(id)
            .map_or(import.target_module.as_str(), |owner| {
                modules[owner.module].program.module.as_str()
            });
        let help = if explicit {
            format!("add `use type @id(\"{id}\") from {owner} as {name};` after the module line")
        } else {
            format!("give `{name}` an `@id` in module `{owner}`, then import it with `use type`")
        };
        return Err(vec![refused(
            program,
            import,
            format!(
                "`{}` shows type `{name}`, which this module does not import",
                import.alias
            ),
        )
        .with_help(help)]);
    }
    Ok(())
}

/// The names in `ty`, outermost first.
fn named<'a>(ty: &'a Type, names: &mut Vec<&'a str>) {
    match ty {
        Type::Named { name, arguments } => {
            names.push(name);
            for argument in arguments {
                named(argument, names);
            }
        }
        Type::Function { parameters, result } => {
            for parameter in parameters {
                named(parameter, names);
            }
            named(result, names);
        }
        _ => {}
    }
}

fn refused(program: &Program, import: &ModuleUse, message: String) -> Diagnostic {
    Diagnostic::error("SPX-G172", message, import.span).at_path(&program.path)
}

/// The modules that the entry module reaches, itself first, or `None` where
/// imports of the Project form a cycle.
fn reachable(providers: &[BTreeSet<usize>]) -> Option<Vec<usize>> {
    // Remove modules without an unvisited provider until none is left.
    let mut settled = BTreeSet::new();
    while settled.len() < providers.len() {
        let ready: Vec<usize> = (0..providers.len())
            .filter(|index| !settled.contains(index) && providers[*index].is_subset(&settled))
            .collect();
        if ready.is_empty() {
            return None;
        }
        settled.extend(ready);
    }
    let mut reached = BTreeSet::from([0]);
    let mut pending = vec![0];
    while let Some(index) = pending.pop() {
        for provider in &providers[index] {
            if reached.insert(*provider) {
                pending.push(*provider);
            }
        }
    }
    Some(reached.into_iter().collect())
}

/// For each dependency module that the own modules `selected` use, also
/// through another one, the names of the functions that they can reach.
/// `None` stands for every other module.
fn used(
    modules: &[Module],
    targets: &BTreeMap<&str, Target<'_>>,
    selected: &[usize],
) -> Vec<Option<BTreeSet<String>>> {
    let mut used: Vec<Option<BTreeSet<String>>> = modules.iter().map(|_| None).collect();
    // A module with a name that it spells.
    let mut pending: Vec<(usize, String)> = Vec::new();
    for index in selected {
        let imports = &modules[*index].program.module_uses;
        pending.extend(imports.iter().map(|import| (*index, import.alias.clone())));
    }
    while let Some((index, name)) = pending.pop() {
        let program = &modules[index].program;
        if let Some(functions) = &mut used[index] {
            let declared = program.functions.iter().find(|item| item.name == name);
            if let Some(function) = declared {
                if functions.insert(name.clone()) {
                    let names = names::mentioned_by(function);
                    pending.extend(names.into_iter().map(|name| (index, name)));
                }
            }
        }
        let imports = program.module_uses.iter();
        for import in imports.filter(|import| import.alias == name && builtin(import).is_none()) {
            let Some(target) = targets.get(import.persistent_id.as_str()) else {
                continue;
            };
            let provider = &modules[target.module];
            if provider.own {
                continue;
            }
            if used[target.module].is_none() {
                used[target.module] = Some(BTreeSet::new());
                let names = always_used(&provider.program);
                pending.extend(names.into_iter().map(|name| (target.module, name)));
            }
            if import.kind == ModuleUseKind::Function {
                pending.push((target.module, target.name.to_owned()));
            }
        }
    }
    used
}

/// The names that a dependency module needs whichever function is called.
fn always_used(program: &Program) -> BTreeSet<String> {
    let mut names = names::mentioned_by_types(program);
    // These name functions by other means than their spelling.
    if !program.implementations.is_empty() || !program.session_protocols.is_empty() {
        names.extend(program.functions.iter().map(|item| item.name.clone()));
    }
    names
}

fn methods(program: &Program) -> impl Iterator<Item = &Function> {
    program.types.iter().flat_map(|item| match &item.kind {
        TypeDeclarationKind::Class { methods, .. } => methods.as_slice(),
        _ => &[],
    })
}

fn symbolic_callback_effect(function: &Function, effect: &str) -> bool {
    effect.strip_prefix("callback.").is_some_and(|name| {
        function
            .params
            .iter()
            .any(|param| param.name == name && matches!(param.ty, Type::Function { .. }))
    })
}

/// Each module states its own authority, and the entry module states that of
/// the program: the own modules `reached` permit no more, and what they use of
/// a dependency needs no more.
fn check_authority(
    modules: &[Module],
    reached: &[usize],
    used: &[Option<BTreeSet<String>>],
) -> Result<(), Refusal> {
    for module in modules {
        let program = &module.program;
        for function in program.functions.iter().chain(methods(program)) {
            let missing = function.effects.iter().find(|effect| {
                !symbolic_callback_effect(function, effect) && !program.permits.contains(effect)
            });
            if let Some(effect) = missing {
                return Err(vec![Diagnostic::error(
                    "SPX-G172",
                    format!(
                        "function `{}` uses `{effect}`, which module `{}` does not permit",
                        function.name, program.module
                    ),
                    function.name_span,
                )
                .at_path(&program.path)
                .with_help(format!(
                    "add `{effect}` to the `permit {{ … }}` after the `use` lines of this module"
                ))]);
            }
        }
    }
    let entry = &modules[0].program;
    // The entry module is the first part, so line 1 is its own.
    let top = Span {
        start: 0,
        end: 0,
        line: 1,
        column: 1,
    };
    for (module, names) in modules.iter().zip(used) {
        let Some(names) = names else {
            continue;
        };
        let program = &module.program;
        let functions = program
            .functions
            .iter()
            .filter(|function| names.contains(&function.name));
        for function in functions.chain(methods(program)) {
            let missing = function.effects.iter().find(|effect| {
                !symbolic_callback_effect(function, effect) && !entry.permits.contains(effect)
            });
            if let Some(effect) = missing {
                return Err(vec![Diagnostic::error(
                    "SPX-G172",
                    format!(
                        "function `{}` of the dependency `{}` uses `{effect}`, which the entry \
                         module `{}` does not permit",
                        function.name, program.module, entry.module
                    ),
                    top,
                )
                .at_path(&entry.path)
                .with_help(format!(
                    "a dependency has the authority that the entry module names: add `{effect}` \
                     to the `permit {{ … }}` of `{}`, or do not call what uses it",
                    entry.module
                ))]);
            }
        }
    }
    for program in reached.iter().map(|index| &modules[*index].program) {
        let missing = program
            .permits
            .iter()
            .find(|effect| !entry.permits.contains(effect));
        if let Some(effect) = missing {
            return Err(vec![Diagnostic::error(
                "SPX-G172",
                format!(
                    "module `{}` permits `{effect}`, which the entry module `{}` does not permit",
                    program.module, entry.module
                ),
                top,
            )
            .at_path(&entry.path)
            .with_help(format!(
                "a Project has the authority that its entry module names: add `{effect}` to the \
                 `permit {{ … }}` of `{}`, or remove it from `{}`",
                entry.module, program.module
            ))]);
        }
    }
    Ok(())
}

/// A dependency may state a provider mode for its whole module, and not in each
/// `uses`. Where the program reaches a capability that the mode restricts,
/// `permitted` must hold the mode too. Joining would otherwise lift it.
fn check_provider_modes(
    modules: &[Module],
    used: &[Option<BTreeSet<String>>],
    permitted: &BTreeSet<&String>,
    holder: &Program,
) -> Result<(), Refusal> {
    for (module, names) in modules.iter().zip(used) {
        let Some(names) = names else {
            continue;
        };
        let program = &module.program;
        let effects: BTreeSet<&str> = program
            .functions
            .iter()
            .filter(|function| names.contains(&function.name))
            .chain(methods(program))
            .flat_map(|function| function.effects.iter().map(String::as_str))
            .collect();
        let missing = program.permits.iter().find(|effect| {
            !permitted.contains(effect)
                && provider_mode::applies(effect, |base| effects.contains(base))
        });
        if let Some(mode) = missing {
            let span = holder
                .functions
                .first()
                .map_or(Span::default(), |function| function.name_span);
            return Err(vec![Diagnostic::error(
                provider_mode::CODE,
                format!(
                    "the dependency `{}` requires provider mode `{mode}`, which module `{}` does \
                     not permit",
                    program.module, holder.module
                ),
                span,
            )
            .at_path(&holder.path)
            .with_help(format!(
                "add `{mode}` to the `permit {{ … }}` of `{}`, or do not call what the mode \
                 restricts",
                holder.module
            ))]);
        }
    }
    Ok(())
}

/// The names that change in each module, and each new spelling with the
/// authored one.
fn spellings(
    modules: &[Module],
    targets: &BTreeMap<&str, Target<'_>>,
    text: &str,
) -> (Vec<Names>, Vec<(String, String)>) {
    let mut taken: BTreeSet<String> = modules
        .iter()
        .flat_map(|module| module.words.iter().cloned())
        .collect();
    let mut respelled = Vec::new();
    let mut names: Vec<Names> = Vec::with_capacity(modules.len());
    for (index, module) in modules.iter().enumerate() {
        let program = &module.program;
        let mut fresh = |name: &str| {
            // `test_` says what a case is, so only a case starts with it, and
            // `spx_` begins the names of the generated C.
            let module = program.module.replace('.', "_");
            let base = match name.strip_prefix(TEST_CASE_PREFIX) {
                Some(rest) => format!("{TEST_CASE_PREFIX}{module}_{rest}"),
                // Joined helpers are still source-level views. Neither a
                // collision nor a module named view.* may change that fact.
                None if name.starts_with("view_") && name != "view_" => {
                    format!("view_{module}_{name}")
                }
                None if ["test", "spx", "view"]
                    .contains(&module.split('_').next().unwrap_or("")) =>
                {
                    format!("in_{module}_{name}")
                }
                None => format!("{module}_{name}"),
            };
            let mut spelling = base.clone();
            let mut number = 2;
            // A report is turned back by its text, so not even a comment or an
            // `@id` may contain the spelling.
            while text.contains(&spelling) || !taken.insert(spelling.clone()) {
                spelling = format!("{base}_{number}");
                number += 1;
            }
            respelled.push((spelling.clone(), name.to_owned()));
            spelling
        };
        // Another module may spell the word only for this declaration.
        let clashes = |name: &str, id: &str| {
            modules.iter().enumerate().any(|(other, module)| {
                other != index
                    && module.words.contains(name)
                    && !module
                        .program
                        .module_uses
                        .iter()
                        .any(|import| import.alias == name && import.persistent_id == id)
            })
        };
        let mut own = Names::default();
        for function in &program.functions {
            let entry = index == 0 && function.name == "main";
            if !entry && clashes(&function.name, &function.stable_id) {
                own.values
                    .insert(function.name.clone(), fresh(&function.name));
            }
        }
        // `main` is the entry function in the entry module only.
        if index != 0 && !own.values.contains_key("main") {
            own.values.insert("main".to_owned(), fresh("main"));
        }
        let types = program
            .types
            .iter()
            .map(|item| (&item.name, &item.stable_id));
        let protocols = program
            .protocols
            .iter()
            .map(|item| (&item.name, &item.stable_id));
        for (name, id) in types.chain(protocols) {
            if clashes(name, id) && !own.types.contains_key(name) {
                own.types.insert(name.clone(), fresh(name));
            }
        }
        names.push(own);
    }
    // An alias gets the final spelling of its declaration.
    let imported: Vec<Vec<(ModuleUseKind, String, String)>> = modules
        .iter()
        .map(|module| {
            module
                .program
                .module_uses
                .iter()
                .filter_map(|import| {
                    if let Some(operation) = builtin(import) {
                        return Some((import.kind, import.alias.clone(), operation.to_owned()));
                    }
                    let target = targets.get(import.persistent_id.as_str())?;
                    let own = &names[target.module];
                    let changed = match import.kind {
                        ModuleUseKind::Function => &own.values,
                        ModuleUseKind::Type | ModuleUseKind::Protocol => &own.types,
                    };
                    let last = changed
                        .get(target.name)
                        .map_or(target.name, String::as_str)
                        .to_owned();
                    Some((import.kind, import.alias.clone(), last))
                })
                .collect()
        })
        .collect();
    for (own, imported) in names.iter_mut().zip(imported) {
        for (kind, alias, last) in imported {
            if alias == last {
                continue;
            }
            match kind {
                ModuleUseKind::Function => own.values.insert(alias, last),
                ModuleUseKind::Type | ModuleUseKind::Protocol => own.types.insert(alias, last),
            };
        }
    }
    // A spelling that contains another one is turned back first.
    respelled.sort_by(|left, right| {
        right
            .0
            .len()
            .cmp(&left.0.len())
            .then_with(|| left.0.cmp(&right.0))
    });
    (names, respelled)
}

/// The own modules `selected`, the entry module first, with what is `used` of
/// each dependency, as one program.
fn join(
    modules: &[Module],
    names: &[Names],
    selected: &[usize],
    used: &[Option<BTreeSet<String>>],
    permits: Vec<String>,
) -> Program {
    let renamed = |index: usize| {
        let mut program = modules[index].program.clone();
        if let Some(functions) = &used[index] {
            program
                .functions
                .retain(|function| functions.contains(&function.name));
        }
        names[index].apply(&mut program);
        program
    };
    let mut joined = renamed(0);
    joined.module_uses.clear();
    // Package boundaries end here, and the joined program is no package.
    joined.exports = None;
    joined.permits = permits;
    let dependencies = (0..modules.len()).filter(|index| used[*index].is_some());
    let own = selected.iter().copied().filter(|index| *index != 0);
    let mut session_protocols = std::mem::take(&mut joined.session_protocols).into_vec();
    for index in own.chain(dependencies) {
        let mut program = renamed(index);
        joined.types.append(&mut program.types);
        joined.protocols.append(&mut program.protocols);
        joined.implementations.append(&mut program.implementations);
        session_protocols.extend(std::mem::take(&mut program.session_protocols).into_vec());
        joined.functions.append(&mut program.functions);
    }
    joined.session_protocols = session_protocols.into_boxed_slice();
    joined
}

#[cfg(test)]
mod tests;
