//! Closed, read-only repair suggestions. No edits leave the process before
//! the entire candidate passes the same check as the original buffer.
use semaprax::lexer::{lex, TokenKind};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

pub(super) const MAX_BUFFER: usize = 256 * 1024;
const MAX_ROUNDS: usize = 12;
const MAX_EDITS: usize = 128;

pub(super) fn digest(value: &str) -> bool {
    value.strip_prefix("sha256:").is_some_and(|hex| {
        hex.len() == 64
            && hex
                .bytes()
                .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
    })
}

struct Edit {
    start: usize,
    end: usize,
    text: String,
    code: String,
}

fn concatenation(fragment: &str) -> Option<String> {
    let tokens = lex(fragment, super::LABEL).ok()?;
    let [a, plus, b, eof] = tokens.as_slice() else {
        return None;
    };
    if !matches!(
        (&a.kind, &plus.kind, &b.kind, &eof.kind),
        (
            TokenKind::String(_),
            TokenKind::Plus,
            TokenKind::String(_),
            TokenKind::Eof
        )
    ) || a.span.start != 0
        || b.span.end != fragment.len()
        || !fragment[a.span.end..plus.span.start].trim().is_empty()
        || !fragment[plus.span.end..b.span.start].trim().is_empty()
    {
        return None;
    }
    Some(format!(
        "string_concat({}, {})",
        &fragment[..a.span.end],
        &fragment[b.span.start..]
    ))
}

fn propose(source: &str, row: &Value) -> Option<Edit> {
    let code = row["code"].as_str()?;
    let message = row["message"].as_str()?;
    let mut start = row["start"].as_u64()? as usize;
    let mut end = row["end"].as_u64()? as usize;
    let part = source.get(start..end)?;
    if part.is_empty() || part.len() > 4096 {
        return None;
    }
    let rest = &source[end..];
    let decimal = part.bytes().all(|b| b.is_ascii_digit());
    let text = match code {
        "SPX-P001" if part == "#" => {
            // Whole-line prose only. Do not mask an inline token or a declaration.
            let prefix = source[..start].rsplit('\n').next()?;
            let line = rest.split('\n').next()?;
            if !prefix.trim_matches([' ', '\t']).is_empty()
                || !line.starts_with([' ', '\t'])
                || line.trim().is_empty()
                || line.contains(['{', '}', ';', '@', '"', '='])
            {
                return None;
            }
            "//".to_owned()
        }
        "SPX-P106"
            if message == "expected `{` before function body"
                && part == "="
                && rest.trim_start_matches([' ', '\t']).starts_with('{') =>
        {
            String::new()
        }
        "SPX-P003" if decimal && rest.starts_with("i64") => {
            if rest[3..].starts_with(|c: char| c.is_alphanumeric() || c == '_') {
                return None;
            }
            start = end;
            end += 3;
            String::new()
        }
        "SPX-T232" if decimal => {
            let suffix = match message {
                "declared binding type `i32` does not accept value type `i64`" => "i32",
                "declared binding type `u8` does not accept value type `i64`" => "u8",
                "declared binding type `usize` does not accept value type `i64`" => "usize",
                _ => return None,
            };
            start = end;
            suffix.to_owned()
        }
        "SPX-T250" => concatenation(part)?,
        _ => return None,
    };
    Some(Edit {
        start,
        end,
        text,
        code: code.into(),
    })
}

// A later diagnostic refers to the current working copy. Translate an
// unchanged interval back to original bytes, refusing generated text and
// ambiguous boundaries (including a previous deletion).
fn original(mut edit: Edit, prior: &[Edit]) -> Option<Edit> {
    let (mut original, mut current) = (0, 0);
    for p in prior {
        let start = current + (p.start - original);
        if edit.end < start {
            break;
        }
        current = start + p.text.len();
        if edit.start <= current {
            return None;
        }
        original = p.end;
    }
    edit.start = original + edit.start.checked_sub(current)?;
    edit.end = original + edit.end.checked_sub(current)?;
    Some(edit)
}

fn apply(source: &str, edits: &mut [Edit]) -> Option<String> {
    edits.sort_unstable_by_key(|e| (e.start, e.end));
    let mut next = String::new();
    let mut pos = 0;
    for (i, e) in edits.iter().enumerate() {
        if i != 0 && e.start <= pos {
            return None;
        }
        next.push_str(source.get(pos..e.start)?);
        if next.len() + e.text.len() > MAX_BUFFER {
            return None;
        }
        next.push_str(&e.text);
        pos = e.end;
    }
    let tail = source.get(pos..)?;
    if next.len() + tail.len() > MAX_BUFFER {
        return None;
    }
    next.push_str(tail);
    Some(next)
}

pub(super) fn project(source: &str, hash: &str, args: &[String]) -> Result<Value, u8> {
    let preview = match args {
        [before, after] if before == hash => Some(after),
        [_] => None,
        _ => return Err(1),
    };
    let blocked = |reason: &str| {
        if preview.is_some() {
            Err(1)
        } else {
            Ok(json!({"status":"rejected","outcome":reason,"edits":[]}))
        }
    };
    let mut edits = Vec::new();
    let mut working = source.to_owned();
    for round in 0..=MAX_ROUNDS {
        let checked = super::check_projection(&working, None)?;
        let rows = checked["diagnostics"].as_array().ok_or(1u8)?;
        if checked["status"] == "valid" {
            if edits.is_empty() {
                return if preview.is_some() {
                    Err(1)
                } else {
                    Ok(
                        json!({"status":"valid","outcome":"unchanged","warnings":rows.len(),"edits":[]}),
                    )
                };
            }
            let candidate = format!(
                "sha256:{:x}",
                semaprax::digest_hex::LowerHex(Sha256::digest(working.as_bytes()))
            );
            if let Some(expected) = preview {
                if expected != &candidate {
                    return Err(1);
                }
                return Ok(
                    json!({"status":"valid","source":working,"candidate_sha256":candidate,"warnings":rows.len()}),
                );
            }
            let changes: Vec<_> = edits
                .iter()
                .map(|e: &Edit| json!([e.start, e.end, e.text, e.code]))
                .collect();
            return Ok(
                json!({"status":"rejected","outcome":"checked","candidate_sha256":candidate,
                "candidate_warnings":rows.len(),"rounds":round,"edits":changes}),
            );
        }
        if round == MAX_ROUNDS {
            return blocked("limit");
        }
        let mut batch = Vec::new();
        for row in rows.iter().filter(|r| r["severity"] == "error") {
            if edits.len() + batch.len() >= MAX_EDITS {
                return blocked("limit");
            }
            let Some(edit) = propose(&working, row).and_then(|e| original(e, &edits)) else {
                return blocked("unsupported");
            };
            batch.push(edit);
        }
        if batch.is_empty() {
            return blocked("unsupported");
        }
        edits.extend(batch);
        let Some(next) = apply(source, &mut edits) else {
            return blocked("unrepresentable");
        };
        working = next;
    }
    Err(1)
}
