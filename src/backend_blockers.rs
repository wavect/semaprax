//! Why a backend refuses a checked program, with the call paths from the entry
//! to each refused declaration. See `docs/BACKEND-BLOCKERS-V1.md`.
//!
//! The decisions are those of the ordinary emitters, which run to the end of
//! their declaration loop while this module records. Outside [`explain`] the
//! recorder is off, and an emitter stops at its first refusal. Emitted bytes
//! are dropped; nothing is written and no process starts.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

use serde_json::{json, Value};

mod closures;
pub(crate) mod profile;
mod routes;
#[cfg(test)]
mod tests;
use closures::Closures;
use routes::{Calls, Routes, MAX_SEGMENTS};

use crate::ast::{Program, Span};
use crate::call_index::PersistentCallIndex;
use crate::diagnostic::Diagnostic;
use crate::hir::{self, DeclarationId, ResolvedFunction, ResolvedProgram};
use crate::project::{ProjectManifest, ProjectProgram};

pub const SCHEMA: &str = "semaprax.backend-blockers.v1";
/// The largest report, whatever the caller asks for.
pub const MAX_REPORT_BYTES: usize = 1 << 20;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Target {
    /// C11 of [`crate::codegen::emit_c_for_build`]. Its only entry is `main`.
    Native,
    /// The module of [`crate::wasm::emit_module`], or for another entry than
    /// `main` of [`crate::wasm::emit_module_with_scalar_exports`].
    CoreWasm,
    /// The module inside the package of `build --target web`: the page of
    /// `main`, or the bindings of exported functions.
    Web,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Decision {
    /// The emitter accepted the program, and the manifest, if any, the target.
    Admitted,
    Blocked,
    /// The emitter accepted the program, but the manifest selects a profile
    /// with another emitter, which was not observed.
    Incomplete,
}

#[derive(Clone, Debug)]
pub struct Explanation {
    pub decision: Decision,
    /// Blockers that the byte limit left out of `report`.
    pub omitted: usize,
    /// One `semaprax.backend-blockers.v1` or `semaprax.profile-admission.v1` object.
    pub report: String,
}

type Recorded = Vec<(DeclarationId, Diagnostic)>;

thread_local! {
    static RECORDER: RefCell<Option<Recorded>> = const { RefCell::new(None) };
}

/// Ends recording, also on unwind.
struct Scope;

impl Drop for Scope {
    fn drop(&mut self) {
        RECORDER.set(None);
    }
}

/// Observe a second in-memory preparation after the real profile already
/// refused. Only a failing preparation can contribute declaration evidence.
/// Leave a surrounding recorder untouched if an observer is already active.
pub(crate) fn profile_refusals(
    prepare: impl FnOnce() -> Result<(), Vec<Diagnostic>>,
) -> Vec<(DeclarationId, Diagnostic)> {
    if RECORDER.with_borrow(Option::is_some) {
        return Vec::new();
    }
    RECORDER.set(Some(Recorded::new()));
    let _scope = Scope;
    match prepare() {
        Ok(()) => Vec::new(),
        Err(_) => RECORDER.take().unwrap_or_default(),
    }
}

/// The result of emitting `function`. While recording, its refusal is kept and
/// `None` lets the emitter go on to the next declaration. A refusal without a
/// message belongs to a resource ledger and always stops.
pub(crate) fn observe<T>(
    function: &ResolvedFunction,
    emitted: Result<T, Diagnostic>,
) -> Result<Option<T>, Diagnostic> {
    #[cfg(test)]
    let emitted = tests::forged(function, emitted);
    let refusal = match emitted {
        Ok(value) => return Ok(Some(value)),
        Err(refusal) => refusal,
    };
    RECORDER.with_borrow_mut(|slot| match slot {
        Some(recorded) if !refusal.message.is_empty() => {
            if recorded.iter().all(|(id, _)| *id != function.id) {
                recorded.push((function.id.clone(), refusal.placed(function.span)));
            }
            Ok(None)
        }
        _ => Err(refusal),
    })
}

/// Stops an emitter after its declaration loop if a declaration was refused, so
/// that no later stage reads the gap.
pub(crate) fn settle() -> Result<(), Diagnostic> {
    RECORDER.with_borrow(|slot| match slot.as_ref().and_then(|all| all.first()) {
        Some((_, refusal)) => Err(refusal.clone()),
        None => Ok(()),
    })
}

/// Forgets what an abandoned attempt refused, before an emitter tries another
/// lowering of the same program.
pub(crate) fn restart() {
    RECORDER.with_borrow_mut(|slot| {
        if let Some(recorded) = slot {
            recorded.clear();
        }
    });
}

/// What one run of an emitter refused: declarations in emission order, and any
/// distinct overriding refusal of the module as a whole. An accepted WebAssembly
/// module has its imports.
struct Observation {
    declarations: Recorded,
    module: Option<Diagnostic>,
    imports: Option<Vec<[String; 2]>>,
}

impl Observation {
    fn refused(&self) -> bool {
        self.module.is_some() || !self.declarations.is_empty()
    }
}

fn observation(program: &Program, target: Target, exports: &[String]) -> Observation {
    RECORDER.set(Some(Recorded::new()));
    let _scope = Scope;
    let emitted = match target {
        Target::Native => crate::codegen::emit_c_for_build(program).map(|_| None),
        Target::CoreWasm if exports.is_empty() => crate::wasm::emit_module(program).map(Some),
        Target::CoreWasm => {
            crate::wasm::emit_module_with_scalar_exports(program, exports).map(Some)
        }
        Target::Web => crate::wasm::web_package_module(program, exports).map(Some),
    };
    let declarations = RECORDER.take().unwrap_or_default();
    match emitted {
        Ok(module) => Observation {
            declarations: Recorded::new(),
            module: None,
            imports: module.map(|bytes| crate::wasm::import_names(&bytes)),
        },
        Err(refusal) => Observation {
            // A profile can replace the settled declaration error with
            // a refusal of the entire module, as for Web scalar output.
            module: (!declarations.first().is_some_and(|(_, first)| {
                first.code == refusal.code
                    && first.message == refusal.message
                    && first.span == refusal.span
                    && first.path == refusal.path
            }))
            .then_some(refusal),
            declarations,
            imports: None,
        },
    }
}

/// What a report is about, and the terms that it uses.
struct Subject<'a> {
    program: &'a Program,
    revision: &'a str,
    manifest: Option<&'a ProjectManifest>,
    /// All functions that one package offers, when a manifest names them.
    exports: &'a [String],
    linked: Option<&'a ProjectProgram>,
}

