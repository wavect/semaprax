//! Byte-bounded pages preserve compiler order and whole-input outcome.
use serde_json::{json, Value};
use std::collections::BTreeMap;

fn excerpt(source: &str, start: usize) -> Value {
    let mut lo = start.saturating_sub(48);
    let mut hi = (start + 80).min(source.len());
    while !source.is_char_boundary(lo) {
        lo += 1;
    }
    while !source.is_char_boundary(hi) {
        hi -= 1;
    }
    json!({"start":lo,"end":hi,"text":&source[lo..hi]})
}

// Visit each source byte at most once even for many diagnostics on one line.
fn positions(source: &str, rows: &[Value]) -> Option<BTreeMap<usize, (usize, usize)>> {
    let mut points = BTreeMap::new();
    for row in rows {
        for key in ["start", "end"] {
            points.insert(row[key].as_u64()? as usize, (0, 0));
        }
    }
    let (mut previous, mut line, mut column) = (0, 0, 0);
    for (&offset, position) in &mut points {
        for ch in source.get(previous..offset)?.chars() {
            if ch == '\n' {
                line += 1;
                column = 0;
            } else {
                column += ch.len_utf16();
            }
        }
        *position = (line, column);
        previous = offset;
    }
    Some(points)
}

pub(super) fn page(
    source: &str,
    rows: Vec<Value>,
    status: &str,
    offset: usize,
    limit: usize,
    hash: &str,
) -> Option<Value> {
    let total = rows.len();
    if offset > total || (offset == total && total != 0) {
        return None;
    }
    let errors = rows.iter().filter(|row| row["severity"] == "error").count();
    let mut projection = json!({"status":status,"errors":errors,"warnings":total-errors,
        "total":total,"offset":offset,"next":null,"diagnostics":[]});
    // Empty array and null continuation are already included in the envelope.
    let empty = serde_json::to_vec(&super::envelope("explain", hash, projection.clone()))
        .ok()?
        .len()
        + 1;
    if total == 0 {
        return (empty <= limit).then_some(projection);
    }
    let points = positions(source, &rows[offset..])?;
    let mut used = empty - 4;
    let mut selected = Vec::new();
    for (i, mut row) in rows.into_iter().enumerate().skip(offset) {
        let start = row["start"].as_u64()? as usize;
        let end = row["end"].as_u64()? as usize;
        row["from"] = json!(points.get(&start)?);
        row["to"] = json!(points.get(&end)?);
        row["excerpt"] = excerpt(source, start);
        let next = (i + 1 < total).then_some(i + 1);
        used += serde_json::to_vec(&row).ok()?.len() + usize::from(!selected.is_empty());
        if used + serde_json::to_vec(&next).ok()?.len() > limit {
            break;
        }
        projection["next"] = json!(next);
        selected.push(row);
    }
    if selected.is_empty() {
        return None;
    }
    projection["diagnostics"] = Value::Array(selected);
    Some(projection)
}
