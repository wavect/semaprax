//! One source-bound, non-executing review. The advisory CLI and the
//! original repair policy retain their original inventory and limits.
use super::{
    advice_alone, collect, copies, effects, flow, graph, hir, location, repair, report, usage,
    ExprKind, Program, Rule, Span,
};
use semaprax::audit_capsule::sha256_digest;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::Path;

pub(super) enum Mode {
    Full,
    Brief,
    Summary,
    Lines,
}

const MAX_FUNCTIONS: usize = 1024;
const MAX_FINDINGS: usize = 256;

#[derive(Eq, PartialEq, Ord, PartialOrd)]
struct Finding<'a> {
    start: usize,
    end: usize,
    code: &'static str,
    function: &'a str,
    subject: String,
    line: usize,
}

fn inventory<'a>(
    program: &'a Program,
    resolved: &hir::ResolvedProgram,
    source: &str,
) -> Result<(Vec<Value>, Vec<Finding<'a>>, usize), &'static str> {
    if program.functions.len() > MAX_FUNCTIONS {
        return Err("function_limit");
    }
    let by_id: BTreeMap<_, _> = resolved
        .functions
        .iter()
        .map(|f| (f.id.as_str(), f))
        .collect();
    let flows = flow::alone(resolved.into()).found;
    let copies = copies::collect(program);
    let advice = advice_alone(program, resolved, source);
    let mut existing = collect(program, resolved, source);
    if existing.len() > MAX_FINDINGS {
        return Err("finding_limit");
    }
    let mut functions = Vec::new();
    let mut findings = Vec::new();
    let mut incomplete = 0;
    for f in &program.functions {
        let id = f.stable_id.as_str();
        let mut add = |code: &'static str, subject: String, span: Span| {
            if findings.len() >= MAX_FINDINGS {
                return Err("finding_limit");
            }
            if span.start >= span.end || source.get(span.start..span.end).is_none() {
                return Err("invalid_location");
            }
            findings.push(Finding {
                code,
                function: id,
                subject,
                start: span.start,
                end: span.end,
                line: span.line,
            });
            Ok(())
        };
        // Associate old warnings with their enclosing authored body once.
        let keys: Vec<_> = existing
            .range(((f.body.span.start, 0), Rule::Discard)..)
            .take_while(|((loc, _), _)| loc.0 < f.body.span.end)
            .map(|(key, _)| *key)
            .collect();
        for key in keys {
            let (rule, span) = existing.remove(&key).ok_or("missing_finding")?;
            let text = source.get(span.start..span.end).ok_or("invalid_location")?;
            let subject = if rule == Rule::Discard {
                // Inert expressions can include long comments. Bound their keys.
                sha256_digest(text.as_bytes())
            } else if matches!(rule, Rule::Environment | Rule::Input) {
                let flow = flows
                    .get(&(location(span), rule.warning(span).code))
                    .ok_or("missing_finding")?;
                flow.subject()
            } else if rule == Rule::Copy {
                let copy = copies.get(&location(span)).ok_or("missing_finding")?;
                copy.name.clone()
            } else if let Some(advice) = advice.get(&key) {
                advice.subject.clone()
            } else {
                text.to_owned()
            };
            add(rule.warning(span).code, subject, span)?;
        }
        if let Some(advice) = advice.get(&(location(f.name_span), Rule::Effect)) {
            existing.remove(&(location(f.name_span), Rule::Effect));
            add("SPX-LINT019", advice.subject.clone(), f.name_span)?;
        }
        // A name in the head: a parameter, or a pattern in a clause.
        let head: Vec<_> = existing
            .range(((f.name_span.start, 0), Rule::Discard)..)
            .take_while(|((loc, _), _)| loc.0 < f.body.span.start)
            .filter(|((_, rule), _)| *rule == Rule::Name)
            .map(|(key, _)| *key)
            .collect();
        for key in head {
            let (_, span) = existing.remove(&key).ok_or("missing_finding")?;
            let advice = advice.get(&key).ok_or("missing_finding")?;
            add("SPX-LINT023", advice.subject.clone(), span)?;
        }
        let skipped = match usage::analyze(f, by_id.get(id).copied()) {
            Ok(items) => {
                for (code, subject, span) in items {
                    add(code, subject, span)?;
                }
                None
            }
            Err(reason) => Some(reason),
        };
        if !f.explicit_id || skipped.is_some() {
            incomplete += 1;
        }
        functions.push(json!({"id":id,"persistent":f.explicit_id,"skipped":skipped}));
        if f.explicit_id && f.name != "main" && f.ensures.is_empty() {
            if f.requires.is_empty() {
                add("SPX-LINT007", "contract".into(), f.name_span)?;
            } else {
                add("SPX-LINT008", "ensures".into(), f.name_span)?;
            }
        }
        for (phase, clauses) in [("requires", &f.requires), ("ensures", &f.ensures)] {
            for clause in clauses {
                if matches!(clause.kind, ExprKind::Bool(true)) {
                    add("SPX-LINT009", phase.into(), clause.span)?;
                }
                let key = (location(clause.span), Rule::Vacuous);
                if existing.remove(&key).is_some() {
                    add("SPX-LINT012", phase.into(), clause.span)?;
                }
                let key = (location(clause.span), Rule::Contract);
                if existing.remove(&key).is_some() {
                    add("SPX-LINT017", phase.into(), clause.span)?;
                }
            }
        }
    }
    // A finding in `permit` belongs to no function, and every row names one.
    existing
        .retain(|((_, end), rule), _| *rule != Rule::Effect || !effects::in_permit(source, *end));
    if !existing.is_empty() {
        return Err("unbound_finding");
    }
    findings.sort();
    Ok((functions, findings, incomplete))
}