impl Subject<'_> {
    fn text(&self, text: &str) -> String {
        self.linked
            .map_or_else(|| text.to_owned(), |linked| linked.authored(text))
    }

    fn place(&self, span: Span) -> Value {
        let (file, span) = self
            .linked
            .and_then(|linked| linked.place_span(span))
            .unwrap_or_else(|| (self.program.path.clone(), span));
        json!({
            "file": file,
            "line": span.line,
            "column": span.column,
            "start": span.start,
            "end": span.end,
        })
    }
}

/// Explain whether `target` takes `program` from the function `entry`.
///
/// `revision` is the [`crate::graph::revision`] that the caller asks about;
/// another program is refused with `SPX-G527`. `manifest` adds the decision of
/// its `[targets] matrix`. `max_bytes` bounds the report.
///
/// An error means that there is no explanation: a stale revision, a program
/// that does not check, an entry that the target cannot start from, or a limit
/// that is too small. A refusal of the backend is an [`Explanation`].
pub fn explain(
    program: &Program,
    revision: &str,
    entry: &str,
    target: Target,
    manifest: Option<&ProjectManifest>,
    max_bytes: usize,
) -> Result<Explanation, Vec<Diagnostic>> {
    let current = crate::graph::revision(program);
    if current != revision {
        return Err(refuse(
            "SPX-G527",
            format!("backend explanation is for revision `{current}`, not `{revision}`"),
        ));
    }
    let subject = Subject {
        program,
        revision,
        manifest,
        exports: &[],
        linked: None,
    };
    describe(&subject, entry, target, max_bytes)
}

