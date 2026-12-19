//! Read-only formatter result. Offsets refer to exact source bytes.
use super::{first_differing_line, Formatted, Output};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::io::{self, Write};

const MAX_EDIT: usize = 4096;
fn digest(text: &str) -> String {
    format!(
        "sha256:{:x}",
        semaprax::digest_hex::LowerHex(Sha256::digest(text.as_bytes()))
    )
}

fn trim<'a>(a: &str, b: &'a str) -> (usize, usize, &'a str) {
    let prefix = a
        .chars()
        .zip(b.chars())
        .take_while(|(l, r)| l == r)
        .map(|(c, _)| c.len_utf8())
        .sum::<usize>();
    let suffix = a[prefix..]
        .chars()
        .rev()
        .zip(b[prefix..].chars().rev())
        .take_while(|(l, r)| l == r)
        .map(|(c, _)| c.len_utf8())
        .sum::<usize>();
    let replacement = &b[prefix..b.len() - suffix];
    (prefix, a.len() - suffix, replacement)
}

fn change(file: &Formatted) -> Value {
    let (a, b) = (file.source.as_str(), file.canonical.as_str());
    let (prefix, end, replacement) = trim(a, b);
    let mut row = json!({"path":file.path.display().to_string(),"line":first_differing_line(a,b),
        "source_sha256":digest(a),"canonical_sha256":digest(b),
        "start":prefix,"end":end,"replacement_bytes":replacement.len()});
    if replacement.len() <= MAX_EDIT {
        row["replacement"] = json!(replacement);
    } else {
        row["omitted"] = json!("replacement_too_large");
    }
    row
}

const MAX_EDITS: usize = 64;
type Edit<'a> = (usize, usize, &'a str);

// Only pair lines of equal-count inputs. Never search for anchors in repeated
// text or construct a quadratic diff. Offsets always refer to the original.
fn lines<'a>(a: &str, b: &'a str) -> Option<Vec<Edit<'a>>> {
    let mut right = b.split_inclusive('\n');
    let mut edits = Vec::new();
    let mut offset = 0;
    let mut remaining = MAX_EDIT;
    for left in a.split_inclusive('\n') {
        let line = right.next()?;
        if left != line {
            if edits.len() == MAX_EDITS {
                return None;
            }
            let (start, end, text) = trim(left, line);
            remaining = remaining.checked_sub(text.len())?;
            edits.push((offset + start, offset + end, text));
        }
        offset += left.len();
    }
    right.next().is_none().then_some(edits)
}

fn candidate(base: &Value, mode: &str, edits: &[Edit<'_>]) -> Value {
    let mut row = base.clone();
    row["mode"] = json!(mode);
    row["replacement_bytes"] = json!(edits.iter().map(|e| e.2.len()).sum::<usize>());
    row["edits"] = json!(edits);
    row
}

fn multi(file: &Formatted) -> Value {
    let (a, b) = (file.source.as_str(), file.canonical.as_str());
    let mut base = json!({"path":file.path.display().to_string(),"line":first_differing_line(a,b),
        "source_sha256":digest(a),"canonical_sha256":digest(b)});
    let one = trim(a, b);
    let range = (one.2.len() <= MAX_EDIT).then(|| candidate(&base, "range", &[one]));
    let paired = lines(a, b).map(|edits| candidate(&base, "lines", &edits));
    // The surrounding envelope is identical. Prefer a single edit on ties.
    match (range, paired) {
        (Some(single), Some(many)) => {
            if many.to_string().len() < single.to_string().len() {
                many
            } else {
                single
            }
        }
        (Some(row), None) | (None, Some(row)) => row,
        (None, None) => {
            base["omitted"] = json!("edit_budget_exceeded");
            base
        }
    }
}

pub(super) fn check(files: &[Formatted], output: Output) -> Result<(), u8> {
    let changes = files
        .iter()
        .filter(|f| f.source != f.canonical)
        .map(|file| {
            if output == Output::Edits {
                multi(file)
            } else {
                change(file)
            }
        })
        .collect::<Vec<_>>();
    let clean = changes.is_empty();
    let mut result = json!({"schema":"semaprax.fmt-check.v1","checked":files.len(),"canonical":clean,
        "max_replacement_bytes":MAX_EDIT,"changes":changes});
    if output == Output::Edits {
        result["schema"] = json!("semaprax.fmt-edits.v1");
        result["max_edits"] = json!(MAX_EDITS);
    }
    let mut out = io::stdout().lock();
    writeln!(out, "{result}")
        .and_then(|_| out.flush())
        .map_err(|_| 1u8)?;
    if clean {
        Ok(())
    } else {
        Err(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn response(a: &str, b: &str) -> Value {
        let row = multi(&Formatted {
            path: "demo.spx".into(),
            source: a.into(),
            canonical: b.into(),
        });
        if let Some(edits) = row["edits"].as_array() {
            let mut result = String::new();
            let mut cursor = 0;
            let mut bytes = 0;
            for edit in edits {
                let start = edit[0].as_u64().unwrap() as usize;
                let end = edit[1].as_u64().unwrap() as usize;
                let insert = edit[2].as_str().unwrap();
                assert!(cursor <= start && start <= end && a.is_char_boundary(end));
                result.push_str(&a[cursor..start]);
                result.push_str(insert);
                bytes += insert.len();
                cursor = end;
            }
            result.push_str(&a[cursor..]);
            assert_eq!(result, b);
            assert_eq!(row["replacement_bytes"], bytes);
            assert!(bytes <= MAX_EDIT && edits.len() <= MAX_EDITS);
        }
        row
    }

    #[test]
    fn bounded_candidates_reconstruct_exact_utf8_bytes() {
        let middle = "λ🦀\n".repeat(900);
        let row = response(&format!("a\r\n{middle}ee\n"), &format!("ab\n{middle}e\n"));
        assert_eq!(row["mode"], "lines");
        assert_eq!(row["replacement_bytes"], 1);
        assert_eq!(row["edits"].as_array().unwrap().len(), 2);
        assert_eq!(response("a\nb\n", "ab\n")["mode"], "range");
        assert_eq!(response("a\nb\n", "z\ny\n")["mode"], "range");
        assert_eq!(response("", "🦀")["edits"], json!([[0, 0, "🦀"]]));
        assert_eq!(response("🦀", "")["edits"], json!([[0, 4, ""]]));
        assert_eq!(response("", "λ".repeat(2048).as_str())["mode"], "range");
        let omitted = response(
            "a\nb\n",
            &format!("{}\n{}\n", "x".repeat(2049), "y".repeat(2048)),
        );
        assert_eq!(omitted["omitted"], "edit_budget_exceeded");
        assert!(omitted.get("edits").is_none());
        let line = format!("{}\n", "z".repeat(100));
        let changed = format!(" {line}");
        assert_eq!(
            response(&line.repeat(64), &changed.repeat(64))["mode"],
            "lines"
        );
        assert_eq!(
            response(&line.repeat(65), &changed.repeat(65))["omitted"],
            "edit_budget_exceeded"
        );
        assert_eq!(
            response(&"x\n".repeat(65), &"y\n".repeat(65))["mode"],
            "range"
        );
    }
}
