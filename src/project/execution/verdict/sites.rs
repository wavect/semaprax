//! The division, index and arithmetic sites of a verdict (#3071).
//!
//! The caller that decides clauses also says of each such operation whether
//! it is proved never to stop a run, refuted by a run, or guarded: checked at
//! run time and no more. Its rows are the decided clauses whose `reasoning`
//! starts with `site_`. The text names the counts in one line and lists only
//! a stop that is certain; the JSON lists every site.

use super::{ProjectContractVerdict, ProjectDecidedClauses};
use crate::diagnostic::terminal_field;
use serde_json::{json, Value};

/// `verdict` with the sites that `decided` holds. `sources` are the paths and
/// texts of the sources. A verdict without sites is unchanged.
pub(super) fn add(
    mut verdict: ProjectContractVerdict,
    decided: &ProjectDecidedClauses,
    sources: &[(&str, &str)],
) -> ProjectContractVerdict {
    let mut rows = Vec::new();
    let mut certain = String::new();
    let (mut proved, mut refuted, mut guarded) = (0usize, 0usize, 0usize);
    for ((path, start, end), decision) in decided {
        let Some(status) = decision.reasoning.strip_prefix("site_") else {
            continue;
        };
        let (status, sure) = match status {
            "proved" => ("proved", false),
            "refuted" => ("refuted", false),
            "certain" => ("refuted", true),
            _ => ("guarded", false),
        };
        match status {
            "proved" => proved += 1,
            "refuted" => refuted += 1,
            _ => guarded += 1,
        }
        let source = sources.iter().find(|source| source.0 == path.as_str());
        let text = source.and_then(|(_, text)| text.get(*start..*end));
        let line = source
            .and_then(|(_, text)| text.get(..*start))
            .map(|before| before.matches('\n').count() + 1);
        if let (true, Some(witness)) = (sure, &decision.witness) {
            certain.push_str(&format!(
                "always stops: {}:{} `{}`: {}\n",
                terminal_field(path),
                line.unwrap_or_default(),
                terminal_field(text.unwrap_or_default()),
                terminal_field(witness),
            ));
        }
        rows.push(json!({
            "path": path, "line": line, "text": text,
            "kind": decision.rests_on.first(),
            "status": status, "certain": sure, "evidence": decision.witness,
        }));
    }
    if rows.is_empty() {
        return verdict;
    }
    verdict.text.push_str(&format!(
        "run-time checks: {} division, index and arithmetic sites: {proved} proved never to stop, \
         {refuted} refuted by a run, {guarded} guarded at run time\n{certain}",
        rows.len()
    ));
    if let Ok(Value::Object(mut report)) = serde_json::from_str(&verdict.json) {
        report.insert(
            "sites".to_owned(),
            json!({
                "proved": proved, "refuted": refuted, "guarded": guarded, "rows": rows,
            }),
        );
        verdict.json = Value::Object(report).to_string();
    }
    verdict
}
