//! Authenticated standalone invocation with jointly checked in-memory Project
//! sources. Request paths are selectors into the snapshot, never file inputs.
use super::cli;
use semaprax::diagnostic::Diagnostic;
use semaprax::project::{
    self, ProjectFrontendBuild, ProjectFrontendCache, ProjectFrontendSource, ProjectRevision,
    ProjectSnapshot,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read, Write};
use std::path::Path;

#[path = "project_overlay/editor.rs"]
mod editor;
#[path = "project_overlay/session.rs"]
mod session;

const LIMIT: usize = 1 << 20;
const SCHEMA: &str = "semaprax.project-overlay-report.v1";
const USAGE: &str = "expected semaprax check <semaprax.toml> (--overlay [--compare-cold] | --overlay-session [--compare-cold] [--brief] | --editor-project [--contracts] [--overlay | --if-revision <revision> | --wide [--overlay] [--if-revision <revision>] | --session [--wide]]) --json";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    schema: String,
    base_revision: String,
    overlays: Vec<Buffer>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Buffer {
    path: String,
    source: String,
}

fn digest(value: &str) -> bool {
    value.strip_prefix("sha256:").is_some_and(|s| {
        s.len() == 64
            && s.bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    })
}

fn request(wide: bool) -> Result<Request, &'static str> {
    let mut bytes = Vec::new();
    let limit = if wide { editor::WIDE_LIMIT } else { LIMIT };
    std::io::stdin()
        .lock()
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "unreadable_input")?;
    parse_request(&bytes, wide)
}

fn parse_request(bytes: &[u8], wide: bool) -> Result<Request, &'static str> {
    let (limit, schema) = if wide {
        (editor::WIDE_LIMIT, "semaprax.project-overlay.v2")
    } else {
        (LIMIT, "semaprax.project-overlay.v1")
    };
    if bytes.len() > limit {
        return Err("input_too_large");
    }
    let req: Request = serde_json::from_slice(bytes).map_err(|_| "invalid_request")?;
    if req.schema != schema
        || !digest(&req.base_revision)
        || !(1..=project::MAX_SOURCES).contains(&req.overlays.len())
    {
        return Err("invalid_request");
    }
    // Typed deserialization rejects repeated and unknown keys but also accepts
    // positional arrays for structs. The wire contract only admits objects.
    let shape: Value = serde_json::from_slice(bytes).map_err(|_| "invalid_request")?;
    if !shape["overlays"]
        .as_array()
        .is_some_and(|rows| rows.iter().all(Value::is_object))
    {
        return Err("invalid_request");
    }
    let mut seen = BTreeSet::new();
    for row in &req.overlays {
        if row.path.is_empty()
            || row.path.len() > project::MAX_PATH_BYTES
            || !seen.insert(row.path.as_str())
        {
            return Err("invalid_overlay_path");
        }
    }
    Ok(req)
}

fn refused(reason: &str) -> Value {
    json!({"schema":SCHEMA,"status":"refused","reason":reason})
}

fn diagnostics(errors: &[Diagnostic]) -> Value {
    let rows: Vec<_> = errors
        .iter()
        .take(16)
        .map(|d| {
            json!({"code":d.code,"severity":d.severity.as_str(),"path":d.path,
               "line":d.span.map(|s|s.line),"column":d.span.map(|s|s.column),
               "message":d.message.chars().take(512).collect::<String>(),
               "truncated":d.message.chars().nth(512).is_some()})
        })
        .collect();
    json!({"schema":SCHEMA,"status":"rejected","diagnostics":rows,"total":errors.len()})
}

fn same(a: &ProjectRevision, b: &ProjectRevision) -> bool {
    a.project_revision() == b.project_revision()
        && a.workspace_revision() == b.workspace_revision()
        && a.sources() == b.sources()
        && a.semantic_graph() == b.semantic_graph()
}

fn work(build: &ProjectFrontendBuild) -> Result<Value, Vec<Diagnostic>> {
    serde_json::from_str(build.to_json()).map_err(|_| {
        vec![Diagnostic::io(
            "SPX-H006",
            "invalid Project frontend work report",
        )]
    })
}

// Import edges are explanatory. Never infer cache reuse or omit a compiler
// check from the size of this cone. Law sources use a separate grammar.
type Edges = BTreeSet<(String, String)>;
type Paths = BTreeSet<String>;

// Read only the edge columns of the compiler-owned graph. Paths are
// borrowed where possible and multiple imported IDs collapse to one hop.
#[derive(Deserialize)]
struct Graph<'a> {
    #[serde(borrow)]
    edges: Vec<GraphEdge<'a>>,
}