/// Every `@audit("reason")` in front of a call, in source order. `subject` is
/// null where neither flow rule nor the fallback rule sees anything there.
pub(super) fn accepted(program: &Program, resolved: &hir::ResolvedProgram) -> Vec<Value> {
    let accepted = flow::accepted(program);
    if accepted.is_empty() {
        return Vec::new();
    }
    let flows = flow::alone(resolved.into()).found;
    let fallbacks = super::fallbacks::subjects(program, &resolved.into());
    accepted
        .iter()
        .map(|(key, call)| {
            let of_call = flows.range((*key, "")..=(*key, "~"));
            let mut subjects: Vec<_> = of_call.map(|(_, flow)| flow.subject()).collect();
            subjects.extend(fallbacks.get(key).into_iter().flatten().cloned());
            let subject = (!subjects.is_empty()).then(|| subjects.join("; "));
            json!({"function":call.function,"subject":subject,"reason":call.reason,
                "line":call.span.line,"start":call.span.start,"end":call.span.end})
        })
        .collect()
}

pub(super) fn run(path: &Path, mode: Mode) -> Result<(), u8> {
    let source = repair::snapshot(path)?;
    let json = matches!(mode, Mode::Full | Mode::Brief);
    let program = semaprax::parse(&source, path).map_err(|error| report(&[error], json))?;
    let checked = semaprax::verify::analyze(&program);
    let resolved = checked
        .resolved
        .as_ref()
        .ok_or_else(|| report(&checked.diagnostics, json))?;
    let output =
        render(&program, resolved, &source, checked.diagnostics.len(), mode).map_err(|reason| {
            eprintln!("lint review refused {reason}");
            1u8
        })?;
    if repair::snapshot(path)? != source {
        eprintln!("lint review refused stale_source");
        return Err(1);
    }
    std::io::stdout()
        .lock()
        .write_all(output.as_bytes())
        .map_err(|_| 1)
}

