//! Bounded delivery over the ordinary single-file check. Nothing is cached.
//! A cursor selects a position in a newly recomputed ordered report.
use super::{cli, graph, hir, parse, Diagnostic};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::Path;

const SCHEMA: &str = "semaprax.check-page.v1";
const MAX_BYTES: usize = 32768;

pub(crate) fn selected(args: &[String]) -> bool {
    args.get(2).is_some_and(|s| s == "--diagnostics")
}

struct Request<'a> {
    path: &'a str,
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
    let limit = number(limit)?;
    if limit > 128
        || path.is_empty()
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

fn analyze(req: &Request<'_>) -> Result<Report, &'static str> {
    let source = std::fs::read_to_string(req.path).map_err(|_| "source_unreadable")?;
    let (diagnostics, revision) = match parse(&source, Path::new(req.path)) {
        Err(error) => (vec![error], None),
        Ok(program) => {
            let diagnostics = hir::analyze(&program).diagnostics;
            let accepted = !diagnostics.iter().any(|d| d.severity.is_error());
            (diagnostics, accepted.then(|| graph::revision(&program)))
        }
    };
    let mut hash = HashWriter(Sha256::new());
    for text in [
        SCHEMA,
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
        for &(ordinal, d) in &entries {
            let code = strings.intern(d.code);
            let message = strings.intern(d.message.as_ref());
            let path = d.path.as_deref().map(|text| strings.intern(text));
            let help = d.help.as_deref().map(|text| strings.intern(text));
            let location = d.span.map(|s| [s.line, s.column, s.start, s.end]);
            rows.push(json!([
                ordinal,
                code,
                d.severity.as_str(),
                message,
                path,
                location,
                help
            ]));
            if strings.bytes > MAX_BYTES {
                break;
            }
        }
        if strings.bytes <= MAX_BYTES {
            let end = offset + rows.len();
            let next = (end < matched).then_some(end);
            let result = json!({"schema":SCHEMA,"report":report.digest,"revision":report.revision,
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
    let req = request(args).ok_or_else(|| {
        eprintln!(
            "check requires <file> --diagnostics <1..128> [--code <SPX-code>] [--after <cursor>]"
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
            let _ = writeln!(out, "{}", json!({"schema":SCHEMA,"error":reason}));
            Err(1)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn escaped_size_and_duplicates_survive_the_page_limit() {
        let req = Request {
            path: "test",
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
