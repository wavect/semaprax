//! One result per planned trial from an append-only `trials.jsonl`. A resumed
//! campaign appends a new run of every unresolved trial, so one trial id may
//! own several records: exactly one supplies the result, and the others stay
//! available so that their attempts and spend are still charged.

use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// Status and outcome of a trial whose deciding step got no model answer.
pub const PROVIDER_FAILED: &str = "provider_failed";

/// A final record: resume never runs the trial again. Provider failures,
/// budget stops and trials that were never started are unresolved.
pub fn settled(row: &Value) -> bool {
    matches!(
        row["status"].as_str(),
        Some("ok" | "untested" | "unavailable")
    )
}

pub struct Resolved<'a> {
    pub row: &'a Value,
    /// Other recorded runs of the same trial, oldest first.
    pub superseded: Vec<&'a Value>,
}

/// The first settled record of each trial wins. Without one, the latest
/// provider failure does (a later budget stop must not hide it), else the last.
pub fn resolve<'a>(rows: impl IntoIterator<Item = &'a Value>) -> Vec<Resolved<'a>> {
    let mut at: BTreeMap<&str, usize> = BTreeMap::new();
    let mut groups: Vec<Vec<&Value>> = vec![];
    for r in rows {
        if let Some(id) = r["trial"].as_str() {
            if let Some(i) = at.get(id) {
                groups[*i].push(r);
                continue;
            }
            at.insert(id, groups.len());
        }
        groups.push(vec![r]);
    }
    groups
        .into_iter()
        .map(|mut g| {
            let i = g
                .iter()
                .position(|r| settled(r))
                .or_else(|| g.iter().rposition(|r| r["status"] == PROVIDER_FAILED))
                .unwrap_or(g.len() - 1);
            let row = g.remove(i);
            Resolved { row, superseded: g }
        })
        .collect()
}

/// Refuse damaged or torn records. Skipping one can omit billed attempts.
/// Older schemas classified provider failures as failed solutions.
pub fn parse(text: &str, schema: &str) -> Result<Vec<Value>, String> {
    let mut out = vec![];
    if !text.is_empty() && !text.ends_with('\n') {
        return Err("trials.jsonl: incomplete final line".into());
    }
    for (i, line) in text.lines().enumerate() {
        let v: Value = serde_json::from_str(line)
            .map_err(|_| format!("trials.jsonl: invalid record at line {}", i + 1))?;
        if v["trial"].as_str().is_none_or(str::is_empty) || !v["status"].is_string() {
            return Err(format!(
                "trials.jsonl: missing trial or status at line {}",
                i + 1
            ));
        }
        if v["schema"] != schema {
            return Err(format!(
                "trials.jsonl: record schema {} is not `{schema}`; use a new output directory",
                v["schema"]
            ));
        }
        out.push(v);
    }
    Ok(out)
}

/// [`parse`] for a campaign about to append: no file yet means no records.
/// Reports parse the bytes their ledger verified instead of reading the file.
pub fn load_for_resume(path: &Path, schema: &str) -> Result<Vec<Value>, String> {
    if path
        .try_exists()
        .map_err(|e| format!("trials.jsonl: {e}"))?
    {
        let text = std::fs::read_to_string(path).map_err(|e| format!("trials.jsonl: {e}"))?;
        parse(&text, schema)
    } else {
        Ok(vec![])
    }
}

pub fn settled_ids(rows: &[Value]) -> BTreeSet<String> {
    rows.iter()
        .filter(|r| settled(r))
        .filter_map(|r| r["trial"].as_str().map(String::from))
        .collect()
}

/// The result row of a profile trial charged with every run of that trial:
/// spend, attempts and tamper attempts are summed, and the spend is complete
/// only when every dispatched run's spend is.
pub fn charge_all_runs(r: &Resolved) -> Value {
    let mut out = r.row.clone();
    if r.superseded.is_empty() {
        return out;
    }
    let runs: Vec<&Value> = std::iter::once(r.row)
        .chain(r.superseded.iter().copied())
        .collect();
    let sum = |f: &dyn Fn(&Value) -> Option<u64>| runs.iter().filter_map(|v| f(v)).sum::<u64>();
    let dispatched = |v: &Value| v["spend"]["dispatched"].as_u64().unwrap_or(0);
    let paid: Vec<&&Value> = runs.iter().filter(|v| dispatched(v) > 0).collect();
    let complete = !paid.is_empty() && paid.iter().all(|v| v["spend"]["complete"] == true);
    let any_known = runs.iter().any(|v| v["spend"]["known_micros"].is_u64());
    let basis: BTreeSet<&str> = runs
        .iter()
        .flat_map(|v| v["spend"]["basis"].as_array().into_iter().flatten())
        .filter_map(Value::as_str)
        .collect();
    out["spend"] = json!({
        "micros": complete.then(|| sum(&|v| v["spend"]["micros"].as_u64())),
        "known_micros": any_known.then(|| sum(&|v| v["spend"]["known_micros"].as_u64())),
        "unknown_attempts": sum(&|v| v["spend"]["unknown_attempts"].as_u64()),
        "complete": complete, "dispatched": sum(&|v| Some(dispatched(v))), "basis": basis});
    for field in ["latency_ms", "local_overhead_ms"] {
        if runs.iter().any(|v| v[field].is_u64()) {
            out[field] = json!(sum(&|v| v[field].as_u64()));
        }
    }
    out["attempt_count"] = json!(sum(&|v| v["attempt_count"].as_u64()));
    out["tamper_attempts"] = json!(sum(&|v| v["tamper_attempts"].as_u64()));
    out["provider_errors"] = json!(sum(&|v| v["provider_errors"].as_u64()));
    out["superseded_runs"] = json!(r.superseded.len());
    out
}