/// Explain whether a native or Web build takes the joined Project `linked`.
///
/// The report uses the held snapshot revision or the joined program revision.
/// A native build starts from `main`. A Web build starts from what the manifest
/// exports, and a selected export is judged with the others of its package.
/// Without `entry` the only possible one is taken. Another selection is refused
/// with `SPX-G404`.
pub fn explain_project(
    linked: &ProjectProgram,
    entry: Option<&str>,
    target: Target,
    max_bytes: usize,
) -> Result<Explanation, Vec<Diagnostic>> {
    let package = (target != Target::Native)
        .then(|| linked.web_exports())
        .flatten();
    let main = linked.program().functions.iter();
    let main = main
        .filter(|function| function.name == "main")
        .map(|function| function.stable_id.clone())
        .collect::<Vec<_>>();
    let (program, exports) = match &package {
        Some((reached, exports)) => (reached, *exports),
        None => (linked.program(), &[][..]),
    };
    let entries = if exports.is_empty() {
        main.as_slice()
    } else {
        exports
    };
    let selected = match (entry, entries) {
        (None, [only]) => Some(only.as_str()),
        (None, _) => None,
        (Some(entry), _) => entries.iter().map(String::as_str).find(|id| *id == entry),
    };
    let Some(entry) = selected else {
        return Err(vec![Diagnostic::io(
            "SPX-G404",
            "the selected entry is not one that this build starts from",
        )
        .with_help(format!("select one of: {}", entries.join(", ")))]);
    };
    let subject = Subject {
        program,
        revision: linked.report_revision(),
        manifest: Some(linked.manifest()),
        exports,
        linked: Some(linked),
    };
    describe(&subject, entry, target, max_bytes)
}

