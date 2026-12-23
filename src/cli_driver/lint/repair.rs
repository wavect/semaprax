//! Read-only repair of standalone modules. Derive edits from this invocation's
//! verified source, never from a caller-supplied plan or offsets.
use super::{
    collect, effects, graph, hir, location, report, Diagnostic, Findings, Location, Rule, Span,
    MAX_INPUT, MAX_SHOWN,
};
use semaprax::audit_capsule::sha256_digest;
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::path::Path;

struct Edit {
    rule: Rule,
    span: Span,
    start: usize,
    end: usize,
    replacement: String,
}

impl Edit {
    fn json(&self) -> Value {
        json!({"code":self.rule.warning(self.span).code, "line":self.span.line,
               "start":self.start, "end":self.end, "replacement":self.replacement})
    }
}

// The finding span covers the value, not its semicolon. Restrict removal
// to one complete physical line with no surrounding code or comments.
fn propose(
    source: &str,
    rule: Rule,
    span: Span,
    surpluses: &effects::Surpluses,
) -> Result<Edit, &'static str> {
    let text = source.get(span.start..span.end).ok_or("invalid_span")?;
    let (start, end, replacement) = match rule {
        Rule::Read => return Err("requires_rename"),
        Rule::Environment | Rule::Vacuous => return Err("requires_decision"),
        Rule::Copy => return Err("requires_move"),
        Rule::Unused => {
            if text.is_empty()
                || text.starts_with('_')
                || text.starts_with("if") && text[2..].bytes().all(|b| b.is_ascii_digit())
            {
                return Err("reserved_name");
            }
            // Even occurrences in comments, other scopes or longer names
            // conservatively suppress a rename. Never capture an existing use.
            if source.contains(&format!("_{text}")) {
                return Err("name_collision");
            }
            (span.start, span.start, "_".to_owned())
        }
        Rule::Discard => {
            let start = source[..span.start].rfind('\n').map_or(0, |i| i + 1);
            let end = source[span.end..]
                .find('\n')
                .map_or(source.len(), |i| span.end + i + 1);
            let prefix = &source[start..span.start];
            let suffix = &source[span.end..end];
            let suffix = suffix.strip_suffix('\n').unwrap_or(suffix);
            let suffix = suffix.strip_suffix('\r').unwrap_or(suffix);
            if text.contains(['\n', '\r'])
                || text.contains("//")
                || text.contains("/*")
                || !prefix.trim_matches([' ', '\t']).is_empty()
                || suffix.trim_matches([' ', '\t']) != ";"
            {
                return Err("requires_isolated_line");
            }
            (start, end, String::new())
        }
        Rule::Effects => {
            let surplus = surpluses.get(&location(span)).ok_or("invalid_span")?;
            if text.contains("//") {
                return Err("comment_in_effects");
            }
            let replacement = surplus.replacement();
            let start = source[..span.start].rfind('\n').map_or(0, |i| i + 1);
            let end = source[span.end..]
                .find('\n')
                .map_or(source.len(), |i| span.end + i + 1);
            let alone = source[start..span.start].trim().is_empty()
                && source[span.end..end].trim().is_empty();
            if replacement.is_empty() && alone {
                (start, end, replacement)
            } else {
                (span.start, span.end, replacement)
            }
        }
    };
    Ok(Edit {
        rule,
        span,
        start,
        end,
        replacement,
    })
}

fn apply(source: &str, edits: &[Edit]) -> Result<String, &'static str> {
    let mut out = String::with_capacity(source.len());
    let mut cursor = 0;
    let mut previous = None;
    for edit in edits {
        if edit.start < cursor || previous == Some(edit.start) {
            return Err("overlapping_edits");
        }
        out.push_str(source.get(cursor..edit.start).ok_or("invalid_span")?);
        out.push_str(&edit.replacement);
        cursor = edit.end;
        previous = Some(edit.start);
    }
    out.push_str(source.get(cursor..).ok_or("invalid_span")?);
    if out.len() > MAX_INPUT as usize {
        return Err("candidate_too_large");
    }
    Ok(out)
}

