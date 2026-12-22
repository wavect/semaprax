//! One held Project per request. Source slots, diagnostics and navigation
//! all refer to the same complete snapshot, including unsaved replacements.
use super::{
    digest, prepare, project, request, Diagnostic, Prepared, ProjectRevision, Request, LIMIT, USAGE,
};
use semaprax::audit_capsule::sha256_digest;
use serde_json::{json, Value};
use std::io::{self, Write};
use std::path::Path;

#[path = "editor/session.rs"]
mod session;

pub(super) const WIDE_LIMIT: usize = 8 << 20;
const SOURCE_BYTES: usize = 256 << 10;
type Sources<'a> = Vec<(&'a str, &'a str)>;

fn schema(wide: bool) -> &'static str {
    if wide {
        "semaprax.editor-project.v2"
    } else {
        "semaprax.editor-project.v1"
    }
}

fn bounded(mut sources: Sources<'_>, wide: bool) -> Option<Sources<'_>> {
    let total = if wide { 2 << 20 } else { SOURCE_BYTES };
    if !(1..=project::MAX_SOURCES).contains(&sources.len())
        || sources.iter().any(|(_, text)| text.len() > SOURCE_BYTES)
        || sources.iter().map(|(_, text)| text.len()).sum::<usize>() > total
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
    wide: bool,
    contracts: bool,
) -> Option<Value> {
    let checked = bounded(
        revision
            .sources()
            .iter()
            .map(|s| (s.path(), s.source()))
            .collect(),
        wide,
    )?;
    if checked != sources || !revision.manifest().law_sources().is_empty() {
        return None;
    }
    // A hit still requires an admissible inventory and reauthentication.
    let index =
        project::references::editor_index_with_contracts(revision, wide, unchanged, contracts)?;
    let mut report = json!({"schema":schema(wide),"status":"verified","base_revision":base,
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

fn rejected(
    errors: &[Diagnostic],
    sources: &[(&str, &str)],
    base: &str,
    wide: bool,
) -> Option<Value> {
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
    let mut report = json!({"schema":schema(wide),"status":"rejected","base_revision":base,
        "project_revision":null,"graph_digest":null,"projection":null,"diagnostics":diagnostics});
    report["sources"] = records(sources);
    Some(report)
}

fn analyze(
    base: &ProjectRevision,
    overlay: Option<&Request>,
    previous: Option<&str>,
    wide: bool,
    contracts: bool,
) -> Option<Value> {
    let disk = bounded(
        base.sources()
            .iter()
            .map(|s| (s.path(), s.source()))
            .collect(),
        wide,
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
        return verified(
            base,
            &disk,
            revision,
            previous == Some(revision),
            wide,
            contracts,
        );
    };
    if wide {
        if req.base_revision != revision {
            return None;
        }
        // Validate every exact selector and the combined source budget before
        // allocating frontend inputs. An identical overlay already has a held,
        // checked candidate, so no additional cache build is necessary.
        let mut candidate = disk.clone();
        for row in &req.overlays {
            let slot = candidate
                .binary_search_by_key(&row.path.as_str(), |s| s.0)
                .ok()?;
            candidate[slot].1 = row.source.as_str();
        }
        let candidate = bounded(candidate, true)?;
        if candidate == disk {
            return verified(
                base,
                &disk,
                revision,
                previous == Some(revision),
                true,
                contracts,
            );
        }
    }
    let Prepared {
        inputs, mut cache, ..
    } = prepare(base, req).ok()?.ok()?;
    let sources = bounded(
        inputs.iter().map(|s| (s.path(), s.source())).collect(),
        wide,
    )?;
    match cache.build(base.manifest(), &inputs) {
        Ok(build) => verified(
            build.revision(),
            &sources,
            revision,
            previous == Some(build.revision().project_revision()),
            wide,
            contracts,
        ),
        Err(errors) => rejected(&errors, &sources, revision, wide),
    }
}

// Refuse before a serializer write would cross the cap. A failed
// serialization cannot put a partial line on either editor transport.
struct ReportWriter {
    bytes: Vec<u8>,
    limit: usize,
}

impl Write for ReportWriter {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        if data.len() > self.limit - self.bytes.len() {
            return Err(io::Error::other("editor report exceeds byte budget"));
        }
        self.bytes.extend_from_slice(data);
        Ok(data.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn render(report: &Value, wide: bool) -> Option<Vec<u8>> {
    let mut buffer = ReportWriter {
        bytes: Vec::new(),
        limit: if wide { WIDE_LIMIT } else { LIMIT },
    };
    serde_json::to_writer(&mut buffer, report).ok()?;
    buffer.write_all(b"\n").ok()?;
    Some(buffer.bytes)
}

pub(super) fn run(manifest: &Path, args: &[String]) -> Result<(), u8> {
    let contracts = args.first().is_some_and(|flag| flag == "--contracts");
    let args = &args[usize::from(contracts)..];
    match args {
        [flag, json] if flag == "--session" && json == "--json" => {
            return session::run(manifest, false, contracts)
        }
        [flag, mode, json] if flag == "--session" && mode == "--wide" && json == "--json" => {
            return session::run(manifest, true, contracts)
        }
        _ => {}
    }
    let wide = args.first().is_some_and(|flag| flag == "--wide");
    let args = &args[usize::from(wide)..];
    let has_overlay = args.first().is_some_and(|flag| flag == "--overlay");
    let previous = match &args[usize::from(has_overlay)..] {
        [json] if json == "--json" => None,
        [flag, revision, json]
            if (wide || !has_overlay)
                && flag == "--if-revision"
                && digest(revision)
                && json == "--json" =>
        {
            Some(revision.as_str())
        }
        _ => {
            eprintln!("{USAGE}");
            return Err(2);
        }
    };
    let overlay = has_overlay
        .then(|| request(wide))
        .transpose()
        .map_err(|error| {
            eprintln!("editor project refused {error}");
            2u8
        })?;
    let result = project::with_authenticated_project(manifest, |snapshot| {
        snapshot.check()?;
        Ok(analyze(
            &snapshot.retain_revision(),
            overlay.as_ref(),
            previous,
            wide,
            contracts,
        ))
    });
    let Ok(Some(report)) = result else {
        eprintln!("editor project refused");
        return Err(1);
    };
    let Some(rendered) = render(&report, wide) else {
        eprintln!("editor project refused report_too_large");
        return Err(1);
    };
    std::io::stdout()
        .lock()
        .write_all(&rendered)
        .map_err(|_| 1u8)?;
    if report["status"] == "rejected" {
        Err(1)
    } else {
        Ok(())
    }
}
