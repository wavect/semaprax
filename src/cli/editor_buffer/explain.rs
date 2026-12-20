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

// These are diagnostic-bound observations, not edits or grammar rules. The
// lexer keeps keywords inside comments and strings out of the token stream.
fn dialect_context(source: &str, rows: &[Value]) -> BTreeMap<usize, Value> {
    use semaprax::lexer::{lex, TokenKind};
    let mut contexts = BTreeMap::new();
    if !rows
        .iter()
        .any(|row| matches!(row["code"].as_str(), Some("SPX-P104" | "SPX-P106")))
    {
        return contexts;
    }
    let Ok(tokens) = lex(source, super::LABEL) else {
        return contexts;
    };
    for row in rows {
        if !matches!(row["code"].as_str(), Some("SPX-P104" | "SPX-P106")) {
            continue;
        }
        let Some(start) = row["start"].as_u64().map(|n| n as usize) else {
            continue;
        };
        let Some(index) = tokens.iter().position(|token| token.span.start == start) else {
            continue;
        };
        let matched = match (row["code"].as_str(), index) {
            (Some("SPX-P104"), i)
                if matches!(&tokens[i].kind, TokenKind::Ident(word) if word == "data")
                    && matches!(
                        tokens.get(i + 1).map(|t| &t.kind),
                        Some(TokenKind::Ident(_))
                    )
                    && matches!(tokens.get(i + 2).map(|t| &t.kind), Some(TokenKind::Eq)) =>
            {
                Some((
                    i,
                    "sum types use `variant` declarations with named cases and stable identities",
                ))
            }
            (Some("SPX-P106"), i)
                if i >= 2
                    && row["message"] == "expected `}` after block"
                    && matches!(&tokens[i - 1].kind, TokenKind::Ident(word) if word == "switch" || word == "case")
                    && matches!(&tokens[i].kind, TokenKind::Ident(_))
                    && matches!(tokens.get(i + 1).map(|t| &t.kind), Some(TokenKind::LBrace))
                    && matches!(
                        &tokens[i - 2].kind,
                        TokenKind::LBrace | TokenKind::Eq | TokenKind::FatArrow
                    ) =>
            {
                Some((
                    i - 1,
                    "use `match value { pattern => value, }` to select among cases",
                ))
            }
            _ => None,
        };
        if let Some((i, help)) = matched {
            let span = tokens[i].span;
            contexts.insert(
                start,
                json!({"start":span.start, "end":span.end, "help":help}),
            );
        }
    }
    contexts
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
    let mut dialects = dialect_context(source, &rows[offset..]);
    let mut contexts = super::explain_context::contexts(source, &rows);
    let mut used = empty - 4;
    let mut selected = Vec::new();
    for (i, mut row) in rows.into_iter().enumerate().skip(offset) {
        let start = row["start"].as_u64()? as usize;
        let end = row["end"].as_u64()? as usize;
        row["from"] = json!(points.get(&start)?);
        row["to"] = json!(points.get(&end)?);
        row["excerpt"] = excerpt(source, start);
        if let Some(context) = contexts.remove(&(start, end)) {
            row["context"] = context;
        }
        if let Some(context) = dialects.remove(&start) {
            row["dialect"] = context;
        }
        let next = (i + 1 < total).then_some(i + 1);
        let remaining = limit.saturating_sub(
            used + usize::from(!selected.is_empty()) + serde_json::to_vec(&next).ok()?.len(),
        );
        let mut cost = serde_json::to_vec(&row).ok()?.len();
        if cost > remaining && row.get("context").is_some() {
            row.as_object_mut()?.remove("context");
            cost = serde_json::to_vec(&row).ok()?.len();
        }
        if cost > remaining {
            break;
        }
        used += cost + usize::from(!selected.is_empty());
        projection["next"] = json!(next);
        selected.push(row);
    }
    if selected.is_empty() {
        return None;
    }
    projection["diagnostics"] = Value::Array(selected);
    Some(projection)
}