fn describe(
    subject: &Subject<'_>,
    entry: &str,
    target: Target,
    max_bytes: usize,
) -> Result<Explanation, Vec<Diagnostic>> {
    let &Subject {
        program, manifest, ..
    } = subject;
    // The emitters make the same substitution before they resolve.
    let desugared = hir::closure::desugar_owning_closures(program);
    let resolved = hir::resolve(desugared.as_ref().unwrap_or(program))?;
    let root = resolved
        .functions
        .iter()
        .find(|function| function.id.as_str() == entry)
        .ok_or_else(|| {
            refuse(
                "SPX-G404",
                format!("stable id `{entry}` is not a function that a build can start from"),
            )
        })?;
    let is_main = root.id == resolved.entrypoint;
    if target == Target::Native && !is_main {
        return Err(refuse(
            "SPX-B103",
            format!("a native build starts from `main`, not from `{entry}`"),
        ));
    }

    // As `build` does: a refused program is tried again without the forms that
    // no engine runs and the entry does not reach.
    let exports = if subject.exports.is_empty() && !is_main {
        vec![entry.to_owned()]
    } else {
        subject.exports.to_vec()
    };
    let whole = observation(program, target, &exports);
    let part = whole
        .refused()
        .then(|| crate::project::without_unreached(program, &exports))
        .flatten()
        .map(|part| observation(&part, target, &exports));
    let compiled = if part.is_some() {
        "reached_part"
    } else {
        "whole_program"
    };
    let refused = part.as_ref().unwrap_or(&whole).refused();
    let imports = part.as_ref().unwrap_or(&whole).imports.clone();
    // An admitted part keeps the refusals of what it left out.
    let shown = part.filter(Observation::refused).unwrap_or(whole);

    let index = PersistentCallIndex::build(&resolved).map_err(|error| vec![error])?;
    let mut index = Calls::new(&index);
    let closures = Closures::collect(&resolved);
    let reached = shortest_paths(&index, &root.id);
    closures.link(&resolved, &mut index, &reached);
    let paths = shortest_paths(&index, &root.id);
    let blocked = shown
        .declarations
        .iter()
        .map(|(id, _)| id.clone())
        .filter(|id| paths.contains_key(id))
        .collect::<BTreeSet<_>>();
    let detach = routes::detach(&index, &paths, &root.id, &blocked);
    let templates = resolved.function_templates.iter();
    let effects = resolved
        .functions
        .iter()
        .map(|item| (&item.id, &item.effects))
        .chain(templates.map(|item| (&item.id, &item.effects)))
        .filter(|(id, _)| paths.contains_key(*id))
        .flat_map(|(_, effects)| effects)
        .collect::<BTreeSet<_>>();
    let mut unobserved = Vec::new();
    if shown.module.is_some() {
        unobserved.push("declarations_after_module_refusal");
    }
    if !shown.declarations.is_empty() {
        unobserved.push("later_refusals_in_blocked_declarations");
        unobserved.push("module_checks_after_declarations");
    }
    let mut blockers = rows(subject, &resolved, &closures, &paths, shown);

    let build = match target {
        Target::Native => "native",
        Target::CoreWasm => "wasm",
        Target::Web => "web",
    };
    let excluded = manifest.and_then(|manifest| manifest.admit_build_target(build).err());
    let profile = manifest.and_then(ProjectManifest::profile);
    if profile.is_some() {
        unobserved.push("project_profile_emitter");
    }
    let decision = if refused || excluded.is_some() {
        Decision::Blocked
    } else if profile.is_some() {
        Decision::Incomplete
    } else {
        Decision::Admitted
    };
    let manifest = manifest.map(|_| {
        let refusal = excluded.as_ref().and_then(|errors| errors.first());
        json!({
            "admitted": excluded.is_none(),
            "code": refusal.map(|error| error.code),
            "message": refusal.map(|error| &*error.message),
            "profile": profile,
        })
    });
    let tools: &[&str] = match target {
        Target::Native => &["c_compiler", "linker"],
        Target::CoreWasm | Target::Web => &[],
    };
    let envelope = |shown: &[Value], omitted: usize, routes: &Routes| {
        json!({
            "schema": SCHEMA,
            "revision": subject.revision,
            "entry": entry,
            "target": build,
            "decision": match decision {
                Decision::Admitted => "admitted",
                Decision::Blocked => "blocked",
                Decision::Incomplete => "incomplete",
            },
            "manifest": manifest,
            "source": {
                "admitted": !refused,
                "compiled": compiled,
                "blockers": shown,
                "omitted": omitted,
                "segments": routes.segments(),
                "routes_complete": routes.complete,
                "detach": detach,
                "unobserved": unobserved,
            },
            "host": { "status": "unobserved", "effects": effects, "imports": imports },
            "external_tools": { "status": "unobserved", "required": tools },
        })
        .to_string()
    };
    let limit = max_bytes.min(MAX_REPORT_BYTES);
    let mut used = envelope(&[], blockers.len(), &Routes::default()).len();
    if used > limit {
        return Err(refuse(
            "SPX-G004",
            format!("backend explanation requires {used} output bytes but max_bytes is {limit}"),
        ));
    }
    let fitting = blockers
        .iter()
        .take_while(|blocker| {
            used = used.saturating_add(blocker.to_string().len() + 1);
            used <= limit
        })
        .count();
    let omitted = blockers.len() - fitting;
    blockers.truncate(fitting);
    let reached_count = blocked.len();
    let wanted = blocked
        .into_iter()
        .filter(|id| blockers.iter().any(|row| row["id"] == id.as_str()))
        .collect::<BTreeSet<_>>();
    // A blocker is worth more than another route to one: the routes take the
    // bytes that are left. Without segments the report has the size above.
    let mut segments = MAX_SEGMENTS;
    let report = loop {
        let mut routes = Routes::trace(&index, &root.id, &wanted, segments);
        routes.complete &= wanted.len() == reached_count;
        for row in &mut blockers {
            row["routes"] = json!(routes.ends(row["id"].as_str()));
        }
        let report = envelope(&blockers, omitted, &routes);
        if report.len() <= limit || segments == 0 {
            break report;
        }
        segments /= 2;
    };
    Ok(Explanation {
        decision,
        omitted,
        report,
    })
}

