//! Checked, read-only whitespace compaction of one standalone source.
use semaprax::lexer::{lex, lex_with_comments, TokenKind};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::Path;

const MAX_EDITS: usize = 8192;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Token,
    Comment,
}

struct Piece<'a> {
    start: usize,
    end: usize,
    text: &'a str,
    kind: Kind,
}

fn pieces(source: &str) -> Option<Vec<Piece<'_>>> {
    let (tokens, comments) = lex_with_comments(source, super::LABEL).ok()?;
    let mut pieces = Vec::with_capacity(tokens.len() + comments.items.len());
    for token in tokens {
        if token.kind == TokenKind::Eof {
            continue;
        }
        let span = token.span;
        pieces.push(Piece {
            start: span.start,
            end: span.end,
            text: source.get(span.start..span.end)?,
            kind: Kind::Token,
        });
    }
    for comment in comments.items {
        let start = comment.offset;
        let tail = source.get(start..)?;
        let end = start + tail.find('\n').map_or(tail.len(), |i| i + 1);
        pieces.push(Piece {
            start,
            end,
            text: source.get(start..end)?,
            kind: Kind::Comment,
        });
    }
    pieces.sort_unstable_by_key(|part| part.start);
    let mut end = 0;
    for part in &pieces {
        if part.start < end
            || !source
                .get(end..part.start)?
                .chars()
                .all(char::is_whitespace)
        {
            return None;
        }
        end = part.end;
    }
    source
        .get(end..)?
        .chars()
        .all(char::is_whitespace)
        .then_some(pieces)
}

fn can_join(left: &str, right: &str) -> bool {
    let mut pair = String::with_capacity(left.len() + right.len());
    pair.push_str(left);
    pair.push_str(right);
    let Ok(tokens) = lex(&pair, super::LABEL) else {
        return false;
    };
    matches!(tokens.as_slice(), [a, b, eof] if a.span.start == 0 && a.span.end == left.len()
        && b.span.start == left.len() && b.span.end == pair.len() && eof.kind == TokenKind::Eof)
}

fn sha(source: &str) -> String {
    format!(
        "sha256:{:x}",
        semaprax::digest_hex::LowerHex(Sha256::digest(source.as_bytes()))
    )
}

/// Start with the normal formatter's fixed spelling. A lossless expansion
/// to that same byte string proves that another compact pass is identical.
pub(crate) fn canonical(standard: &str) -> Result<String, u8> {
    let refused = || {
        eprintln!("compact formatting refused: cannot preserve canonical source");
        1u8
    };
    let data = project(standard, &sha(standard), "compact-source-text", &[])?;
    let mut text = data["source"].as_str().ok_or_else(refused)?.to_owned();
    if !text.ends_with('\n') {
        text.push('\n');
    }
    if text.len() > 1 << 20 {
        return Err(refused());
    }
    // The formatter's own text: short for a file alone, explicit in a Project.
    let short = semaprax::formatted(&text, super::LABEL).map_err(|_| refused())?;
    if short != standard
        && semaprax::formatted_in_project(&text, super::LABEL).map_err(|_| refused())? != standard
    {
        return Err(refused());
    }
    Ok(text)
}

pub(super) fn project(
    source: &str,
    hash: &str,
    operation: &str,
    args: &[String],
) -> Result<Value, u8> {
    let refused = || {
        eprintln!("editor-buffer compact source refused");
        1u8
    };
    let original = semaprax::check(source, Path::new(super::LABEL)).map_err(|_| refused())?;
    let parts = pieces(source).ok_or_else(refused)?;
    let mut compact = String::with_capacity(source.len());
    let mut reverse = Vec::new();
    let mut pos = 0;
    for (index, part) in parts.iter().enumerate() {
        let gap = source.get(pos..part.start).ok_or_else(refused)?;
        let separator = if index == 0 {
            ""
        } else {
            let previous = &parts[index - 1];
            if previous.kind == Kind::Comment {
                ""
            } else if part.kind == Kind::Comment {
                if gap.contains('\n') {
                    "\n"
                } else {
                    " "
                }
            } else if !can_join(previous.text, part.text) {
                " "
            } else {
                ""
            }
        };
        if gap != separator {
            if reverse.len() == MAX_EDITS {
                return Err(refused());
            }
            reverse.push(json!([compact.len(), compact.len() + separator.len(), gap]));
        }
        compact.push_str(separator);
        compact.push_str(part.text);
        pos = part.end;
    }
    let tail = source.get(pos..).ok_or_else(refused)?;
    if !tail.is_empty() {
        if reverse.len() == MAX_EDITS {
            return Err(refused());
        }
        reverse.push(json!([compact.len(), compact.len(), tail]));
    }
    let checked = semaprax::check(&compact, Path::new(super::LABEL)).map_err(|_| refused())?;
    if semaprax::format::canonical(&original) != semaprax::format::canonical(&checked) {
        return Err(refused());
    }
    let compact_parts = pieces(&compact).ok_or_else(refused)?;
    if parts.len() != compact_parts.len()
        || parts
            .iter()
            .zip(&compact_parts)
            .any(|(a, b)| a.kind != b.kind || a.text != b.text)
    {
        return Err(refused());
    }
    // Independently exercise the emitted reverse coordinates before returning them.
    let mut restored = String::with_capacity(source.len());
    let mut cursor = 0;
    for edit in &reverse {
        let start = edit[0].as_u64().ok_or_else(refused)? as usize;
        let end = edit[1].as_u64().ok_or_else(refused)? as usize;
        let text = edit[2].as_str().ok_or_else(refused)?;
        restored.push_str(compact.get(cursor..start).ok_or_else(refused)?);
        compact.get(start..end).ok_or_else(refused)?;
        restored.push_str(text);
        cursor = end;
    }
    restored.push_str(compact.get(cursor..).ok_or_else(refused)?);
    if restored != source {
        return Err(refused());
    }
    let digest = sha(&compact);
    if operation == "compact-source-replay"
        && (args.len() != 2 || args[0] != hash || args[1] != digest)
    {
        return Err(refused());
    }
    let mut projection = json!({"status":"valid", "source":compact, "candidate_sha256":digest});
    if operation == "compact-source-reversible" {
        projection["reverse_edits"] = json!(reverse);
    }
    Ok(projection)
}
