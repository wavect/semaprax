//! Bounded delivery over the ordinary single-file check. Nothing is cached.
//! A cursor selects a position in a newly recomputed ordered report.
use super::{
    cli, graph, lint, lost_report, parse, project, publish_diagnostics, publish_line, report,
    report_workspace, Diagnostic,
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::Path;

const SCHEMA: &str = "semaprax.check-page.v1";
const RUNS: &str = "semaprax.check-runs.v1";
const MAX_OCCURRENCES: usize = 4096;
const MAX_BYTES: usize = 32768;

pub(crate) fn selected(args: &[String]) -> bool {
    args.get(2)
        .is_some_and(|s| s == "--diagnostics" || s == "--type-detail")
}

struct Request<'a> {
    path: &'a str,
    schema: &'static str,
    limit: usize,
    code: Option<&'a str>,
    after: Option<(&'a str, usize)>,
}

fn number(text: &str) -> Option<usize> {
    let value = text.parse::<usize>().ok()?;
    (value > 0 && value.to_string() == text).then_some(value)
}

fn request(args: &[String]) -> Option<Request<'_>> {
    let [_, path, _, limit, tail @ ..] = args else {
        return None;
    };
    let (schema, limit) = if limit == "runs" {
        (RUNS, MAX_OCCURRENCES)
    } else {
        (SCHEMA, number(limit).filter(|&n| n <= 128)?)
    };
    if path.is_empty()
        || path.starts_with('-')
        || Path::new(path).is_dir()
        || cli::project::is_project_manifest(Path::new(path))
    {
        return None;
    }
    let (code, tail) = match tail {
        [flag, code, rest @ ..] if flag == "--code" => {
            let suffix = code.strip_prefix("SPX-")?;
            if suffix.is_empty()
                || code.len() > 64
                || !suffix
                    .bytes()
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == b'-')
            {
                return None;
            }
            (Some(code.as_str()), rest)
        }
        _ => (None, tail),
    };
    let after = match tail {
        [] => None,
        [flag, cursor] if flag == "--after" => {
            let (digest, offset) = cursor.rsplit_once(':')?;
            if digest.len() != 64
                || !digest
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
            {
                return None;
            }
            Some((digest, number(offset)?))
        }
        _ => return None,
    };
    Some(Request {
        path,
        schema,
        limit,
        code,
        after,
    })
}

struct Report {
    diagnostics: Vec<Diagnostic>,
    revision: Option<String>,
    digest: String,
    counts: BTreeMap<&'static str, usize>,
}

struct HashWriter(Sha256);
impl std::fmt::Write for HashWriter {
    fn write_str(&mut self, text: &str) -> std::fmt::Result {
        self.0.update(text.as_bytes());
        Ok(())
    }
}

// Keep the same two ordered diagnostic groups as ordinary single-file check.
// A verified revision can still carry witnesses against a contract.
fn file_diagnostics(
    program: &semaprax::ast::Program,
    source: &str,
) -> (Vec<Diagnostic>, Option<String>) {
    let analysis = semaprax::verify::analyze(program);
    let mut diagnostics = analysis.diagnostics;
    if diagnostics.iter().any(|d| d.severity.is_error()) {
        return (diagnostics, None);
    }
    if let Some(resolved) = analysis.resolved {
        diagnostics.extend(lint::file_refutations(&program.path, source, &resolved));
    }
    (diagnostics, Some(graph::revision(program)))
}

fn analyze(req: &Request<'_>) -> Result<Report, &'static str> {
    let source = std::fs::read_to_string(req.path).map_err(|_| "source_unreadable")?;
    let (diagnostics, revision) = match parse(&source, Path::new(req.path)) {
        Err(error) => (vec![error], None),
        Ok(program) => file_diagnostics(&program, &source),
    };
    let mut hash = HashWriter(Sha256::new());
    for text in [
        req.schema,
        req.path,
        &source,
        req.code.unwrap_or(""),
        revision.as_deref().unwrap_or(""),
    ] {
        hash.0.update((text.len() as u64).to_be_bytes());
        hash.0.update(text.as_bytes());
    }
    let mut counts = BTreeMap::new();
    for d in &diagnostics {
        *counts.entry(d.code).or_insert(0) += 1;
        d.write_json(&mut hash).map_err(|_| "report_encoding")?;
        hash.0.update(b"\n");
    }
    let digest = format!("{:x}", semaprax::digest_hex::LowerHex(hash.0.finalize()));
    Ok(Report {
        diagnostics,
        revision,
        digest,
        counts,
    })
}

#[derive(Default)]
struct Strings<'a> {
    ids: BTreeMap<&'a str, usize>,
    table: Vec<&'a str>,
    bytes: usize,
}

