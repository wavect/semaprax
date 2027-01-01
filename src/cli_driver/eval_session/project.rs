//! An expression session in the import environment of one Project source.
//!
//! The command line names the Project and the source; no request can. Each
//! request loads the Project again, compares it with the revision that `open`
//! bound, and holds its files until the evaluation is done. The joined
//! program is then written out as one explicit module, which takes the
//! ordinary route of a session.

use super::{
    admit_name, anonymous, check, compose, current, evaluate, exported, expression, fragments,
    protocol, refused, rejected, rows, source_budget, Binding, Prepared, Protocol, ENTRY_ID,
    PRINTABLE,
};
use semaprax::project::{with_session_inputs, ProjectSessionEntry, ProjectSessionInputs};
use serde_json::{json, Value};
use std::path::PathBuf;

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
}

#[derive(Clone)]
pub(super) struct Session {
    manifest: PathBuf,
    source: String,
    version: u64,
    /// The Project revision that the named values belong to.
    project: Option<String>,
    bindings: Vec<Binding>,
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
        bindings: Vec::new(),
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
        | Request::Module { at, .. }) = &request;
        current(*at, self.version)?;
        match request {
            Request::Open { project, .. } => self.open(project),
            Request::Let { name, ty, expr, .. } => {
                let binding = Binding { name, ty, expr };
                admit_name(&self.bindings, &binding)?;
                let answer = self.bound(|inputs| evaluate(&self.prepare(inputs, &binding)?))?;
                if answer["status"] == "ok" {
                    self.bindings.push(binding);
                    self.version += 1;
                }
                Ok(answer)
            }
            Request::Eval { ty, expr, .. } => {
                let last = anonymous(ty, expr);
                self.bound(|inputs| evaluate(&self.prepare(inputs, &last)?))
            }
            Request::Module { ty, expr, .. } => {
                let last = anonymous(ty, expr);
                self.bound(|inputs| Ok(exported(&self.prepare(inputs, &last)?)))
            }
        }
    }
}

impl Session {
    /// Bind the session to the present Project and drop every named value.
    fn open(&mut self, expected: Option<String>) -> Result<Value, Value> {
        let mut candidate = self.clone();
        candidate.bindings.clear();
        let (revision, warnings) = candidate.held(|inputs| {
            if let Some(expected) = &expected {
                unchanged(expected, inputs)?;
            }
            source_budget(candidate.base(inputs)?)?;
            inputs.check().map_err(|errors| rejected(&errors))?;
            let prepared = candidate.prepare(inputs, &anonymous(None, "0".to_owned()))?;
            Ok((inputs.revision().to_owned(), rows(&prepared.warnings)))
        })?;
        candidate.project = Some(revision);
        candidate.version += 1;
        *self = candidate;
        Ok(json!({"status":"ok", "source_path":self.source, "diagnostics":warnings}))
    }

    /// Run `operation` on the Project that `open` bound, and on no other.
    fn bound(
        &self,
        operation: impl FnOnce(&ProjectSessionInputs<'_>) -> Result<Value, Value>,
    ) -> Result<Value, Value> {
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

    fn base<'a>(&self, inputs: &'a ProjectSessionInputs<'_>) -> Result<&'a str, Value> {
        inputs.source(&self.source).ok_or_else(|| {
            refused(
                "unknown_source",
                format!("semaprax.toml lists no source `{}`", self.source),
            )
        })
    }

    fn prepare(
        &self,
        inputs: &ProjectSessionInputs<'_>,
        last: &Binding,
    ) -> Result<Prepared, Value> {
        fragments(last)?;
        let base = self.base(inputs)?;
        // As in a standalone session, the checker names the type first.
        let source = compose(base, &self.bindings, last, "i64", "0");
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
        let source = compose(base, &self.bindings, last, &ty, &last.name);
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
        inputs
            .link(&self.source, text, ENTRY_ID)
            .map_err(|errors| rejected(&errors))
    }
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