fn shifted(span: Span, edits: &[Edit]) -> Option<Location> {
    let (mut start, mut end) = location(span);
    for edit in edits {
        if edit.start >= span.end {
            break;
        }
        if edit.end > span.start {
            return None;
        }
        let removed = edit.end - edit.start;
        start = start - removed + edit.replacement.len();
        end = end - removed + edit.replacement.len();
    }
    Some((start, end))
}

fn diagnostics_match(before: &[Diagnostic], after: &[Diagnostic], edits: &[Edit]) -> bool {
    before.len() == after.len()
        && before.iter().zip(after).all(|(a, b)| {
            a.code == b.code
                && a.severity == b.severity
                && a.path == b.path
                && a.message == b.message
                && a.help == b.help
                && match (a.span, b.span) {
                    (Some(old), Some(new)) => shifted(old, edits) == Some(location(new)),
                    (None, None) => true,
                    _ => false,
                }
        })
}

// A valid edit may still expose a new warning. For example, removing a
// discarded read can turn its declaration into an unused local. Compare
// identities and shifted locations of every remaining finding, not counts.
fn validate(
    path: &Path,
    candidate: &str,
    diagnostics: &[Diagnostic],
    retained: &[(Rule, Span)],
    edits: &[Edit],
) -> Result<String, &'static str> {
    let program = semaprax::parse(candidate, path).map_err(|_| "candidate_parse")?;
    let checked = hir::analyze(&program);
    let Some(resolved) = checked.resolved else {
        return Err("candidate_verification");
    };
    if !diagnostics_match(diagnostics, &checked.diagnostics, edits) {
        return Err("compiler_diagnostics_changed");
    }
    let findings = collect(candidate, &program, &resolved);
    if findings.len() != retained.len()
        || retained.iter().any(|&(rule, span)| {
            shifted(span, edits).is_none_or(|key| !findings.contains_key(&(key, rule)))
        })
    {
        return Err("lint_findings_changed");
    }
    Ok(graph::revision(&program))
}

fn plan(
    path: &Path,
    source: &str,
    diagnostics: &[Diagnostic],
    findings: Findings,
    surpluses: &effects::Surpluses,
    result: &mut Value,
) -> Result<Option<String>, &'static str> {
    if findings.len() > MAX_SHOWN {
        return Err("too_many_findings");
    }
    let mut edits = Vec::new();
    let mut retained = Vec::new();
    let mut manual = Vec::new();
    for (rule, span) in findings.into_values() {
        match propose(source, rule, span, surpluses) {
            Ok(edit) => edits.push(edit),
            Err(reason) => {
                retained.push((rule, span));
                manual.push(json!({"code":rule.warning(span).code,"line":span.line,
                                   "start":span.start,"end":span.end,"reason":reason}));
            }
        }
    }
    result["manual"] = Value::Array(manual);
    if edits.is_empty() {
        result["status"] = if retained.is_empty() {
            json!("clean")
        } else {
            json!("manual")
        };
        return Ok(None);
    }
    let candidate = apply(source, &edits)?;
    let revision = validate(path, &candidate, diagnostics, &retained, &edits)?;
    result["candidate"] = json!({"source":sha256_digest(candidate.as_bytes()),
                                 "revision":revision,"remaining":retained.len()});
    result["edits"] = Value::Array(edits.iter().map(Edit::json).collect());
    result["status"] = json!("ready");
    Ok(Some(candidate))
}

