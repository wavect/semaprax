//! Expand an edit batch against one pinned generation before normal admission.

use super::{
    capacity, closed_params, invalid, take_string, ProjectFrontendSource, ProjectRevision, Result,
};
use crate::project::MAX_TOTAL_SOURCE_BYTES;
use serde_json::{Map, Value};

pub(crate) const MAX_EDITS: usize = 256;

struct Edit {
    start: usize,
    end: usize,
    text: String,
}

struct File<'a> {
    path: &'a str,
    original: &'a str,
    edits: Vec<Edit>,
    size: usize,
}

fn offset(params: &Map<String, Value>, key: &str) -> Result<usize> {
    params
        .get(key)
        .and_then(Value::as_u64)
        .and_then(|n| usize::try_from(n).ok())
        .ok_or_else(|| invalid("edit offsets must be unsigned integers"))
}

impl File<'_> {
    fn push(&mut self, edit: Edit) -> Result<()> {
        if self.original.get(edit.start..edit.end).is_none() {
            return Err(invalid(
                "edit range must be a UTF-8 byte interval in the original source",
            ));
        }
        if self
            .edits
            .last()
            .is_some_and(|prev| prev.start >= edit.start || prev.end > edit.start)
        {
            return Err(invalid(
                "edits per path must be disjoint with strictly increasing starts",
            ));
        }
        // Check the final aggregate after all edits. Growth in an early
        // interval may be offset by a later deletion in the same batch.
        self.size = self
            .size
            .checked_sub(edit.end - edit.start)
            .and_then(|n| n.checked_add(edit.text.len()))
            .ok_or_else(|| capacity("edit size overflow"))?;
        self.edits.push(edit);
        Ok(())
    }

    fn materialize(self) -> Result<ProjectFrontendSource> {
        let mut text = String::with_capacity(self.size);
        let mut at = 0;
        for edit in self.edits {
            text.push_str(&self.original[at..edit.start]);
            text.push_str(&edit.text);
            at = edit.end;
        }
        text.push_str(&self.original[at..]);
        debug_assert_eq!(text.len(), self.size);
        ProjectFrontendSource::from_owned(self.path.to_owned(), text)
    }
}

pub(super) fn apply(
    revision: &ProjectRevision,
    value: Option<Value>,
) -> Result<Vec<ProjectFrontendSource>> {
    let Some(Value::Array(edits)) = value else {
        return Err(invalid("edits must be an array"));
    };
    if edits.is_empty() {
        return Err(invalid("edits must contain at least one edit"));
    }
    if edits.len() > MAX_EDITS {
        return Err(capacity("edits exceed transport count limit"));
    }
    // Use only authored labels. The ordinary frontend supplies bundled
    // dependencies itself and must never receive them as caller edits.
    let mut files = Vec::new();
    for path in revision.manifest().sources() {
        let held = revision
            .sources()
            .iter()
            .find(|source| source.path() == path)
            .ok_or_else(|| invalid("declared source is absent from the retained revision"))?;
        let original = held.source();
        files.push(File {
            path,
            original,
            edits: Vec::new(),
            size: original.len(),
        });
    }
    for value in edits {
        let Value::Object(object) = value else {
            return Err(invalid("each edit must be an object"));
        };
        let mut params = closed_params(Some(object), &["path", "start", "end", "text"])?;
        let path = take_string(&mut params, "path")?;
        let file = files
            .iter_mut()
            .find(|file| file.path == path)
            .ok_or_else(|| invalid("edit path is not a declared Project source"))?;
        file.push(Edit {
            start: offset(&params, "start")?,
            end: offset(&params, "end")?,
            text: take_string(&mut params, "text")?,
        })?;
    }
    let total = files.iter().try_fold(0usize, |n, f| n.checked_add(f.size));
    if total.is_none_or(|n| n > MAX_TOTAL_SOURCE_BYTES) {
        return Err(capacity("edited sources exceed the Project byte limit"));
    }
    files.into_iter().map(File::materialize).collect()
}
