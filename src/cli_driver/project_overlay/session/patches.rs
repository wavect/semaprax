//! All offsets refer to original bytes in the last accepted revision.
use super::{project, Buffer, Delta, ProjectSnapshot, State};
use serde::Deserialize;
use std::collections::BTreeSet;

const MAX_EDITS: usize = 64;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Patch {
    path: String,
    edits: Vec<(usize, String, String)>,
}

fn apply(source: &str, patch: &Patch) -> Result<String, &'static str> {
    if patch.edits.is_empty() {
        return Err("empty_patch");
    }
    let mut result = String::with_capacity(source.len());
    let mut cursor = 0;
    let mut previous = None;
    for (start, old, replacement) in &patch.edits {
        if *start < cursor || previous == Some(*start) {
            return Err("ambiguous_range");
        }
        let end = start.checked_add(old.len()).ok_or("invalid_range")?;
        let actual = source.get(*start..end).ok_or("invalid_range")?;
        if actual != old {
            return Err("preimage_mismatch");
        }
        result.push_str(&source[cursor..*start]);
        result.push_str(replacement);
        cursor = end;
        previous = Some(*start);
    }
    result.push_str(&source[cursor..]);
    if result.len() > project::MAX_TOTAL_SOURCE_BYTES {
        return Err("candidate_too_large");
    }
    Ok(result)
}

pub(super) fn expand(
    base: &ProjectSnapshot,
    state: &State,
    delta: &mut Delta,
) -> Result<(), &'static str> {
    if delta.patches.is_empty() {
        return Ok(());
    }
    if delta.patches.iter().map(|p| p.edits.len()).sum::<usize>() > MAX_EDITS {
        return Err("too_many_edits");
    }
    // Complete selector validation before allocating replacement buffers.
    let mut seen = BTreeSet::new();
    for path in delta
        .overlays
        .iter()
        .map(|b| &b.path)
        .chain(&delta.close)
        .chain(delta.patches.iter().map(|p| &p.path))
    {
        if !base.manifest().sources().contains(path) || base.manifest().law_sources().contains(path)
        {
            return Err("not_authored_source");
        }
        if !seen.insert(path) {
            return Err("ambiguous_edit");
        }
    }
    drop(seen);
    for patch in delta.patches.drain(..) {
        let original = state
            .revision
            .sources()
            .iter()
            .find(|s| s.path() == patch.path)
            .ok_or("missing_authored_source")?;
        let source = apply(original.source(), &patch)?;
        delta.overlays.push(Buffer {
            path: patch.path,
            source,
        });
    }
    Ok(())
}