// Both the file CLI and the resident editor project this same checked program.
// This path is pure: only the file caller prints refusals and rechecks the path.
pub(super) fn render(
    program: &Program,
    resolved: &hir::ResolvedProgram,
    source: &str,
    warnings: usize,
    mode: Mode,
) -> Result<String, &'static str> {
    let (functions, findings, incomplete) = inventory(program, resolved, source)?;
    let accepted = accepted(program, resolved);
    let mut counts = BTreeMap::new();
    let rows: Vec<_> = findings
        .iter()
        .map(|f| {
            *counts.entry(f.code).or_insert(0usize) += 1;
            json!({
                "code": f.code, "function": f.function, "subject": f.subject,
                "start": f.start, "end": f.end, "line": f.line
            })
        })
        .collect();
    let mut full = json!({"schema":"semaprax.lint-review.v1","authority":"none",
        "source":sha256_digest(source.as_bytes()),"revision":graph::revision(program),
        "functions":functions,"complete":incomplete==0,"compiler_warnings":warnings,
        "total":rows.len(),"counts":counts,"findings":rows});
    if !accepted.is_empty() {
        full["accepted"] = json!(accepted);
    }
    let raw = format!("{full}\n");
    if raw.len() > 1 << 20 {
        return Err("report_limit");
    }
    let output = match mode {
        Mode::Full => raw,
        Mode::Summary | Mode::Lines => {
            let mut text = format!(
                "{} lint {warnings} compiler {incomplete} incomplete\n",
                rows.len()
            );
            if matches!(mode, Mode::Lines) {
                for f in &findings {
                    // Never interpolate discarded source or arbitrary expressions.
                    let label = match f.code {
                        "SPX-LINT001" => "discarded value".into(),
                        "SPX-LINT002" => format!("underscore read {}", f.subject),
                        "SPX-LINT003" => format!("unused local {}", f.subject),
                        "SPX-LINT004" => format!("unused parameter {}", f.subject),
                        "SPX-LINT005" => format!("contract only {}", f.subject),
                        "SPX-LINT006" => format!("never reassigned {}", f.subject),
                        "SPX-LINT007" => "no contracts".into(),
                        "SPX-LINT008" => "no ensures".into(),
                        "SPX-LINT009" => format!("{} true", f.subject),
                        "SPX-LINT010" => format!("environment text {}", f.subject),
                        "SPX-LINT011" => format!("repeated copy {}", f.subject),
                        "SPX-LINT012" => format!("{} holds always", f.subject),
                        "SPX-LINT013" => format!("input text {}", f.subject),
                        "SPX-LINT014" => format!("unread value {}", f.subject),
                        "SPX-LINT015" => "unreachable arm".into(),
                        "SPX-LINT016" => format!("condition always {}", f.subject),
                        "SPX-LINT017" => format!("{} says nothing", f.subject),
                        "SPX-LINT018" => format!("endless {}", f.subject),
                        "SPX-LINT019" => format!("unneeded effect {}", f.subject),
                        "SPX-LINT020" => format!("refused argument of {}", f.subject),
                        "SPX-LINT021" => match f.subject.as_str() {
                            "branches" => "equal branches".into(),
                            "condition" => "repeated condition".into(),
                            _ => "replaced value".into(),
                        },
                        "SPX-LINT023" => format!("new name {}", f.subject),
                        "SPX-LINT024" => format!("missing data: {}", f.subject),
                        _ => return Err("unknown_rule"),
                    };
                    text.push_str(&format!("{}@{} {label}\n", f.line, f.start));
                }
                for row in &accepted {
                    let subject = row["subject"].as_str().unwrap_or("nothing found");
                    // The JSON form of a reason has no control characters.
                    text.push_str(&format!(
                        "{}@{} accepted {subject} {}\n",
                        row["line"], row["start"], row["reason"]
                    ));
                }
            }
            text
        }
        Mode::Brief => {
            let brief = json!({"schema":"semaprax.lint-review-brief.v1","authority":"none","source":full["source"],
             "evidence":sha256_digest(raw.as_bytes()),"compiler_warnings":warnings,"complete":incomplete==0,
             "functions":functions.len(),"incomplete":incomplete,"total":rows.len(),"counts":counts});
            format!("{brief}\n")
        }
    };
    Ok(output)
}