#[derive(Deserialize)]
struct GraphEdge<'a> {
    kind: &'a str,
    #[serde(borrow)]
    caller_path: std::borrow::Cow<'a, str>,
    #[serde(borrow)]
    target_path: std::borrow::Cow<'a, str>,
}

fn edges(project: &ProjectRevision) -> Result<Edges, Vec<Diagnostic>> {
    let graph: Graph<'_> = serde_json::from_str(project.semantic_graph()).map_err(|_| {
        vec![Diagnostic::io(
            "SPX-H006",
            "invalid Project graph edge projection",
        )]
    })?;
    Ok(graph
        .edges
        .into_iter()
        .filter(|edge| matches!(edge.kind, "function_import" | "type_import"))
        .map(|edge| (edge.caller_path.into_owned(), edge.target_path.into_owned()))
        .collect())
}

fn cone(edges: &Edges, changed: &Paths) -> Value {
    let mut seen = changed.clone();
    let mut direct = Paths::new();
    let mut transitive = Paths::new();
    let mut first = true;
    loop {
        let next: Paths = edges
            .iter()
            .filter(|(consumer, provider)| seen.contains(provider) && !seen.contains(consumer))
            .map(|(consumer, _)| consumer.clone())
            .collect();
        if next.is_empty() {
            break;
        }
        seen.extend(next.iter().cloned());
        if first {
            direct = next;
        } else {
            transitive.extend(next);
        }
        first = false;
    }
    json!({"direct":direct,"transitive":transitive})
}

fn explain(
    base: &ProjectRevision,
    candidate: &ProjectRevision,
    changed: &Paths,
) -> Result<Value, Vec<Diagnostic>> {
    let before = edges(base)?;
    let after = edges(candidate)?;
    Ok(
        json!({"base":cone(&before,changed),"candidate":cone(&after,changed),
        "added":after.difference(&before).collect::<Vec<_>>(),
        "removed":before.difference(&after).collect::<Vec<_>>() }),
    )
}

struct Prepared {
    inputs: Vec<ProjectFrontendSource>,
    cache: ProjectFrontendCache,
    changed: Paths,
    seed_work: Value,
}

// Keep selector refusals separate from compiler diagnostics. The standalone
// route reports the reason, while an editor must invalidate its inventory.
fn prepare(
    base: &ProjectRevision,
    req: &Request,
) -> Result<Result<Prepared, &'static str>, Vec<Diagnostic>> {
    if base.project_revision() != req.base_revision {
        return Ok(Err("stale_base"));
    }
    let manifest = base.manifest();
    let mut replacements = BTreeMap::new();
    for row in &req.overlays {
        if !manifest.sources().contains(&row.path) || manifest.law_sources().contains(&row.path) {
            return Ok(Err("not_authored_source"));
        }
        replacements.insert(row.path.as_str(), row.source.as_str());
    }
    let mut inputs = base
        .sources()
        .iter()
        .map(|s| ProjectFrontendSource::new(s.path(), s.source()))
        .collect::<Result<Vec<_>, _>>()?;
    let mut cache = ProjectFrontendCache::new_with_semantic_cache();
    let seed = cache.build(manifest, &inputs)?;
    if !same(base, seed.revision()) {
        return Ok(Err("base_replay_mismatch"));
    }
    let seed_work = work(&seed)?["work"].take();
    drop(seed);
    let mut changed = Paths::new();
    for item in &mut inputs {
        if let Some(text) = replacements.remove(item.path()) {
            if item.source() != text {
                changed.insert(item.path().to_owned());
                *item = ProjectFrontendSource::new(item.path(), text)?;
            }
        }
    }
    if !replacements.is_empty() {
        return Ok(Err("missing_authored_source"));
    }
    Ok(Ok(Prepared {
        inputs,
        cache,
        changed,
        seed_work,
    }))
}

fn analyze(
    snapshot: &mut ProjectSnapshot,
    req: &Request,
    compare: bool,
) -> Result<Value, Vec<Diagnostic>> {
    snapshot.check()?;
    let base = snapshot.retain_revision();
    let manifest = base.manifest();
    let Prepared {
        inputs,
        mut cache,
        changed,
        seed_work,
    } = match prepare(&base, req)? {
        Ok(prepared) => prepared,
        Err(reason) => return Ok(refused(reason)),
    };
    let warm = cache.build(manifest, &inputs);
    drop(cache);
    let fresh = compare.then(|| ProjectFrontendCache::new().build(manifest, &inputs));
    drop(inputs);
    let mut out = evaluate(&base, &changed, warm.as_ref(), fresh)?;
    if out["status"] == "verified" {
        out["seed_work"] = seed_work;
    }
    Ok(out)
}

