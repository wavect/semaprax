//! Read-only repair of standalone modules. Derive edits from this invocation's
//! verified source, never from a caller-supplied plan or offsets.
use super::{
    advice_alone, collect, effects, graph, hir, location, report, Advices, Diagnostic, Findings,
    Location, Rule, Span, MAX_INPUT, MAX_SHOWN,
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
fn propose(source: &str, rule: Rule, span: Span, advice: &Advices) -> Result<Edit, &'static str> {
    let text = source.get(span.start..span.end).ok_or("invalid_span")?;
    let (start, end, replacement) = match rule {
        Rule::Read => return Err("requires_rename"),
        Rule::Environment
        | Rule::Vacuous
        | Rule::Input
        | Rule::Unread
        | Rule::Arm
        | Rule::Condition
        | Rule::Contract
        | Rule::Endless
        | Rule::Argument
        | Rule::Name
        | Rule::Kept
        | Rule::Fallback
        | Rule::Repeat => return Err("requires_decision"),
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
        Rule::Effect => {
            let advice = advice.get(&(location(span), rule)).ok_or("invalid_span")?;
            effects::shorten(source, span, &advice.subject)?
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
    let checked = semaprax::verify::analyze(&program);
    let Some(resolved) = checked.resolved else {
        return Err("candidate_verification");
    };
    if !diagnostics_match(diagnostics, &checked.diagnostics, edits) {
        return Err("compiler_diagnostics_changed");
    }
    if !kept(retained, edits, &collect(&program, &resolved, candidate)) {
        return Err("lint_findings_changed");
    }
    Ok(graph::revision(&program))
}

/// The edits remove their own findings and change no other one.
fn kept(retained: &[(Rule, Span)], edits: &[Edit], findings: &Findings) -> bool {
    findings.len() == retained.len()
        && retained.iter().all(|&(rule, span)| {
            shifted(span, edits).is_some_and(|key| findings.contains_key(&(key, rule)))
        })
}

/// The edit for one finding, with the text it produces.
pub(in super::super) struct Fix {
    rule: Rule,
    span: Span,
    edits: Vec<Edit>,
    retained: Vec<(Rule, Span)>,
    pub(in super::super) text: String,
}

impl Fix {
    pub(super) fn keeps(&self, findings: &Findings) -> bool {
        kept(&self.retained, &self.edits, findings)
    }

    /// The rule and place of the finding.
    pub(in super::super) fn finding(&self) -> (&'static str, usize, usize) {
        let code = self.rule.warning(self.span).code;
        (code, self.span.start, self.span.end)
    }

    pub(in super::super) fn title(&self) -> &'static str {
        match self.rule {
            Rule::Discard => "Remove the unused expression",
            Rule::Read => "Remove the underscore from this name",
            Rule::Effect => "Remove the effects that nothing needs",
            _ => "Start this name with an underscore",
        }
    }

    /// Start, end and new text of every replacement.
    pub(in super::super) fn edits(&self) -> impl Iterator<Item = (usize, usize, &str)> + '_ {
        self.edits
            .iter()
            .map(|edit| (edit.start, edit.end, edit.replacement.as_str()))
    }
}

/// An unchecked fix for each finding in `range` that has a mechanical edit.
pub(super) fn candidates(
    source: &str,
    functions: &[&hir::ResolvedFunction],
    findings: &Findings,
    advice: &Advices,
    range: &std::ops::Range<usize>,
) -> Vec<Fix> {
    let near = |span: &Span| span.start <= range.end && range.start <= span.end;
    let found = findings.values().filter(|(_, span)| near(span));
    found
        .take(MAX_SHOWN)
        .filter_map(|&(rule, span)| {
            let edits = if rule == Rule::Read {
                rename_impl::edits(&rename_impl::candidate_spans(source, functions, span)?)
            } else {
                let edit = propose(source, rule, span, advice).ok()?;
                if rule == Rule::Effect {
                    // A caller must declare what its callee declares, so the
                    // lists of a call chain change together.
                    let lists = findings.values().filter(|(other, _)| *other == rule);
                    lists
                        .filter_map(|&(rule, span)| propose(source, rule, span, advice).ok())
                        .collect()
                } else {
                    vec![edit]
                }
            };
            let text = apply(source, &edits).ok()?;
            let solved = |other: Rule, place: Span| {
                other == rule && edits.iter().any(|e| location(e.span) == location(place))
            };
            let others = findings.values().copied();
            let retained = others.filter(|&(rule, span)| !solved(rule, span)).collect();
            Some(Fix {
                rule,
                span,
                edits,
                retained,
                text,
            })
        })
        .collect()
}

