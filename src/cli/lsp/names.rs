//! References and rename. The compiler finds the names and checks the edits;
//! this file turns them into locations and a workspace edit.
use super::super::editor_buffer;
use super::hierarchy::Calls;
use super::project::{Checked, Project, Source};
use super::text;
use semaprax::diagnostic::Diagnostic;
use semaprax::editor_sites;
use semaprax::project::references::editor;
use serde_json::{json, Value};
use std::ops::Range;
use std::path::Path;

fn explain(errors: &[Diagnostic]) -> String {
    let Some(first) = errors.first() else {
        return "the project has errors".to_owned();
    };
    match &first.help {
        Some(help) => format!("{}: {}\nhelp: {help}", first.code, first.message),
        None => format!("{}: {}", first.code, first.message),
    }
}

fn range(source: &Source, range: &Range<usize>) -> Value {
    text::range(&source.text, range.start, range.end)
}

/// Every name of the declaration at a position, or `None` while the project has
/// errors or the position has no name of a function, type, case or field.
pub(super) fn references(
    project: &Project,
    checked: &mut Checked,
    path: &Path,
    offset: usize,
    declaration: bool,
) -> Option<Value> {
    let source = project.source_at(path)?;
    let revision = project.build(checked).ok()?;
    let places = editor::places(&revision, &source.relative, offset).ok()?;
    locations(project, &places, declaration)
}

fn locations(project: &Project, places: &[editor::Place], declaration: bool) -> Option<Value> {
    let mut rows = Vec::new();
    // Both checked inventories order sites by path and offset. A local has one path.
    for file in places.chunk_by(|a, b| a.path == b.path) {
        let shown = file.iter().filter(|place| declaration || !place.declares);
        let Some(first) = shown.clone().next() else {
            continue;
        };
        let source = project.source_named(&first.path)?;
        let index = ranges(&source.text, shown.clone().map(|place| &place.range));
        rows.extend(shown.map(|place| {
            json!({"uri": source.uri, "range": index.range(place.range.start, place.range.end)})
        }));
    }
    Some(Value::Array(rows))
}

/// The declaration of the name at a position, as the checked project has it.
pub(super) fn definition(
    project: &Project,
    checked: &mut Checked,
    path: &Path,
    offset: usize,
) -> Option<Value> {
    let source = project.source_at(path)?;
    let revision = project.build(checked).ok()?;
    let places = editor::places(&revision, &source.relative, offset).ok()?;
    let declared = places.iter().filter(|place| place.declares);
    // The alias in this file before one in another file.
    let place = declared.min_by_key(|place| place.path != source.relative)?;
    let source = project.source_named(&place.path)?;
    Some(json!({"uri": source.uri, "range": range(source, &place.range)}))
}

/// The name that a rename at a position replaces, or why there is none.
pub(super) fn prepare(
    project: &Project,
    checked: &mut Checked,
    path: &Path,
    offset: usize,
) -> Result<Value, String> {
    let source = project.source_at(path).ok_or("the file is not listed")?;
    let revision = project.build(checked).map_err(|errors| explain(&errors))?;
    let name = editor::renamable(&revision, &source.relative, offset)
        .map_err(|errors| explain(&errors))?;
    Ok(json!({"range": range(source, &name), "placeholder": source.text.get(name)}))
}

/// The edits of a checked rename. `version` gives the version of an open
/// document, for a client that takes `documentChanges`.
pub(super) fn rename(
    project: &Project,
    checked: &mut Checked,
    path: &Path,
    offset: usize,
    name: &str,
    version: Option<impl Fn(&str) -> Value>,
) -> Result<Value, String> {
    let source = project.source_at(path).ok_or("the file is not listed")?;
    let renamed = project
        .rename(checked, &source.relative, offset, name)
        .map_err(|errors| explain(&errors))?;
    let files = renamed.iter().filter_map(|file| {
        let source = project.source_named(&file.path)?;
        Some((source.uri.as_str(), edits(&source.text, &file.edits)))
    });
    Ok(workspace_edit(files, version))
}

type Edit = (Range<usize>, String);

fn ranges<'a>(source: &str, places: impl Iterator<Item = &'a Range<usize>>) -> text::Ranges {
    let index = text::Ranges::new(source, places.map(|place| (place.start, place.end)));
    #[cfg(test)]
    tests::record(index.scanned_bytes());
    index
}

