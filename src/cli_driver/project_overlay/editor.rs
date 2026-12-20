//! One held Project per request. Source slots, diagnostics and navigation
//! all refer to the same complete snapshot, including unsaved replacements.
use super::{
    digest, prepare, project, request, Diagnostic, Prepared, ProjectRevision, Request, LIMIT, USAGE,
};
use semaprax::audit_capsule::sha256_digest;
use serde_json::{json, Value};
use std::io::Write;
use std::path::Path;

const SCHEMA: &str = "semaprax.editor-project.v1";
const SOURCE_BYTES: usize = 256 << 10;
type Sources<'a> = Vec<(&'a str, &'a str)>;

fn bounded(mut sources: Sources<'_>) -> Option<Sources<'_>> {
    if !(1..=project::MAX_SOURCES).contains(&sources.len())
        || sources.iter().map(|(_, text)| text.len()).sum::<usize>() > SOURCE_BYTES
    {
        return None;
    }
    sources.sort_unstable_by_key(|s| s.0);
    if sources.windows(2).any(|p| p[0].0 == p[1].0) {
        return None;
    }
    Some(sources)
}

fn records(sources: &[(&str, &str)]) -> Value {
    Value::Array(sources.iter().map(|(path,text)| {
        json!({"path":path,"source":text,"sha256":sha256_digest(text.as_bytes())})
    }).collect())
}

fn verified(
    revision: &ProjectRevision,
    sources: &[(&str, &str)],
    base: &str,
    unchanged: bool,
) -> Option<Value> {
    let checked = bounded(
        revision
            .sources()
            .iter()
            .map(|s| (s.path(), s.source()))
            .collect(),
    )?;
    if checked != sources || !revision.manifest().law_sources().is_empty() {
        return None;
    }
    // A hit still requires an admissible inventory and reauthentication.
    let index = project::references::editor_index(revision)?;
    let mut report = json!({"schema":SCHEMA,"status":"verified","base_revision":base,
        "project_revision":revision.project_revision(),"graph_digest":revision.semantic_graph_digest(),
        "sources":[],"projection":null,"diagnostics":[]});
    if unchanged {
        report["status"] = json!("unchanged");
    } else {
        report["sources"] = records(sources);
        report["projection"] = index;
    }
    Some(report)
}

fn rejected(errors: &[Diagnostic], sources: &[(&str, &str)], base: &str) -> Option<Value> {
    if errors.is_empty() {
        return None;
    }
    let diagnostics = errors.iter().take(16).map(|d| {
        let doc = d.path.as_deref().and_then(|path| sources.iter().position(|s| s.0 == path));
        let span = doc.and_then(|i| d.span.filter(|s| sources[i].1.get(s.start..s.end).is_some()));
        let mut stop = d.message.len().min(512);
        while !d.message.is_char_boundary(stop) {
            stop -= 1;
        }
        let message = d.message[..stop].chars().map(|c| if c.is_control() {' '} else {c}).collect::<String>();
        json!({"doc":doc,"code":d.code,"message":message,"start":span.map(|s|s.start),"end":span.map(|s|s.end)})
    }).collect::<Vec<_>>();
    let mut report = json!({"schema":SCHEMA,"status":"rejected","base_revision":base,
        "project_revision":null,"graph_digest":null,"projection":null,"diagnostics":diagnostics});
    report["sources"] = records(sources);
    Some(report)
}

fn analyze(
    base: &ProjectRevision,
    overlay: Option<&Request>,
    previous: Option<&str>,
) -> Option<Value> {
    let disk = bounded(
        base.sources()
            .iter()
            .map(|s| (s.path(), s.source()))
            .collect(),
    )?;
    if !base.manifest().law_sources().is_empty()
        || disk.len() != base.manifest().sources().len()
        || disk
            .iter()
            .any(|(path, _)| !base.manifest().sources().iter().any(|p| p == path))
    {
        return None;
    }
    let revision = base.project_revision();
    let Some(req) = overlay else {
        return verified(base, &disk, revision, previous == Some(revision));
    };
    let Prepared {
        inputs, mut cache, ..
    } = prepare(base, req).ok()?.ok()?;
    let sources = bounded(inputs.iter().map(|s| (s.path(), s.source())).collect())?;
    match cache.build(base.manifest(), &inputs) {
        Ok(build) => verified(build.revision(), &sources, revision, false),
        Err(errors) => rejected(&errors, &sources, revision),
    }
}

pub(super) fn run(manifest: &Path, args: &[String]) -> Result<(), u8> {
    let (overlay, previous) = match args {
        [json] if json == "--json" => (None, None),
        [flag, json] if flag == "--overlay" && json == "--json" => (
            Some(request().map_err(|error| {
                eprintln!("editor project refused {error}");
                2u8
            })?),
            None,
        ),
        [flag, revision, json]
            if flag == "--if-revision" && digest(revision) && json == "--json" =>
        {
            (None, Some(revision.as_str()))
        }
        _ => {
            eprintln!("{USAGE}");
            return Err(2);
        }
    };
    let result = project::with_authenticated_project(manifest, |snapshot| {
        snapshot.check()?;
        Ok(analyze(
            &snapshot.retain_revision(),
            overlay.as_ref(),
            previous,
        ))
    });
    let Ok(Some(report)) = result else {
        eprintln!("editor project refused");
        return Err(1);
    };
    let rendered = report.to_string();
    if rendered.len() >= LIMIT {
        eprintln!("editor project refused report_too_large");
        return Err(1);
    }
    writeln!(std::io::stdout().lock(), "{rendered}").map_err(|_| 1u8)?;
    if report["status"] == "rejected" {
        Err(1)
    } else {
        Ok(())
    }
}