fn refuse(code: &'static str, message: String) -> Vec<Diagnostic> {
    vec![Diagnostic::io(code, message)]
}

/// The caller on a shortest path to each declaration that `root` reaches. Equal
/// lengths are decided by the order of the identities. A call of a function
/// value counts as a call of every function it can hold.
fn shortest_paths(
    index: &Calls,
    root: &DeclarationId,
) -> BTreeMap<DeclarationId, Option<DeclarationId>> {
    let mut callers = BTreeMap::from([(root.clone(), None)]);
    let mut pending = VecDeque::from([root.clone()]);
    while let Some(caller) = pending.pop_front() {
        for callee in index.calls_by_owner().get(&caller).into_iter().flatten() {
            if !callers.contains_key(callee) {
                callers.insert(callee.clone(), Some(caller.clone()));
                pending.push_back(callee.clone());
            }
        }
    }
    callers
}

/// The path from the entry to `id` in the result of [`shortest_paths`].
fn path_to<'a>(
    callers: &'a BTreeMap<DeclarationId, Option<DeclarationId>>,
    id: &DeclarationId,
) -> Option<Vec<&'a str>> {
    let mut path = Vec::new();
    let mut step = callers.get_key_value(id);
    while let Some((at, caller)) = step {
        path.push(at.as_str());
        step = caller.as_ref().and_then(|id| callers.get_key_value(id));
    }
    path.reverse();
    (!path.is_empty()).then_some(path)
}

/// Module refusals first, then reached declarations by the length of their
/// path, then the others. Only a refusal about a closure has `closure`.
fn rows(
    subject: &Subject<'_>,
    program: &ResolvedProgram,
    closures: &Closures<'_>,
    callers: &BTreeMap<DeclarationId, Option<DeclarationId>>,
    shown: Observation,
) -> Vec<Value> {
    let mut rows = Vec::new();
    for (id, refusal) in shown.declarations {
        let path = path_to(callers, &id);
        let declared = declaration(program, &id);
        let reach = match (&path, &declared) {
            (Some(_), _) => "entry",
            (None, Some(_)) => "unreached",
            (None, None) => closures.reach(&id, callers).unwrap_or("unknown"),
        };
        let rank = match reach {
            "entry" => 1,
            "unreached" => 2,
            _ => 3,
        };
        let length = path.as_ref().map_or(0, Vec::len);
        let mut row = json!({
            "scope": "declaration",
            "reach": reach,
            "id": id.as_str(),
            "name": declared.map(|(name, _)| subject.text(name)),
            "declared": declared.map(|(_, span)| subject.place(span)),
            "code": refusal.code,
            "message": subject.text(&refusal.message),
            "location": refusal.span.map(|span| subject.place(span)),
            "path": path,
            "routes": [],
        });
        if let Some(closure) = closures.describe(subject, &id, refusal.span, callers) {
            row["closure"] = closure;
        }
        rows.push(((rank, length, id.as_str().to_owned()), row));
    }
    rows.sort_by(|left, right| left.0.cmp(&right.0));
    let module = shown.module.map(|refusal| {
        json!({
            "scope": "module",
            "reach": "unknown",
            "id": null,
            "name": null,
            "declared": null,
            "code": refusal.code,
            "message": subject.text(&refusal.message),
            "location": refusal.span.map(|span| subject.place(span)),
            "path": null,
            "routes": [],
        })
    });
    module
        .into_iter()
        .chain(rows.into_iter().map(|(_, row)| row))
        .collect()
}

fn declaration<'a>(program: &'a ResolvedProgram, id: &DeclarationId) -> Option<(&'a str, Span)> {
    let functions = program.functions.iter();
    let templates = program.function_templates.iter();
    functions
        .map(|item| (&item.id, &item.name, item.span))
        .chain(templates.map(|item| (&item.id, &item.name, item.span)))
        .find(|(known, ..)| *known == id)
        .map(|(_, name, span)| (name.as_str(), span))
}