fn edits(source: &str, edits: &[Edit]) -> Vec<Value> {
    let index = ranges(source, edits.iter().map(|(place, _)| place));
    let edits = edits
        .iter()
        .map(|(place, new)| json!({"range": index.range(place.start, place.end), "newText": new}));
    edits.collect()
}

fn workspace_edit<'a>(
    files: impl Iterator<Item = (&'a str, Vec<Value>)>,
    version: Option<impl Fn(&str) -> Value>,
) -> Value {
    match version {
        Some(version) => {
            let changes = files.map(|(uri, edits)| {
                json!({"textDocument": {"uri": uri, "version": version(uri)}, "edits": edits})
            });
            json!({"documentChanges": changes.collect::<Vec<_>>()})
        }
        None => {
            let changes = files.map(|(uri, edits)| (uri.to_owned(), Value::Array(edits)));
            json!({"changes": changes.collect::<serde_json::Map<_, _>>()})
        }
    }
}

const NO_FILE_NAME: &str = "outside a project only a local name, a function, a field or a case \
     with its own @id can be renamed, and only in a file without errors";

/// The places of a local name or function in a file outside a project.
pub(super) fn file_references(
    uri: &str,
    source: &str,
    offset: usize,
    declaration: bool,
) -> Option<Value> {
    let Some(places) = editor::file_local(source, offset) else {
        return Calls::of_document(uri, source)?.references(uri, offset, declaration);
    };
    let shown = places.iter().skip(usize::from(!declaration));
    let index = ranges(source, shown.clone());
    let rows = shown.map(|place| json!({"uri": uri, "range": index.range(place.start, place.end)}));
    Some(rows.collect())
}

/// A row of an editor projection: its range, with the new text if it has one.
fn projected(row: &Value, name: &str) -> Option<Edit> {
    let byte = |key: &str| usize::try_from(row[key].as_u64()?).ok();
    let new = row["text"].as_str().unwrap_or(name).to_owned();
    Some((byte("start")?..byte("end")?, new))
}

/// The field or case at a position, or the one that ends there.
fn member(source: &str, offset: usize, name: Option<&str>) -> Option<Vec<Edit>> {
    let rows = editor_buffer::member_edits(source, offset, name)
        .or_else(|| editor_buffer::member_edits(source, offset.checked_sub(1)?, name))?;
    let rows = rows.as_array()?.iter();
    rows.map(|row| projected(row, "")).collect()
}

pub(super) fn prepare_file(uri: &str, source: &str, offset: usize) -> Result<Value, String> {
    let calls = Calls::of_document(uri, source);
    let near = |place: &Range<usize>| (place.start..=place.end).contains(&offset);
    let place = if let Some(places) = editor::file_local(source, offset) {
        places.into_iter().find(near)
    } else if let Some((_, (start, end))) = calls.as_ref().and_then(|calls| calls.at(uri, offset)) {
        let name = source.get(start..end).unwrap_or_default();
        (name != "main" && !name.starts_with('"')).then_some(start..end)
    } else {
        let places = member(source, offset, None).unwrap_or_default();
        places.into_iter().map(|(place, _)| place).find(near)
    };
    let place = place.ok_or(NO_FILE_NAME)?;
    let name = source.get(place.clone());
    Ok(json!({"range": text::range(source, place.start, place.end), "placeholder": name}))
}

pub(super) fn rename_file(
    uri: &str,
    source: &str,
    offset: usize,
    name: &str,
    version: Option<impl Fn(&str) -> Value>,
) -> Result<Value, String> {
    let calls = Calls::of_document(uri, source);
    let renamed = if let Some(renamed) = editor::rename_file_local(source, offset, name) {
        renamed.map_err(|errors| explain(&errors))?
    } else if let Some((id, _)) = calls.as_ref().and_then(|calls| calls.at(uri, offset)) {
        let renamed = editor_sites::rename(source, id, name);
        let rows = renamed.as_ref().and_then(|row| row["edits"].as_array());
        let rows =
            rows.ok_or("this function cannot have that name; its calls must stay the same")?;
        let rows = rows.iter().map(|row| projected(row, name));
        rows.collect::<Option<_>>().ok_or(NO_FILE_NAME)?
    } else {
        member(source, offset, Some(name)).ok_or(NO_FILE_NAME)?
    };
    let files = [(uri, edits(source, &renamed))];
    Ok(workspace_edit(files.into_iter(), version))
}

#[cfg(test)]
mod tests;