/// The checked edits for the findings in `range` of a standalone file.
pub(in super::super) fn file_fixes(
    path: &str,
    source: &str,
    range: std::ops::Range<usize>,
) -> Vec<Fix> {
    let Ok(program) = semaprax::parse(source, path) else {
        return Vec::new();
    };
    let checked = hir::analyze(&program);
    let Some(resolved) = &checked.resolved else {
        return Vec::new();
    };
    let functions: Vec<_> = resolved.functions.iter().collect();
    let findings = collect(&program, resolved, source);
    let advice = advice_alone(&program, resolved, source);
    let mut fixes = candidates(source, &functions, &findings, &advice, &range);
    let before = &checked.diagnostics;
    fixes.retain(|fix| {
        validate(
            Path::new(path),
            &fix.text,
            before,
            &fix.retained,
            &fix.edits,
        )
        .is_ok()
    });
    fixes
}

fn plan(
    path: &Path,
    source: &str,
    diagnostics: &[Diagnostic],
    findings: Findings,
    advice: &Advices,
    result: &mut Value,
) -> Result<Option<String>, &'static str> {
    if findings.len() > MAX_SHOWN {
        return Err("too_many_findings");
    }
    let first = attempt(path, source, diagnostics, &findings, advice, None, result);
    match first {
        // One list that stays, or a call that becomes pure, may refuse the
        // shorter lists. They must not hold back the other edits.
        Err(reason) if findings.values().any(|(rule, _)| *rule == Rule::Effect) => {
            let kept = Some(reason);
            attempt(path, source, diagnostics, &findings, advice, kept, result)
        }
        done => done,
    }
}

/// Check the edits together. With `kept` the effect lists stay as they are, and
/// it is the reason.
fn attempt(
    path: &Path,
    source: &str,
    diagnostics: &[Diagnostic],
    findings: &Findings,
    advice: &Advices,
    kept: Option<&'static str>,
    result: &mut Value,
) -> Result<Option<String>, &'static str> {
    let mut edits = Vec::new();
    let mut retained = Vec::new();
    let mut manual = Vec::new();
    for &(rule, span) in findings.values() {
        let mut proposal = propose(source, rule, span, advice);
        if let (Some(reason), Rule::Effect, Ok(_)) = (kept, rule, &proposal) {
            proposal = Err(reason);
        }
        match proposal {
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
            let replacement = item["replacement"].as_str().unwrap_or_default();
            let action = match item["reason"].as_str() {
                Some(reason) => reason.to_owned(),
                None if replacement == "_" => "insert _".to_owned(),
                None if !replacement.is_empty() => format!("write {replacement}"),
                None if item["code"] == "SPX-LINT019" => "delete list".to_owned(),
                None => "delete line".to_owned(),
            };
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
    let checked = semaprax::verify::analyze(&program);
    let Some(resolved) = checked.resolved else {
        return Err(report(&checked.diagnostics, json));
    };
    let findings = collect(&program, &resolved, &source);
    let advice = advice_alone(&program, &resolved, &source);
    let accepted = super::review::accepted(&program, &resolved);
    drop(resolved);
    let mut result = json!({"schema":"semaprax.lint-fix.v1", "source":digest,
        "revision":graph::revision(&program), "total":findings.len(), "edits":[], "manual":[],
        "status":"refused","candidate":null});
    if !accepted.is_empty() {
        result["accepted"] = Value::Array(accepted);
    }
    drop(program);
    let before = &checked.diagnostics;
    let candidate = plan(path, &source, before, findings, &advice, &mut result);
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
