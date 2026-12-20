//! Group checked diagnostics while keeping the ordinal of each representative.
use serde_json::{json, Value};
use std::collections::BTreeMap;

pub(super) fn group(check: Value, limit: usize, hash: &str) -> Option<Value> {
    let rows = check["diagnostics"].as_array()?;
    let mut groups = BTreeMap::new();
    let mut errors = 0;
    for (offset, row) in rows.iter().enumerate() {
        let severity = row["severity"].as_str()?;
        errors += usize::from(severity == "error");
        let key = (severity, row["code"].as_str()?);
        groups.entry(key).or_insert((offset, 0usize)).1 += 1;
    }
    let count = groups.len();
    let mut order: Vec<_> = groups.into_values().collect();
    order.sort_unstable_by_key(|&(offset, _)| (rows[offset]["severity"] != "error", offset));
    let mut report = json!({"status":check["status"],"total":rows.len(),
        "errors":errors,"warnings":rows.len()-errors,"group_count":count,
        "omitted_groups":0,"groups":[]});
    // Account for LF and replace the single placeholder digit with the
    // actual number of omitted groups at each prefix boundary.
    let mut used = serde_json::to_vec(&super::envelope("triage", hash, report.clone()))
        .ok()?
        .len();
    let mut prefix = Vec::new();
    for (offset, occurrences) in order {
        let item = json!({"offset":offset,"count":occurrences,"first":rows[offset]});
        used += serde_json::to_vec(&item).ok()?.len() + usize::from(!prefix.is_empty());
        if used + (count - prefix.len() - 1).to_string().len() > limit {
            break;
        }
        prefix.push(item);
    }
    if prefix.is_empty() && (count != 0 || used + 1 > limit) {
        return None;
    }
    report["omitted_groups"] = json!(count - prefix.len());
    report["groups"] = Value::Array(prefix);
    Some(report)
}
