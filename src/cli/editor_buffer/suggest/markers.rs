//! One checked pass over diagnosed, own-line comment markers. Only this
//! representation can exceed the general suggestion route's edit limit.
use super::super::checked_diagnostics;
use super::{apply, comment_batch, propose, Edit};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

// Each eligible line needs at least "# x" plus a separator except at EOF.
// No admitted input can contain more markers. apply checks growth separately.
const MAX_MARKERS: usize = (super::MAX_BUFFER + 1) / 4;

// Greedy maximal runs in original UTF-8 bytes. The last singleton has no stride.
fn runs(mut edits: &[Edit]) -> Vec<[usize; 3]> {
    let mut result = Vec::new();
    while let Some(first) = edits.first() {
        let step = edits.get(1).map_or(0, |second| second.start - first.start);
        let mut count = 1;
        while count < edits.len() && edits[count].start - edits[count - 1].start == step {
            count += 1;
        }
        result.push([first.start, step, count]);
        edits = &edits[count..];
    }
    result
}

pub(in super::super) fn project(source: &str, hash: &str, args: &[String]) -> Result<Value, u8> {
    let expected = match args {
        [before, after] if before == hash => Some(after),
        [_] => None,
        _ => return Err(1),
    };
    let blocked = |reason: &str| {
        if expected.is_some() {
            Err(1)
        } else {
            Ok(json!({"status":"rejected","outcome":reason,"runs":[]}))
        }
    };
    let rows = checked_diagnostics(source, false)?;
    let Some(row) = rows.iter().find(|r| r.severity.is_error()) else {
        return if expected.is_some() {
            Err(1)
        } else {
            Ok(json!({"status":"valid","outcome":"unchanged","warnings":rows.len(),"runs":[]}))
        };
    };
    if row.code != "SPX-P001" {
        return blocked("unsupported");
    }
    let Some(first) = propose(source, row) else {
        return blocked("unsupported");
    };
    let mut edits = match comment_batch(source, &first, MAX_MARKERS) {
        Ok(edits) => edits,
        Err(reason) => return blocked(reason),
    };
    let Some(candidate) = apply(source, &mut edits) else {
        return blocked("unrepresentable");
    };
    let checked = checked_diagnostics(&candidate, false)?;
    if checked.iter().any(|r| r.severity.is_error()) {
        return blocked("unsupported");
    }
    let digest = format!(
        "sha256:{:x}",
        semaprax::digest_hex::LowerHex(Sha256::digest(candidate.as_bytes()))
    );
    if let Some(after) = expected {
        if *after != digest {
            return Err(1);
        }
        return Ok(
            json!({"status":"valid","source":candidate,"candidate_sha256":digest,"warnings":checked.len()}),
        );
    }
    Ok(
        json!({"status":"rejected","outcome":"checked","candidate_sha256":digest,
        "candidate_warnings":checked.len(),"count":edits.len(),"runs":runs(&edits)}),
    )
}
