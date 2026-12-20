//! Delta frames over one live authenticated snapshot. A pending candidate
//! cannot replace the last accepted state until after drift and output checks.
use super::{
    diagnostics, evaluate, project, refused, same, work, Buffer, Diagnostic, Paths,
    ProjectFrontendCache, ProjectFrontendSource, ProjectRevision, ProjectSnapshot, LIMIT,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::io::{self, BufRead, Read, Write};
use std::path::Path;
use std::sync::Arc;

#[path = "session/brief.rs"]
mod brief;
#[path = "session/patches.rs"]
mod patches;

const FRAMES: usize = 64;
const INPUT: usize = 8 * LIMIT;
const OUTPUT: usize = 16 * LIMIT;
const SCHEMA: &str = "semaprax.project-overlay-session-report.v1";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Delta {
    schema: String,
    base_revision: String,
    expected_revision: String,
    #[serde(default)]
    overlays: Vec<Buffer>,
    #[serde(default)]
    close: Vec<String>,
    #[serde(default)]
    patches: Vec<patches::Patch>,
}

struct State {
    cache: ProjectFrontendCache,
    revision: Arc<ProjectRevision>,
    active: Paths,
}

struct Pending {
    report: Value,
    next: Option<State>,
}

impl Pending {
    fn unchanged(report: Value) -> Self {
        Self { report, next: None }
    }
}

fn seed(snapshot: &ProjectSnapshot) -> Result<(State, Value), Vec<Diagnostic>> {
    snapshot.check()?;
    let inputs = snapshot
        .sources()
        .iter()
        .map(|s| ProjectFrontendSource::new(s.path(), s.source()))
        .collect::<Result<Vec<_>, _>>()?;
    let mut cache = ProjectFrontendCache::new_with_semantic_cache();
    let build = cache.build(snapshot.manifest(), &inputs)?;
    let revision = snapshot.retain_revision();
    if !same(&revision, build.revision()) {
        return Err(vec![Diagnostic::io(
            "SPX-G257",
            "overlay session seed differs from the authenticated Project",
        )]);
    }
    Ok((
        State {
            cache,
            revision,
            active: Paths::new(),
        },
        work(&build)?["work"].take(),
    ))
}

fn parse(line: &[u8]) -> Result<Delta, &'static str> {
    let delta: Delta = serde_json::from_slice(line).map_err(|_| "invalid_request")?;
    if delta.overlays.len() + delta.close.len() + delta.patches.len() > project::MAX_SOURCES {
        return Err("invalid_request");
    }
    let shape: Value = serde_json::from_slice(line).map_err(|_| "invalid_request")?;
    if !shape.is_object() {
        return Err("invalid_request");
    }
    match delta.schema.as_str() {
        "semaprax.project-overlay-session.v1"
            if shape.get("overlays").is_some()
                && shape.get("close").is_some()
                && shape.get("patches").is_none() => {}
        "semaprax.project-overlay-session.v2" => {}
        _ => return Err("invalid_request"),
    }
    for key in ["overlays", "patches"] {
        if let Some(rows) = shape.get(key) {
            if !rows
                .as_array()
                .is_some_and(|items| items.iter().all(Value::is_object))
            {
                return Err("invalid_request");
            }
        }
    }
    Ok(delta)
}

fn propose(
    base: &ProjectSnapshot,
    state: &State,
    line: &[u8],
    compare: bool,
) -> Result<Pending, Vec<Diagnostic>> {
    let reject = |reason: &str| Ok(Pending::unchanged(refused(reason)));
    let mut delta = match parse(line) {
        Ok(delta) => delta,
        Err(reason) => return reject(reason),
    };
    if delta.base_revision != base.project_revision() {
        return reject("stale_base");
    }
    if delta.expected_revision != state.revision.project_revision() {
        return reject("stale_revision");
    }
    if let Err(reason) = patches::expand(base, state, &mut delta) {
        return reject(reason);
    }
    let manifest = base.manifest();
    let mut edits = BTreeMap::new();
    for (path, text) in delta
        .overlays
        .iter()
        .map(|b| (&b.path, Some(b.source.as_str())))
        .chain(delta.close.iter().map(|p| (p, None)))
    {
        if !manifest.sources().contains(path) || manifest.law_sources().contains(path) {
            return reject("not_authored_source");
        }
        if edits.insert(path.as_str(), text).is_some() {
            return reject("ambiguous_edit");
        }
    }
    let mut active = state.active.clone();
    let mut changed = Paths::new();
    let mut inputs = Vec::new();
    for source in state.revision.sources() {
        let path = source.path();
        let mut text = source.source();
        if let Some(replacement) = edits.remove(path) {
            let Some(original) = base.sources().iter().find(|s| s.path() == path) else {
                return reject("missing_authored_source");
            };
            text = replacement.unwrap_or(original.source());
            if text != source.source() {
                changed.insert(path.to_owned());
            }
            if text == original.source() {
                active.remove(path);
            } else {
                active.insert(path.to_owned());
            }
        }
        inputs.push(ProjectFrontendSource::new(path, text)?);
    }
    if !edits.is_empty() {
        return reject("missing_authored_source");
    }
    let staged = state.cache.staged_build(manifest, &inputs);
    let fresh = compare.then(|| ProjectFrontendCache::new().build(manifest, &inputs));
    drop(inputs);
    let report = evaluate(
        &state.revision,
        &changed,
        staged.as_ref().map(|(_, b)| b),
        fresh,
    )?;
    if report["status"] != "verified" {
        return Ok(Pending::unchanged(report));
    }
    let (cache, build) = staged?;
    Ok(Pending {
        report,
        next: Some(State {
            cache,
            revision: build.into_revision(),
            active,
        }),
    })
}