impl<'a> Strings<'a> {
    fn intern(&mut self, text: &'a str) -> usize {
        if let Some(id) = self.ids.get(text) {
            return *id;
        }
        let id = self.table.len();
        self.table.push(text);
        self.bytes += text.len();
        self.ids.insert(text, id);
        id
    }
}

type Entry<'a> = (usize, &'a Diagnostic);

// A missing span and a stationary span are distinct. A filter may remove
// intervening codes, so matching rows alone do not imply adjacent ordinals.
#[derive(Clone, Copy, PartialEq)]
enum Step {
    NoSpan,
    Located([i128; 4]),
}

fn step((i, a): Entry<'_>, (j, b): Entry<'_>) -> Option<Step> {
    if j != i + 1
        || a.code != b.code
        || a.severity != b.severity
        || a.path != b.path
        || a.help != b.help
    {
        return None;
    }
    match (a.span, b.span) {
        (None, None) => Some(Step::NoSpan),
        (Some(a), Some(b)) => Some(Step::Located([
            b.line as i128 - a.line as i128,
            b.column as i128 - a.column as i128,
            b.start as i128 - a.start as i128,
            b.end as i128 - a.end as i128,
        ])),
        _ => None,
    }
}

// Only the first ASCII digit sequence can vary. Reject zero padding,
// overflow and any change outside those digits, even within a UTF-8 name.
#[derive(Clone, Copy)]
struct Numbered<'a> {
    prefix: &'a str,
    first: u32,
    suffix: &'a str,
}

fn numbered(text: &str) -> Option<Numbered<'_>> {
    let start = text.find(|c: char| c.is_ascii_digit())?;
    let (prefix, rest) = text.split_at(start);
    let len = rest.bytes().take_while(u8::is_ascii_digit).count();
    let (digits, suffix) = rest.split_at(len);
    if digits.len() > 1 && digits.starts_with('0') {
        return None;
    }
    Some(Numbered {
        prefix,
        first: digits.parse().ok()?,
        suffix,
    })
}

struct Run<'a> {
    count: usize,
    delta: Step,
    series: Option<Numbered<'a>>,
}

fn run_prefix<'a>(entries: &[Entry<'a>]) -> Option<Run<'a>> {
    if entries.len() < 3 {
        return None;
    }
    let delta = step(entries[0], entries[1])?;
    let message = entries[0].1.message.as_ref();
    let series = if message == entries[1].1.message {
        None
    } else {
        Some(numbered(message)?)
    };
    let mut count = 1;
    for pair in entries.windows(2) {
        if step(pair[0], pair[1]) != Some(delta) {
            break;
        }
        let next = pair[1].1.message.as_ref();
        let same = match series {
            None => next == message,
            Some(base) => numbered(next).is_some_and(|n| {
                n.prefix == base.prefix
                    && n.suffix == base.suffix
                    && base.first.checked_add(count as u32) == Some(n.first)
            }),
        };
        if !same {
            break;
        }
        count += 1;
    }
    (count >= 3).then_some(Run {
        count,
        delta,
        series,
    })
}