fn human(result: &Value) {
    println!(
        "lint fix {} {} ({} findings)",
        result["status"].as_str().unwrap(),
        result["source"].as_str().unwrap(),
        result["total"]
    );
    for key in ["edits", "manual"] {
        for item in result[key].as_array().unwrap() {
            let reason = item["reason"].as_str().map(str::to_owned);
            let action = reason.unwrap_or_else(|| {
                if item["replacement"] == "_" {
                    "insert _".to_owned()
                } else if item["code"] != "SPX-LINT019" {
                    "delete line".to_owned()
                } else if item["replacement"] == "" {
                    "delete list".to_owned()
                } else {
                    format!("write {}", item["replacement"].as_str().unwrap())
                }
            });
            println!(
                "{} line {} bytes {}..{} {action}",
                item["code"].as_str().unwrap(),
                item["line"],
                item["start"],
                item["end"]
            );
        }
    }
    for item in result["accepted"].as_array().into_iter().flatten() {
        println!(
            "accepted line {} bytes {}..{} {}",
            item["line"], item["start"], item["end"], item["reason"]
        );
    }
    if let Some(reason) = result["reason"].as_str() {
        println!("refused {reason}");
    }
    if let Some(hash) = result["candidate"]["source"].as_str() {
        println!("candidate {hash}");
    }
}

pub(super) fn snapshot(path: &Path) -> Result<String, u8> {
    let mut source = String::new();
    let read = std::fs::File::open(path)
        .and_then(|file| file.take(MAX_INPUT + 1).read_to_string(&mut source));
    if read.is_err() || source.len() > MAX_INPUT as usize {
        eprintln!("lint fix requires a UTF-8 module of at most 1 MiB");
        return Err(2);
    }
    Ok(source)
}

pub(super) fn run(path: &Path, json: bool, preview: Option<&str>) -> Result<(), u8> {
    if let Some(digest) = preview {
        if !digest.strip_prefix("sha256:").is_some_and(|hex| {
            hex.len() == 64
                && hex
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        }) {
            eprintln!("expected --fix-preview sha256:<64 lowercase hex digits>");
            return Err(2);
        }
    }
    let source = snapshot(path)?;
    let digest = sha256_digest(source.as_bytes());
    if preview.is_some_and(|expected| expected != digest) {
        eprintln!("lint fix refused stale_source");
        return Err(1);
    }
    let program = semaprax::parse(&source, path).map_err(|error| report(&[error], json))?;
    let checked = hir::analyze(&program);
    let Some(resolved) = checked.resolved else {
        return Err(report(&checked.diagnostics, json));
    };
    let findings = collect(&source, &program, &resolved);
    let surpluses = effects::alone(&source, &program, &resolved);
    let accepted = super::review::accepted(&program, &resolved);
    drop(resolved);
    let mut result = json!({"schema":"semaprax.lint-fix.v1", "source":digest,
        "revision":graph::revision(&program), "total":findings.len(), "edits":[], "manual":[],
        "status":"refused","candidate":null});
    if !accepted.is_empty() {
        result["accepted"] = Value::Array(accepted);
    }
    drop(program);
    let candidate = plan(
        path,
        &source,
        &checked.diagnostics,
        findings,
        &surpluses,
        &mut result,
    );
    if let Err(reason) = &candidate {
        result["reason"] = json!(reason);
    }
    if preview.is_some() {
        let Ok(Some(bytes)) = candidate else {
            eprintln!(
                "lint fix refused {}",
                result["reason"].as_str().unwrap_or("no_checked_edits")
            );
            return Err(1);
        };
        if snapshot(path)? != source {
            eprintln!("lint fix refused stale_source");
            return Err(1);
        }
        return std::io::stdout()
            .lock()
            .write_all(bytes.as_bytes())
            .map_err(|_| 1);
    }
    if json {
        println!("{result}");
    } else {
        human(&result);
    }
    if candidate.is_err() {
        Err(1)
    } else {
        Ok(())
    }
}

#[path = "repair/rename.rs"]
mod rename_impl;
pub(super) fn rename(path: &Path, preview: Option<&str>) -> Result<(), u8> {
    rename_impl::run(path, preview)
}
