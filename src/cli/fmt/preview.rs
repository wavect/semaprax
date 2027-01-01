//! Read-only formatter result. Offsets refer to exact source bytes.
use super::{first_differing_line, Formatted, Output};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::io::{self, Write};

const MAX_EDIT: usize = 4096;
pub(super) fn digest(text: &str) -> String {
    format!(
        "sha256:{:x}",
        semaprax::digest_hex::LowerHex(Sha256::digest(text.as_bytes()))
    )
}

pub(super) fn trim<'a>(a: &str, b: &'a str) -> (usize, usize, &'a str) {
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
    row["replacement_bytes"] = json!(inserted(edits));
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

pub(super) fn buffer(source: &str, canonical: &str) -> Value {
    let file = Formatted {
        path: std::path::PathBuf::from("editor.spx"),
        source: source.to_owned(),
        canonical: canonical.to_owned(),
    };
    let changes = if source == canonical {
        Vec::new()
    } else {
        vec![multi(&file)]
    };
    json!({"schema":"semaprax.fmt-edits.v1","checked":1,"canonical":changes.is_empty(),"max_replacement_bytes":MAX_EDIT,"max_edits":MAX_EDITS,"changes":changes})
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
    emit(&result, clean)
}

fn emit(result: &Value, clean: bool) -> Result<(), u8> {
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

// Exact manifest bytes bind both the names and their manifest order.
// No host path, clock, or directory metadata enters either inventory.
fn inventory(manifest: &str, files: &[Formatted], canonical: bool) -> String {
    fn frame(hash: &mut Sha256, bytes: &str) {
        hash.update((bytes.len() as u64).to_be_bytes());
        hash.update(bytes.as_bytes());
    }
    let mut hash = Sha256::new();
    hash.update(b"semaprax.fmt-batch.v1\0");
    frame(&mut hash, manifest);
    hash.update((files.len() as u64).to_be_bytes());
    for file in files {
        frame(
            &mut hash,
            if canonical {
                &file.canonical
            } else {
                &file.source
            },
        );
    }
    format!(
        "sha256:{:x}",
        semaprax::digest_hex::LowerHex(hash.finalize())
    )
}

fn batch_changes(files: &[Formatted]) -> Option<Vec<Value>> {
    let (mut slots, mut bytes) = (MAX_EDITS, MAX_EDIT);
    let mut changes = Vec::new();
    for (index, file) in files.iter().enumerate() {
        let (a, b) = (file.source.as_str(), file.canonical.as_str());
        if a == b {
            continue;
        }
        if slots == 0 {
            return None;
        }
        let one = trim(a, b);
        let range = (one.2.len() <= bytes).then(|| vec![one]);
        let paired = lines(a, b).filter(|edits| edits.len() <= slots && inserted(edits) <= bytes);
        let edits = match (range, paired) {
            (Some(one), Some(many)) => {
                if json!(many).to_string().len() < json!(one).to_string().len() {
                    many
                } else {
                    one
                }
            }
            (Some(edits), None) | (None, Some(edits)) => edits,
            (None, None) => return None,
        };
        slots -= edits.len();
        bytes -= inserted(&edits);
        changes.push(json!([index, edits]));
    }
    Some(changes)
}

fn inserted(edits: &[Edit<'_>]) -> usize {
    edits.iter().map(|edit| edit.2.len()).sum()
}

fn batch_result(files: &[Formatted], manifest: &str) -> Value {
    let mut result = json!({"schema":"semaprax.fmt-batch.v1","checked":files.len(),
        "source_sha256":inventory(manifest,files,false),
        "canonical_sha256":inventory(manifest,files,true)});
    if let Some(changes) = batch_changes(files) {
        result["changes"] = Value::Array(changes);
    } else {
        result["omitted"] = json!("edit_budget_exceeded");
    }
    result
}

pub(super) fn batch(files: &[Formatted], manifest: &str) -> Result<(), u8> {
    let result = batch_result(files, manifest);
    let clean = result["changes"].as_array().is_some_and(Vec::is_empty);
    emit(&result, clean)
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

#[cfg(test)]
mod batch_tests {
    use super::*;
    fn file(source: &str, canonical: &str) -> Formatted {
        Formatted {
            path: "ignored.spx".into(),
            source: source.into(),
            canonical: canonical.into(),
        }
    }

    #[test]
    fn total_budget_omits_every_change_when_any_file_cannot_fit() {
        let left = file("", &"λ".repeat(1024));
        let right = file("", &"x".repeat(2048));
        let overflow = file("a", "b");
        let files = [left, right, overflow];
        let exact = batch_result(&files[..2], "manifest");
        assert_eq!(exact["changes"].as_array().unwrap().len(), 2);
        let refused = batch_result(&files, "manifest");
        assert_eq!(refused["omitted"], "edit_budget_exceeded");
        assert!(refused.get("changes").is_none());
        let line = format!("{}\n", "z".repeat(160));
        let a = line.repeat(32);
        let b = format!(" {line}").repeat(32);
        let files = [file(&a, &b), file(&a, &b), file("x", "")];
        let exact = batch_result(&files[..2], "manifest");
        assert_eq!(exact["changes"][1][1].as_array().unwrap().len(), 32);
        assert!(batch_result(&files, "manifest").get("changes").is_none());
    }

    #[test]
    fn inventory_binds_boundaries_and_order() {
        let pair = |a, b| inventory("manifest", &[file(a, ""), file(b, "")], false);
        assert_ne!(pair("a", "bc"), pair("ab", "c"));
        assert_ne!(pair("a", "bc"), pair("bc", "a"));
    }
}
