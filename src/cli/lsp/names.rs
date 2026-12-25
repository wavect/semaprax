//! References and rename. The compiler finds the names and checks the edits;
//! this file turns them into locations and a workspace edit.
use super::project::{Checked, Project, Source};
use super::text;
use semaprax::diagnostic::Diagnostic;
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
    let shown = places.iter().filter(|place| declaration || !place.declares);
    let rows = shown.map(|place| {
        let source = project.source_named(&place.path)?;
        Some(json!({"uri": source.uri, "range": range(source, &place.range)}))
    });
    rows.collect::<Option<Vec<_>>>().map(Value::Array)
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
        let edits = file
            .edits
            .iter()
            .map(|(place, new)| json!({"range": range(source, place), "newText": new}));
        Some((source.uri.as_str(), edits.collect::<Vec<_>>()))
    });
    Ok(match version {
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
    })
}
