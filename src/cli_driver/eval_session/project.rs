//! An expression session in the import environment of one Project source.
//!
//! Only the command line selects the Project and expression source. Each
//! request loads the Project again, compares it with the revision that `open`
//! bound, and holds its files until the evaluation is done. The joined
//! program is then written out as one explicit module, which takes the
//! ordinary route of a session.
//!
//! An edit replaces text of a listed source in memory and never in its file.
//! An edit or undo is kept only after the edited Project checks, every named
//! value is computed again and the files are found unchanged. `edit_eval`
//! also needs its expression to return, and keeps nothing otherwise.

use super::{
    admit_name, anonymous, check, compose, current, describe_type, evaluate, export_value,
    exported, expression, fragments, protocol, refused, rejected, replace_once, rows,
    source_budget, Binding, Prepared, Protocol, ENTRY_ID, PRINTABLE, SOURCE,
};
use semaprax::project::{with_session_inputs, ProjectSessionEntry, ProjectSessionInputs};
use serde_json::{json, Value};
use std::collections::{BTreeMap, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;

/// How many accepted bindings and edits `undo` can take back.
const UNDO: usize = 8;

const USAGE: &str =
    "--session-json with a Project requires exactly --project <semaprax.toml> --source <listed-path>";

#[derive(serde::Deserialize)]
#[serde(tag = "op", rename_all = "lowercase", deny_unknown_fields)]
pub(super) enum Request {
    Open {
        at: u64,
        /// The revision that the caller expects.
        #[serde(default)]
        project: Option<String>,
    },
    Let {
        at: u64,
        name: String,
        #[serde(rename = "type", default)]
        ty: Option<String>,
        expr: String,
    },
    Eval {
        at: u64,
        #[serde(rename = "type", default)]
        ty: Option<String>,
        expr: String,
    },
    Module {
        at: u64,
        #[serde(rename = "type", default)]
        ty: Option<String>,
        expr: String,
    },
    Type {
        at: u64,
        #[serde(rename = "type", default)]
        ty: Option<String>,
        expr: String,
    },
    Export {
        at: u64,
        #[serde(rename = "type", default)]
        ty: Option<String>,
        expr: String,
    },
    Edit {
        at: u64,
        /// A path that the manifest lists under `sources`.
        path: String,
        old: String,
        new: String,
    },
    /// `edit` and then `eval`, as one change. Neither is kept unless both
    /// succeed.
    #[serde(rename = "edit_eval")]
    EditEval {
        at: u64,
        path: String,
        old: String,
        new: String,
        #[serde(rename = "type", default)]
        ty: Option<String>,
        expr: String,
    },
    Undo {
        at: u64,
    },
}

/// What bindings and edits change and `undo` restores.
#[derive(Clone, Default)]
struct State {
    /// The whole text of each edited source, by its listed path.
    edits: BTreeMap<String, Arc<str>>,
    bindings: Vec<Binding>,
}

#[derive(Clone)]
pub(super) struct Session {
    manifest: PathBuf,
    source: String,
    version: u64,
    /// The Project revision that the edits and named values belong to. It is
    /// that of the files, without the edits.
    project: Option<String>,
    state: Arc<State>,
    /// Earlier states, the most recent last.
    history: VecDeque<Arc<State>>,
}

/// The session that the operands after `--session-json` select.
pub(super) fn select(operands: &[String]) -> Result<Session, u8> {
    let named = |flag: &str| operands.iter().any(|operand| operand == flag);
    if !named("--project") && !named("--source") {
        return Err(protocol("--session-json takes no other operand"));
    }
    let (mut manifest, mut source) = (None, None);
    for pair in operands.chunks(2) {
        let [flag, value] = pair else {
            return Err(protocol(USAGE));
        };
        let slot = match flag.as_str() {
            "--project" => &mut manifest,
            "--source" => &mut source,
            _ => return Err(protocol(USAGE)),
        };
        // A second selection would be ambiguous.
        if value.starts_with("--") || slot.replace(value.clone()).is_some() {
            return Err(protocol(USAGE));
        }
    }
    let (Some(manifest), Some(source)) = (manifest, source) else {
        return Err(protocol(USAGE));
    };
    let mut manifest = PathBuf::from(manifest);
    if manifest.is_dir() {
        manifest.push("semaprax.toml");
    }
    Ok(Session {
        manifest,
        source,
        version: 0,
        project: None,
        state: Arc::default(),
        history: VecDeque::new(),
    })
}

impl Protocol for Session {
    type Request = Request;

    fn describe(&self, reply: &mut Value) {
        reply["version"] = json!(self.version);
        reply["project"] = json!(self.project);
    }

    fn handle(&mut self, request: Request) -> Result<Value, Value> {
        let (Request::Open { at, .. }
        | Request::Let { at, .. }
        | Request::Eval { at, .. }
        | Request::Module { at, .. }
        | Request::Type { at, .. }
        | Request::Export { at, .. }
        | Request::Edit { at, .. }
        | Request::EditEval { at, .. }
        | Request::Undo { at }) = &request;
        current(*at, self.version)?;
        match request {
            Request::Open { project, .. } => self.open(project),
            Request::Let { name, ty, expr, .. } => self.define(Binding { name, ty, expr }),
            Request::Eval { ty, expr, .. } => self.answer(ty, expr, evaluate),
            Request::Module { ty, expr, .. } => {
                self.answer(ty, expr, |prepared| Ok(exported(prepared)))
            }
            Request::Type { ty, expr, .. } => self.answer(ty, expr, describe_type),
            Request::Export { ty, expr, .. } => self.answer(ty, expr, export_value),
            Request::Edit { path, old, new, .. } => self.edit(path, &old, &new, None),
            Request::EditEval {
                path,
                old,
                new,
                ty,
                expr,
                ..
            } => self.edit(path, &old, &new, Some(anonymous(ty, expr))),
            Request::Undo { .. } => self.undo(),
        }
    }
}

impl Session {
    /// Bind the session to the present Project. Every edit, named value and
    /// earlier state is dropped.
    fn open(&mut self, expected: Option<String>) -> Result<Value, Value> {
        let state = State::default();
        let (revision, warnings) = self.held(|inputs| {
            if let Some(expected) = &expected {
                unchanged(expected, inputs)?;
            }
            let prepared = self.admit(inputs, &state)?;
            Ok((inputs.revision().to_owned(), rows(&prepared.warnings)))
        })?;
        self.project = Some(revision);
        self.state = Arc::new(state);
        self.history.clear();
        self.version += 1;
        Ok(json!({"status":"ok", "source_path":self.source, "diagnostics":warnings}))
    }

    /// Answer a request that changes nothing.
    fn answer(
        &self,
        ty: Option<String>,
        expr: String,
        reply: impl FnOnce(&Prepared) -> Result<Value, Value>,
    ) -> Result<Value, Value> {
        let last = anonymous(ty, expr);
        self.bound(|inputs| {
            let inputs = edited(inputs, &self.state)?;
            reply(&self.prepare(&inputs, &self.state.bindings, &last)?)
        })
    }

    fn define(&mut self, binding: Binding) -> Result<Value, Value> {
        let answer = self.bound(|inputs| {
            admit_name(&self.state.bindings, &binding)?;
            let inputs = edited(inputs, &self.state)?;
            evaluate(&self.prepare(&inputs, &self.state.bindings, &binding)?)
        })?;
        if answer["status"] == "ok" {
            let mut next = State::clone(&self.state);
            next.bindings.push(binding);
            self.accept(next);
        }
        Ok(answer)
    }

    /// One held revision and one publication point. A requested evaluation
    /// runs only after the retained definitions have passed ordinary replay.
    fn edit(
        &mut self,
        path: String,
        old: &str,
        new: &str,
        eval: Option<Binding>,
    ) -> Result<Value, Value> {
        let (next, mut answer) = self.bound(|inputs| {
            let next = self.candidate(inputs, &path, old, new)?;
            let mut answer = self.replay(inputs, &next)?;
            if answer["status"] == "ok" {
                if let Some(last) = eval {
                    let sources = edited(inputs, &next)?;
                    answer = evaluate(&self.prepare_edit(&sources, &next.bindings, &last)?)?;
                    if answer["status"] == "ok" {
                        answer["edited"] = json!(next.edits.keys().collect::<Vec<_>>());
                    }
                }
            }
            Ok((next, answer))
        })?;
        answer["source_path"] = json!(path);
        if answer["status"] == "ok" {
            self.accept(next);
        }
        Ok(answer)
    }

    /// The present state with one replacement in the source `path`. Nothing
    /// of it is checked yet.
    fn candidate(
        &self,
        inputs: &ProjectSessionInputs<'_>,
        path: &str,
        old: &str,
        new: &str,
    ) -> Result<State, Value> {
        if old.len() > SOURCE || new.len() > SOURCE {
            return Err(refused(
                "source_limit",
                format!("`old` and `new` have at most {SOURCE} bytes each"),
            ));
        }
        let before = edited(inputs, &self.state)?;
        let text = replace_once(listed(&before, path)?, old, new)?;
        let mut next = State::clone(&self.state);
        if text == listed(inputs, path)? {
            // The source is again as its file has it.
            next.edits.remove(path);
        } else {
            next.edits.insert(path.to_owned(), text.into());
        }
        if next.edits.values().map(|text| text.len()).sum::<usize>() > SOURCE {
            return Err(refused(
                "source_limit",
                format!("the edited sources exceed {SOURCE} bytes together"),
            ));
        }
        Ok(next)
    }

    /// Go back to the state before the last accepted binding or edit. The
    /// version still increases, so no request for a former one becomes valid.
    fn undo(&mut self) -> Result<Value, Value> {
        let (previous, answer) = self.bound(|inputs| {
            let Some(previous) = self.history.back() else {
                return Err(refused(
                    "nothing_to_undo",
                    "the session keeps no earlier state",
                ));
            };
            let answer = self.replay(inputs, previous)?;
            Ok((Arc::clone(previous), answer))
        })?;
        if answer["status"] == "ok" {
            self.history.pop_back();
            self.state = previous;
            self.version += 1;
        }
        Ok(answer)
    }

    fn accept(&mut self, next: State) {
        if self.history.len() == UNDO {
            self.history.pop_front();
        }
        self.history
            .push_back(std::mem::replace(&mut self.state, Arc::new(next)));
        self.version += 1;
    }

    /// Check `state` and compute all its named values. The entry's own value
    /// says nothing about them, so the reply leaves it out.
    fn replay(&self, inputs: &ProjectSessionInputs<'_>, state: &State) -> Result<Value, Value> {
        let mut answer = evaluate(&self.admit(&edited(inputs, state)?, state)?)?;
        if let Some(fields) = answer.as_object_mut() {
            fields.remove("type");
            fields.remove("value");
        }
        answer["edited"] = json!(state.edits.keys().collect::<Vec<_>>());
        Ok(answer)
    }

    /// Check the Project by itself, and then with an entry that binds every
    /// named value of `state`. `inputs` already have its edits.
    fn admit(&self, inputs: &ProjectSessionInputs<'_>, state: &State) -> Result<Prepared, Value> {
        source_budget(listed(inputs, &self.source)?)?;
        inputs.check().map_err(|errors| rejected(&errors))?;
        let last = anonymous(None, "0".to_owned());
        self.scalar_entry(inputs, &state.bindings, &last, "i64")
    }

    /// Try the actual result entry first for a combined edit. A let is
    /// checked before its use in the tail. The tail cannot supply a type
    /// annotation to the binding. Keep the guess only when both the linked
    /// Project and the extracted program check, including the binding type.
    /// On any miss use ordinary type discovery and its diagnostics.
    fn prepare_edit(
        &self,
        inputs: &ProjectSessionInputs<'_>,
        bindings: &[Binding],
        last: &Binding,
    ) -> Result<Prepared, Value> {
        fragments(last)?;
        let guess = last.ty.as_deref().unwrap_or("i64");
        if PRINTABLE.contains(&guess) {
            if let Ok(entry) = self.scalar_entry(inputs, bindings, last, guess) {
                return Ok(entry);
            }
        }
        self.prepare(inputs, bindings, last)
    }

    fn scalar_entry(
        &self,
        inputs: &ProjectSessionInputs<'_>,
        bindings: &[Binding],
        last: &Binding,
        result: &str,
    ) -> Result<Prepared, Value> {
        let base = listed(inputs, &self.source)?;
        let source = compose(base, bindings, last, result, &last.name);
        let entry = self.link(inputs, &source)?;
        let (program, resolved, _) = check(&entry.source)?;
        let ty = entry
            .binding
            .as_deref()
            .and_then(|name| expression::binding_type(&resolved, ENTRY_ID, name))
            .filter(|ty| ty == result)
            .ok_or_else(|| refused("type_unavailable", "the value has no checked binding"))?;
        Ok(Prepared {
            ty,
            printable: true,
            warnings: entry.warnings().to_vec(),
            source: entry.source,
            program,
        })
    }

    /// Run `operation` on the Project that `open` bound, and on no other.
    fn bound<T>(
        &self,
        operation: impl FnOnce(&ProjectSessionInputs<'_>) -> Result<T, Value>,
    ) -> Result<T, Value> {
        let Some(revision) = &self.project else {
            return Err(refused("no_module", "send `open` first"));
        };
        self.held(|inputs| {
            unchanged(revision, inputs)?;
            operation(inputs)
        })
    }

    /// The files are rechecked after `operation`. A change gives the
    /// diagnostics of the loader in place of any answer.
    fn held<T>(
        &self,
        operation: impl FnOnce(&ProjectSessionInputs<'_>) -> Result<T, Value>,
    ) -> Result<T, Value> {
        with_session_inputs(&self.manifest, |inputs| Ok(operation(inputs)))
            .map_err(|errors| rejected(&errors))?
    }

    fn prepare(
        &self,
        inputs: &ProjectSessionInputs<'_>,
        bindings: &[Binding],
        last: &Binding,
    ) -> Result<Prepared, Value> {
        fragments(last)?;
        let base = listed(inputs, &self.source)?;
        // As in a standalone session, the checker names the type first.
        let source = compose(base, bindings, last, "i64", "0");
        let entry = self.link(inputs, &source)?;
        let (program, resolved, _) = check(&entry.source)?;
        let ty = entry
            .binding
            .as_deref()
            .and_then(|name| expression::binding_type(&resolved, ENTRY_ID, name))
            .ok_or_else(|| refused("type_unavailable", "the value has no checked binding"))?;
        if !PRINTABLE.contains(&ty.as_str()) {
            return Ok(Prepared {
                ty: entry.authored(&ty),
                printable: false,
                warnings: entry.warnings().to_vec(),
                source: entry.source,
                program,
            });
        }
        let source = compose(base, bindings, last, &ty, &last.name);
        let entry = self.link(inputs, &source)?;
        let (program, _, _) = check(&entry.source)?;
        Ok(Prepared {
            ty,
            printable: true,
            warnings: entry.warnings().to_vec(),
            source: entry.source,
            program,
        })
    }

    /// Check `text` as the selected source. Its diagnostics name that source.
    fn link(
        &self,
        inputs: &ProjectSessionInputs<'_>,
        text: &str,
    ) -> Result<ProjectSessionEntry, Value> {
        // Imports may require permits in the original module. The new
        // function declares no effects. After linking, check() also rejects
        // any permit in the standalone program before it can be evaluated.
        source_budget(text)?;
        let mut entry = inputs
            .link(&self.source, text, ENTRY_ID)
            .map_err(|errors| rejected(&errors))?;
        entry.source = super::inspection::file_text(&entry.source)?;
        Ok(entry)
    }
}

fn listed<'a>(inputs: &'a ProjectSessionInputs<'_>, path: &str) -> Result<&'a str, Value> {
    inputs.source(path).ok_or_else(|| {
        refused(
            "unknown_source",
            format!("semaprax.toml lists no source `{path}`"),
        )
    })
}

/// `inputs` with the edits of `state` in place of the files.
fn edited<'a>(
    inputs: &ProjectSessionInputs<'a>,
    state: &State,
) -> Result<ProjectSessionInputs<'a>, Value> {
    // Not expected: `edit` keeps listed paths only, and the bound revision
    // covers the manifest that lists them.
    inputs.with_edits(&state.edits).ok_or_else(|| {
        refused(
            "unknown_source",
            "semaprax.toml lists no such edited source",
        )
    })
}

fn unchanged(expected: &str, inputs: &ProjectSessionInputs<'_>) -> Result<(), Value> {
    if inputs.revision() == expected {
        return Ok(());
    }
    let mut refusal = refused(
        "stale_project",
        "the Project or a dependency is not the named revision; send `open` to use the present one",
    );
    refusal["current_project"] = json!(inputs.revision());
    Err(refusal)
}