// Both transports share exact cold parity, diagnostics and the graph projection.
fn evaluate(
    base: &ProjectRevision,
    changed: &Paths,
    warm: Result<&ProjectFrontendBuild, &Vec<Diagnostic>>,
    fresh: Option<Result<ProjectFrontendBuild, Vec<Diagnostic>>>,
) -> Result<Value, Vec<Diagnostic>> {
    let cold = if let Some(fresh) = fresh {
        match (warm, &fresh) {
            (Ok(a), Ok(b)) if same(a.revision(), b.revision()) => {
                json!({"matched":true,"work":work(b)?["work"]})
            }
            (Err(a), Err(b))
                if a.iter()
                    .map(Diagnostic::json)
                    .eq(b.iter().map(Diagnostic::json)) =>
            {
                json!({"matched":true,"diagnostics":a.len()})
            }
            _ => return Ok(refused("cold_mismatch")),
        }
    } else {
        Value::Null
    };
    let build = match warm {
        Ok(build) => build,
        Err(errors) => {
            let mut out = diagnostics(errors);
            out["base_revision"] = json!(base.project_revision());
            out["changed"] = json!(changed);
            out["cold"] = cold;
            return Ok(out);
        }
    };
    let revision = build.revision();
    revision.check()?;
    let report = work(build)?;
    let dependencies = explain(base, revision, changed)?;
    Ok(
        json!({"schema":SCHEMA,"status":"verified","base_revision":base.project_revision(),
              "revision":revision.project_revision(),"graph":revision.semantic_graph_digest(),
              "changed":changed,"invalidated_sources":report["invalidated_sources"],
              "work":report["work"], "dependencies":dependencies,"cold":cold}),
    )
}

pub(super) fn selected(args: &[String]) -> bool {
    args.get(2).is_some_and(|s| {
        (s == "--preview-import" && cli::project::is_project_manifest(Path::new(&args[1])))
            || matches!(
                s.as_str(),
                "--overlay" | "--overlay-session" | "--editor-project"
            )
    })
}

pub(super) fn run(args: &[String]) -> Result<(), u8> {
    let manifest = Path::new(&args[1]);
    if args[1].starts_with('-')
        || args[1].len() > 1024
        || !cli::project::is_project_manifest(manifest)
    {
        eprintln!("{USAGE}");
        return Err(2);
    }
    if args[2] == "--preview-import" {
        let expected = match &args[3..] {
            [json] if json == "--json" => None,
            [flag, hash, json] if flag == "--if-inputs" && digest(hash) && json == "--json" => {
                Some(hash.as_str())
            }
            _ => {
                eprintln!("expected semaprax check <semaprax.toml> --preview-import [--if-inputs <sha256>] --json");
                return Err(2);
            }
        };
        return write_report(project::preview_import(manifest, expected));
    }
    if args[2] == "--editor-project" {
        return editor::run(manifest, &args[3..]);
    }
    let session = args[2] == "--overlay-session";
    let (compare, brief) = match &args[3..] {
        [json] if json == "--json" => (false, false),
        [cold, json] if cold == "--compare-cold" && json == "--json" => (true, false),
        [brief, json] if session && brief == "--brief" && json == "--json" => (false, true),
        [cold, brief, json]
            if session && cold == "--compare-cold" && brief == "--brief" && json == "--json" =>
        {
            (true, true)
        }
        _ => {
            eprintln!("{USAGE}");
            return Err(2);
        }
    };
    if session {
        return session::run(manifest, compare, brief);
    }
    let request = request(false).map_err(|error| {
        eprintln!("overlay refused {error}");
        2u8
    })?;
    // The operation is buffered until ordinary held-file reauthentication
    // completes. Neither a stale snapshot nor a failed build releases a graph.
    let output = project::with_authenticated_project(manifest, |snapshot| {
        analyze(snapshot, &request, compare)
    })
    .unwrap_or_else(|errors| diagnostics(&errors));
    write_report(output)
}

fn write_report(output: Value) -> Result<(), u8> {
    let rendered = output.to_string();
    if rendered.len() >= LIMIT {
        eprintln!("overlay refused report_too_large");
        return Err(1);
    }
    writeln!(std::io::stdout().lock(), "{rendered}").map_err(|_| 1u8)?;
    if output["status"] == "verified" {
        Ok(())
    } else {
        Err(1)
    }
}
