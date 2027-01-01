//! Why a backend refuses a checked program, with a call path from the entry to
//! each refused declaration. See `docs/BACKEND-BLOCKERS-V1.md`.
//!
//! The decisions are those of the ordinary emitters, which run to the end of
//! their declaration loop while this module records. Outside [`explain`] the
//! recorder is off, and an emitter stops at its first refusal. Emitted bytes
//! are dropped; nothing is written and no process starts.

use std::cell::RefCell;
use std::collections::{BTreeMap, VecDeque};

use serde_json::{json, Value};

use crate::ast::{Program, Span};
use crate::call_index::PersistentCallIndex;
use crate::diagnostic::Diagnostic;
use crate::hir::{self, DeclarationId, ResolvedFunction, ResolvedProgram};
use crate::project::ProjectManifest;

pub const SCHEMA: &str = "semaprax.backend-blockers.v1";
/// The largest report, whatever the caller asks for.
pub const MAX_REPORT_BYTES: usize = 1 << 20;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Target {
    /// C11 of [`crate::codegen::emit_c`]. Its only entry is `main`.
    Native,
    /// The module of [`crate::wasm::emit_module`], or for another entry than
    /// `main` of [`crate::wasm::emit_module_with_scalar_exports`].
    CoreWasm,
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
    /// One `semaprax.backend-blockers.v1` JSON object.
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

/// The result of emitting `function`. While recording, its refusal is kept and
/// `None` lets the emitter go on to the next declaration. A refusal without a
/// message belongs to a resource ledger and always stops.
pub(crate) fn observe<T>(
    function: &ResolvedFunction,
    emitted: Result<T, Diagnostic>,
) -> Result<Option<T>, Diagnostic> {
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

/// What one run of an emitter refused: declarations in emission order, or the
/// module as a whole before any declaration was refused.
struct Observation {
    declarations: Recorded,
    module: Option<Diagnostic>,
}

impl Observation {
    fn refused(&self) -> bool {
        self.module.is_some() || !self.declarations.is_empty()
    }
}

fn observation(program: &Program, target: Target, export: Option<&str>) -> Observation {
    RECORDER.set(Some(Recorded::new()));
    let _scope = Scope;
    let emitted = match (target, export) {
        (Target::Native, _) => crate::codegen::emit_c(program).map(drop),
        (Target::CoreWasm, None) => crate::wasm::emit_module(program).map(drop),
        (Target::CoreWasm, Some(id)) => {
            crate::wasm::emit_module_with_scalar_exports(program, &[id.to_owned()]).map(drop)
        }
    };
    let declarations = RECORDER.take().unwrap_or_default();
    Observation {
        module: emitted.err().filter(|_| declarations.is_empty()),
        declarations,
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
    let export = (!is_main).then_some(entry);
    let whole = observation(program, target, export);
    let exports = export.map(str::to_owned).into_iter().collect::<Vec<_>>();
    let part = whole
        .refused()
        .then(|| crate::project::without_unreached(program, &exports))
        .flatten()
        .map(|part| observation(&part, target, export));
    let compiled = if part.is_some() {
        "reached_part"
    } else {
        "whole_program"
    };
    let refused = part.as_ref().unwrap_or(&whole).refused();
    // An admitted part keeps the refusals of what it left out.
    let shown = part.filter(Observation::refused).unwrap_or(whole);

    let paths = shortest_paths(&resolved, &root.id)?;
    let mut unobserved = Vec::new();
    if shown.module.is_some() {
        unobserved.push("declarations_after_module_refusal");
    }
    if !shown.declarations.is_empty() {
        unobserved.push("later_refusals_in_blocked_declarations");
        unobserved.push("module_checks_after_declarations");
    }
    let blockers = rows(&resolved, &paths, shown);

    let build = match target {
        Target::Native => "native",
        Target::CoreWasm => "wasm",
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
        Target::CoreWasm => &[],
    };
    let envelope = |shown: &[Value], omitted: usize| {
        json!({
            "schema": SCHEMA,
            "revision": current,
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
                "unobserved": unobserved,
            },
            "external_tools": { "status": "unobserved", "required": tools },
        })
        .to_string()
    };
    let limit = max_bytes.min(MAX_REPORT_BYTES);
    let mut used = envelope(&[], blockers.len()).len();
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
    Ok(Explanation {
        decision,
        omitted,
        report: envelope(&blockers[..fitting], omitted),
    })
}

fn refuse(code: &'static str, message: String) -> Vec<Diagnostic> {
    vec![Diagnostic::io(code, message)]
}

/// The caller on a shortest path to each declaration that `root` reaches. Equal
/// lengths are decided by the order of the identities. A call of a function
/// value counts as a call of every function it can hold.
fn shortest_paths(
    program: &ResolvedProgram,
    root: &DeclarationId,
) -> Result<BTreeMap<DeclarationId, Option<DeclarationId>>, Vec<Diagnostic>> {
    let index = PersistentCallIndex::build(program).map_err(|error| vec![error])?;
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
    Ok(callers)
}

/// Module refusals first, then reached declarations by the length of their
/// path, then the others.
fn rows(
    program: &ResolvedProgram,
    callers: &BTreeMap<DeclarationId, Option<DeclarationId>>,
    shown: Observation,
) -> Vec<Value> {
    let mut rows = Vec::new();
    for (id, refusal) in shown.declarations {
        let mut path = Vec::new();
        let mut step = callers.contains_key(&id).then_some(&id);
        while let Some(at) = step {
            path.push(at.as_str());
            step = callers.get(at).and_then(Option::as_ref);
        }
        path.reverse();
        let declared = declaration(program, &id);
        let (rank, reach) = match (path.is_empty(), &declared) {
            (false, _) => (1, "entry"),
            (true, Some(_)) => (2, "unreached"),
            // A lifted closure body has no place in the call index.
            (true, None) => (3, "unknown"),
        };
        let row = json!({
            "scope": "declaration",
            "reach": reach,
            "id": id.as_str(),
            "name": declared.map(|(name, _)| name),
            "declared": declared.map(|(_, span)| place(span)),
            "code": refusal.code,
            "message": &*refusal.message,
            "location": refusal.span.map(place),
            "path": (!path.is_empty()).then_some(&path),
        });
        rows.push(((rank, path.len(), id.as_str().to_owned()), row));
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
            "message": &*refusal.message,
            "location": refusal.span.map(place),
            "path": null,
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

fn place(span: Span) -> Value {
    json!({
        "line": span.line,
        "column": span.column,
        "start": span.start,
        "end": span.end,
    })
}
