//! Read-only formatter result. Offsets refer to exact source bytes.
use super::{first_differing_line, Formatted};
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

fn change(file: &Formatted) -> Value {
    let (a, b) = (file.source.as_str(), file.canonical.as_str());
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
    let mut row = json!({"path":file.path.display().to_string(),"line":first_differing_line(a,b),
        "source_sha256":digest(a),"canonical_sha256":digest(b),
        "start":prefix,"end":a.len()-suffix,"replacement_bytes":replacement.len()});
    if replacement.len() <= MAX_EDIT {
        row["replacement"] = json!(replacement);
    } else {
        row["omitted"] = json!("replacement_too_large");
    }
    row
}

pub(super) fn check(files: &[Formatted]) -> Result<(), u8> {
    let changes = files
        .iter()
        .filter(|f| f.source != f.canonical)
        .map(change)
        .collect::<Vec<_>>();
    let clean = changes.is_empty();
    let result = json!({"schema":"semaprax.fmt-check.v1","checked":files.len(),"canonical":clean,
        "max_replacement_bytes":MAX_EDIT,"changes":changes});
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