fn response(
    mut pending: Pending,
    state: &State,
    base: &str,
    frame: usize,
    seed_work: &Value,
) -> (Value, Option<State>) {
    let accepted = pending.next.as_ref().unwrap_or(state);
    let report = &mut pending.report;
    report["schema"] = json!(SCHEMA);
    report["frame"] = json!(frame);
    report["base_revision"] = json!(base);
    report["previous_revision"] = json!(state.revision.project_revision());
    report["revision"] = json!(accepted.revision.project_revision());
    report["active"] = json!(accepted.active);
    if frame == 1 {
        report["seed_work"] = seed_work.clone();
    }
    (pending.report, pending.next)
}

fn transport(reason: &str) -> Result<(), u8> {
    eprintln!("overlay session refused {reason}");
    Err(2)
}

fn serve(
    snapshot: &mut ProjectSnapshot,
    compare: bool,
    brief: bool,
) -> Result<Result<(), u8>, Vec<Diagnostic>> {
    let (mut state, seed_work) = snapshot.with_authenticated_request(seed)?;
    let mut stdin = io::stdin().lock();
    let mut stdout = io::stdout().lock();
    let mut input = INPUT;
    let mut output = OUTPUT;
    let mut failed = false;
    let mut frame = 0;
    let mut evidence = None;
    for turn in 1..=FRAMES + 1 {
        let mut line = Vec::new();
        let Ok(n) = stdin
            .by_ref()
            .take((LIMIT.min(input) + 1) as u64)
            .read_until(b'\n', &mut line)
        else {
            return Ok(transport("input_error"));
        };
        if n == 0 {
            if turn == 1 {
                return Ok(transport("missing_frame"));
            }
            return Ok(if failed { Err(1) } else { Ok(()) });
        }
        if turn > FRAMES || n > LIMIT || n > input {
            return Ok(transport("input_limit"));
        }
        input -= n;
        if line.pop() != Some(b'\n') || line.contains(&b'\r') {
            return Ok(transport("expected_lf"));
        }
        // A readback consumes a transport turn but never advances the edit
        // frame or touches the compiler cache. Recheck authority either way.
        let (rendered, next, saved, ok) = snapshot.with_authenticated_request(|base| {
            if brief {
                if let Some((raw, ok)) = brief::readback(&line, evidence.as_ref()) {
                    return Ok((raw, None, None, ok));
                }
            }
            frame += 1;
            let pending = propose(base, &state, &line, compare)
                .unwrap_or_else(|errors| Pending::unchanged(diagnostics(&errors)));
            let (report, next) =
                response(pending, &state, base.project_revision(), frame, &seed_work);
            let accepted = next.is_some();
            if brief {
                let (raw, full) = brief::summarize(&report, frame);
                Ok((raw, next, Some(full), accepted))
            } else {
                Ok((format!("{report}\n"), next, None, accepted))
            }
        })?;
        let size = rendered.len();
        if size > LIMIT || size > output || saved.as_ref().is_some_and(|s| s.len() > LIMIT) {
            return Ok(transport("output_limit"));
        }
        output -= size;
        if stdout
            .write_all(rendered.as_bytes())
            .and_then(|_| stdout.flush())
            .is_err()
        {
            return Ok(Err(1));
        }
        if let Some(next) = next {
            state = next;
        }
        if saved.is_some() {
            evidence = saved;
        }
        failed |= !ok;
    }
    Ok(transport("input_limit"))
}

pub(super) fn run(manifest: &Path, compare: bool, brief: bool) -> Result<(), u8> {
    match project::with_authenticated_project(manifest, |snapshot| serve(snapshot, compare, brief))
    {
        Ok(result) => result,
        Err(errors) => {
            // The outer loader also performs a final recheck on exit. Never
            // expose a candidate or echo untrusted input after invalidation.
            let error = json!({"schema":SCHEMA,"status":"refused","reason":"authentication_failed",
                "code":errors.first().map(|d|d.code)});
            let _ = writeln!(io::stdout().lock(), "{error}");
            Err(1)
        }
    }
}