// Text slots are page-local, ordered by first occurrence. Rows keep their
// original ordinal even when selection skips diagnostics of other codes.
fn page(req: &Request<'_>, report: &Report) -> Result<Vec<u8>, &'static str> {
    let total = report.diagnostics.len();
    let matched = req
        .code
        .map_or(total, |code| report.counts.get(code).copied().unwrap_or(0));
    let offset = if let Some((binding, n)) = req.after {
        if binding != report.digest {
            return Err("stale_report");
        }
        if n >= matched {
            return Err("invalid_offset");
        }
        n
    } else {
        0
    };
    let mut entries = report
        .diagnostics
        .iter()
        .enumerate()
        .filter(|(_, d)| req.code.is_none_or(|code| d.code == code))
        .skip(offset)
        .take(req.limit)
        .collect::<Vec<_>>();
    loop {
        let mut strings = Strings::default();
        let mut rows = Vec::<Value>::new();
        let mut rest = entries.as_slice();
        while let Some(&(ordinal, d)) = rest.first() {
            let code = strings.intern(d.code);
            let run = if req.schema == RUNS {
                run_prefix(rest)
            } else {
                None
            };
            let message = match run.as_ref().and_then(|r| r.series) {
                Some(n) => json!([strings.intern(n.prefix), n.first, strings.intern(n.suffix)]),
                None => json!(strings.intern(d.message.as_ref())),
            };
            let path = d.path.as_deref().map(|text| strings.intern(text));
            let help = d.help.as_deref().map(|text| strings.intern(text));
            let location = d.span.map(|s| [s.line, s.column, s.start, s.end]);
            let mut fields = vec![
                json!(ordinal),
                json!(code),
                json!(d.severity.as_str()),
                message,
                json!(path),
                json!(location),
                json!(help),
            ];
            if let Some(Run { count, delta, .. }) = run {
                fields.push(json!(count));
                fields.push(match delta {
                    Step::NoSpan => Value::Null,
                    Step::Located(loc) => json!(loc),
                });
                rest = &rest[count..];
            } else {
                rest = &rest[1..];
            }
            rows.push(Value::Array(fields));
            if strings.bytes > MAX_BYTES {
                break;
            }
        }
        if strings.bytes <= MAX_BYTES {
            let end = offset + entries.len();
            let next = (end < matched).then_some(end);
            let result = json!({"schema":req.schema,"report":report.digest,"revision":report.revision,
                "total":total,"counts":report.counts,"matched":matched,"offset":offset,"next":next,
                "strings":strings.table,"rows":rows});
            let mut wire = serde_json::to_vec(&result).map_err(|_| "report_encoding")?;
            wire.push(b'\n');
            if wire.len() <= MAX_BYTES {
                return Ok(wire);
            }
        }
        if entries.len() <= 1 {
            return Err("page_too_large");
        }
        entries.truncate(entries.len() / 2);
    }
}

pub(crate) fn run(args: &[String]) -> Result<(), u8> {
    if args.get(2).is_some_and(|s| s == "--type-detail") {
        return detail_run(args);
    }
    let req = request(args).ok_or_else(|| {
        eprintln!(
            "check requires <file> --diagnostics <1..128|runs> [--code <SPX-code>] [--after <cursor>]"
        );
        2u8
    })?;
    let result = analyze(&req)
        .and_then(|report| page(&req, &report).map(|bytes| (bytes, report.revision.is_some())));
    let mut out = std::io::stdout().lock();
    match result {
        Ok((bytes, verified)) => {
            out.write_all(&bytes)
                .and_then(|_| out.flush())
                .map_err(|_| 1u8)?;
            if verified {
                Ok(())
            } else {
                Err(1)
            }
        }
        Err(reason) => {
            let _ = writeln!(out, "{}", json!({"schema":req.schema,"error":reason}));
            Err(1)
        }
    }
}

/// The check of a Project. `detail` adds the expectation chain under each type
/// mismatch.
pub(crate) fn check_project(manifest: &Path, json: bool, detail: bool) -> Result<(), u8> {
    let (loaded, refuted) = lint::with_refutations(|| {
        project::with_authenticated_project_reporting(
            manifest,
            |snapshot| {
                snapshot.check()?;
                Ok((
                    snapshot.manifest().name().to_owned(),
                    snapshot.project_revision().to_owned(),
                    cli::project_lock::check_contracts(snapshot)?,
                ))
            },
            |errors| {
                let errors = cli::manifest_hint::hint_missing_manifest(errors, manifest);
                if detail {
                    project::type_detail::explain_saved(manifest, errors)
                } else {
                    errors
                }
            },
        )
    });
    let (name, revision, mut warnings) = match loaded {
        Ok(loaded) => loaded,
        Err(failure)
            if failure
                .reported()
                .is_some_and(project::ProjectProgram::may_follow) =>
        {
            let errors = failure.into_legacy_unfunded();
            return super::project_program::check(manifest, errors, json);
        }
        Err(failure) => return Err(report_workspace(&failure, json)),
    };
    warnings.extend(refuted.map_err(|errors| report(&errors, json))?);
    publish_diagnostics(&warnings, json).map_err(lost_report)?;
    if json {
        publish_line(format_args!(
            "{{\"status\":\"verified\",\"name\":{},\"revision\":{}}}",
            semaprax::diagnostic::quote_json(&name),
            semaprax::diagnostic::quote_json(&revision)
        ))
        .map_err(lost_report)?;
    } else {
        publish_line(format_args!("verified project {name} ({revision})")).map_err(lost_report)?;
    }
    Ok(())
}

/// `check <file|project> --type-detail [--json]`: the ordinary check, with
/// the expectation chain under each type mismatch. The mode is opt-in and changes no other output; `docs/TYPE-DETAIL-V1.md` owns the contract.
fn detail_run(args: &[String]) -> Result<(), u8> {
    let request = match args {
        [_, path, _] => Some((path, false)),
        [_, path, _, flag] if flag == "--json" => Some((path, true)),
        _ => None,
    }
    .filter(|(path, _)| !path.is_empty() && !path.starts_with('-'));
    let Some((path, json)) = request else {
        eprintln!("check requires <file|project> --type-detail [--json]");
        return Err(2);
    };
    let input = cli::project::parse_check_options(std::slice::from_ref(path))?.input;
    let path = &match input {
        cli::project::CheckInput::Source(path) => path,
        cli::project::CheckInput::Project(manifest) => return check_project(&manifest, json, true),
    };
    let (program, source) = super::load_checked(path, json)?;
    let (mut diagnostics, revision) = file_diagnostics(&program, &source);
    semaprax::typed_holes::explain_types(&program, &mut diagnostics);
    publish_diagnostics(&diagnostics, json).map_err(lost_report)?;
    let Some(revision) = revision else {
        return Err(1);
    };
    let name = path.display().to_string();
    if json {
        publish_line(format_args!(
            "{{\"status\":\"verified\",\"path\":{},\"revision\":{}}}",
            semaprax::diagnostic::quote_json(&name),
            semaprax::diagnostic::quote_json(&revision)
        ))
        .map_err(lost_report)?;
    } else {
        publish_line(format_args!(
            "verified {} ({revision})",
            semaprax::diagnostic::terminal_field(&name)
        ))
        .map_err(lost_report)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn escaped_size_and_duplicates_survive_the_page_limit() {
        let req = Request {
            path: "test",
            schema: SCHEMA,
            limit: 128,
            code: None,
            after: None,
        };
        let make = |text: &str| Diagnostic::io("SPX-I001", text);
        let mut report = Report {
            diagnostics: vec![make("repeat"), make("repeat"), make(&"\0".repeat(6000))],
            revision: None,
            digest: "a".repeat(64),
            counts: BTreeMap::from([("SPX-I001", 3)]),
        };
        let bytes = page(&req, &report).unwrap();
        assert!(bytes.len() <= MAX_BYTES);
        let value: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(value["next"], 1);
        let last = Request {
            after: Some((&report.digest, 2)),
            ..req
        };
        assert_eq!(page(&last, &report).unwrap_err(), "page_too_large");
        report.diagnostics[2] = make("repeat");
        let all: Value = serde_json::from_slice(&page(&req, &report).unwrap()).unwrap();
        assert_eq!(all["strings"], json!(["SPX-I001", "repeat"]));
        assert_eq!(all["rows"].as_array().unwrap().len(), 3);
        assert_eq!(all["rows"][2][0], 2);
    }
}
