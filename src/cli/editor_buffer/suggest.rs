//! Closed, read-only repair suggestions. No edits leave the process before
//! the entire candidate passes the same check as the original buffer.
use semaprax::lexer::{lex, lex_with_comments, TokenKind};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

pub(super) mod markers;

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

fn comment_marker(source: &str, start: usize, end: usize) -> Option<Edit> {
    if source.get(start..end)? != "#" {
        return None;
    }
    let prefix = source[..start].rsplit('\n').next()?;
    let line = source[end..].split('\n').next()?;
    if !prefix.trim_matches([' ', '\t']).is_empty()
        || !line.starts_with([' ', '\t'])
        || line.trim().is_empty()
        || line.contains(['{', '}', ';', '@', '"', '='])
    {
        return None;
    }
    Some(Edit {
        start,
        end,
        text: "//".to_owned(),
        code: "SPX-P001".into(),
    })
}

fn propose(source: &str, row: &semaprax::diagnostic::Diagnostic) -> Option<Edit> {
    let code = row.code;
    let message = row.message.as_ref();
    let span = row.span?;
    let mut start = span.start;
    let mut end = span.end;
    let part = source.get(start..end)?;
    if part.is_empty() || part.len() > 4096 {
        return None;
    }
    let rest = &source[end..];
    let decimal = part.bytes().all(|b| b.is_ascii_digit());
    let text = match code {
        "SPX-P001" => return comment_marker(source, start, end),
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
        "SPX-T215" if decimal => {
            let (description, payload) = if let Some(text) = message.strip_prefix("field `") {
                (text, false)
            } else {
                (message.strip_prefix("payload `")?, true)
            };
            let (field, mismatch) = description.split_once("` expects ")?;
            let (owner, name) = field.split_once('.')?;
            let identifier = |s: &str| {
                !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
            };
            let valid_owner = if payload {
                let (ty, case) = owner.split_once("::")?;
                identifier(ty) && identifier(case)
            } else {
                identifier(owner)
            };
            if !valid_owner || !identifier(name) {
                return None;
            }
            let suffix = match mismatch {
                "i32, received i64" => "i32",
                "u8, received i64" => "u8",
                "usize, received i64" => "usize",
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

// Speculatively replace only shapes already admitted by the diagnostic rule.
// The lexer must confirm that each replacement is an actual own-line comment;
// otherwise fall back to the original single diagnosed edit.
fn comment_batch(source: &str, first: &Edit, limit: usize) -> Result<Vec<Edit>, &'static str> {
    let mut candidates = Vec::new();
    let mut offset = 0;
    for line in source.split_inclusive('\n') {
        let prefix = line.len() - line.trim_start_matches([' ', '\t']).len();
        let start = offset + prefix;
        if line.as_bytes().get(prefix) == Some(&b'#') {
            if let Some(edit) = comment_marker(source, start, start + 1) {
                candidates.push(edit);
                if candidates.len() > limit {
                    return Err("limit");
                }
            }
        }
        offset += line.len();
    }
    if !candidates.iter().any(|e| e.start == first.start) {
        return Err("unsupported");
    }
    let mut replaced = String::with_capacity(source.len() + candidates.len());
    let mut cursor = 0;
    for edit in &candidates {
        replaced.push_str(&source[cursor..edit.start]);
        replaced.push_str(&edit.text);
        cursor = edit.end;
    }
    replaced.push_str(&source[cursor..]);
    let (_, comments) = lex_with_comments(&replaced, super::LABEL).map_err(|_| "unsupported")?;
    let mut shift = 0;
    let mut comments = comments.items.iter().peekable();
    for edit in &candidates {
        let at = edit.start + shift;
        while comments.peek().is_some_and(|comment| comment.offset < at) {
            comments.next();
        }
        if !comments
            .next()
            .is_some_and(|comment| comment.offset == at && comment.own_line)
        {
            return Err("unsupported");
        }
        shift += edit.text.len() - (edit.end - edit.start);
    }
    Ok(candidates)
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
        let rows = super::checked_diagnostics(&working, false)?;
        if !rows.iter().any(|r| r.severity.is_error()) {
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
        for row in rows.iter().filter(|r| r.severity.is_error()) {
            if edits.len() + batch.len() >= MAX_EDITS {
                return blocked("limit");
            }
            let Some(edit) = propose(&working, row).and_then(|e| original(e, &edits)) else {
                return blocked("unsupported");
            };
            if row.code == "SPX-P001" && batch.is_empty() && edits.is_empty() {
                if let Ok(extra) = comment_batch(&working, &edit, MAX_EDITS + 1) {
                    if edits.len() + extra.len() > MAX_EDITS {
                        return blocked("limit");
                    }
                    let Some(mapped) = extra
                        .into_iter()
                        .map(|e| original(e, &edits))
                        .collect::<Option<Vec<_>>>()
                    else {
                        return blocked("unrepresentable");
                    };
                    batch.extend(mapped);
                    continue;
                }
            }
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
