//! Call and type hierarchies over checked source.
//!
//! Nothing is resolved here. Calls are the rows that the Python adapter reads:
//! `check --editor-project` rows for a project, with its methods and invariants,
//! `editor-buffer symbols` rows for one file. Type relations are the `editor-buffer hierarchy` projection.
use super::super::editor_buffer::hierarchy as neighborhood;
use super::features::extent;
use super::project::{Checked, Project};
use super::text;
use semaprax::project::references;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

/// A function, a method, or a record whose invariant calls one, with the byte
/// ranges of its name and of the whole text.
struct Function {
    file: usize,
    name: (usize, usize),
    whole: (usize, usize),
    kind: u8,
}

struct Call {
    caller: String,
    target: String,
    at: (usize, usize),
}

pub(super) struct Calls {
    /// URI and text of each source, in the order the rows count them.
    files: Vec<(String, String)>,
    functions: BTreeMap<String, Function>,
    calls: Vec<Call>,
    /// Every name that stands for a function.
    names: Vec<(usize, (usize, usize), String)>,
}

fn bytes(row: &Value, start: &str, end: &str) -> Option<(usize, usize)> {
    let byte = |key: &str| usize::try_from(row[key].as_u64()?).ok();
    Some((byte(start)?, byte(end)?))
}

#[cfg(test)]
thread_local! {
    static SCANS: std::cell::Cell<(usize, usize)> = const { std::cell::Cell::new((0, 0)) };
}

fn ranges(source: &str, spans: impl IntoIterator<Item = (usize, usize)>) -> text::Ranges {
    let index = text::Ranges::new(source, spans);
    #[cfg(test)]
    {
        let (files, bytes) = SCANS.get();
        SCANS.set((files + 1, bytes + index.scanned_bytes()));
    }
    index
}

impl Calls {
    /// Every direct call of a project, or `None` while it has errors or uses a
    /// construct outside the editor profile.
    pub(super) fn of_project(project: &Project, checked: &mut Checked) -> Option<Self> {
        let revision = project.build(checked).ok()?;
        if let Some(rows) = references::editor_snapshot_index(&revision, true, false) {
            let mut paths: Vec<_> = revision.manifest().sources().iter().collect();
            paths.sort_unstable();
            let files = paths.iter().map(|path| {
                let source = project.sources.iter().find(|s| s.relative == **path)?;
                Some((source.uri.clone(), source.text.clone()))
            });
            return Self::collect(files.collect::<Option<_>>()?, &rows);
        }
        // Only a project of one source has no callers in another one.
        match project.sources.as_slice() {
            [source] => Self::of_document(&source.uri, &source.text),
            _ => None,
        }
    }

    pub(super) fn of_document(uri: &str, source: &str) -> Option<Self> {
        let rows = semaprax::editor_sites::symbols(source, None)?;
        Self::collect(vec![(uri.to_owned(), source.to_owned())], &rows)
    }

    fn collect(files: Vec<(String, String)>, rows: &Value) -> Option<Self> {
        let mut calls = Self {
            files,
            functions: BTreeMap::new(),
            calls: Vec::new(),
            names: Vec::new(),
        };
        // Rows of one document have no `doc` and only the name of a function.
        let file = |row: &Value| usize::try_from(row["doc"].as_u64().unwrap_or(0)).ok();
        let id = |row: &Value, key: &str| Some(row[key].as_str()?.to_owned());
        let single = rows["imports"].is_null();
        let program = match single {
            true => Some(semaprax::parse(&calls.files.first()?.1, "editor.spx").ok()?),
            false => None,
        };
        let records = rows["records"].as_array().into_iter().flatten();
        let records = records.map(|row| (row, 23));
        let functions = rows["functions"].as_array()?.iter();
        let functions = functions.map(|row| (row, if row["owner"].is_null() { 12 } else { 6 }));
        for (row, kind) in functions.chain(records) {
            let (name, whole) = match &program {
                Some(program) => {
                    let name = bytes(row, "start", "end")?;
                    (name, extent(program, name.0)?)
                }
                None => (
                    bytes(row, "name_start", "name_end")?,
                    bytes(row, "start", "end")?,
                ),
            };
            let (id, file) = (id(row, "id")?, file(row)?);
            // A record is a caller only: its name starts no call hierarchy.
            if kind != 23 {
                calls.names.push((file, name, id.clone()));
            }
            let function = Function {
                file,
                name,
                whole,
                kind,
            };
            calls.functions.insert(id, function);
        }
        for key in ["imports", "identities"] {
            for row in rows[key].as_array().into_iter().flatten() {
                let at = bytes(row, "start", "end")?;
                calls.names.push((file(row)?, at, id(row, "target")?));
            }
        }
        for row in rows["calls"].as_array()? {
            let (target, at) = (id(row, "target")?, bytes(row, "start", "end")?);
            calls.names.push((file(row)?, at, target.clone()));
            let caller = id(row, "caller")?;
            calls.calls.push(Call { caller, target, at });
        }
        Some(calls)
    }

    fn item(&self, id: &str, function: &Function, index: &text::Ranges) -> Option<Value> {
        let (uri, source) = self.files.get(function.file)?;
        let name = source.get(function.name.0..function.name.1)?;
        Some(item(
            uri,
            |start, end| index.range(start, end),
            id,
            name,
            function.kind,
            function.whole,
            function.name,
        ))
    }

    /// The function that a name at a position stands for, and that name.
    pub(super) fn at(&self, uri: &str, offset: usize) -> Option<(&str, (usize, usize))> {
        let here = text::path(uri);
        let file = self
            .files
            .iter()
            .position(|(other, _)| other == uri || (here.is_some() && text::path(other) == here))?;
        let (_, place, id) = self
            .names
            .iter()
            .find(|(at, (start, end), _)| *at == file && (*start..=*end).contains(&offset))?;
        Some((id, *place))
    }

    pub(super) fn prepare(&self, uri: &str, offset: usize) -> Option<Value> {
        let (id, _) = self.at(uri, offset)?;
        let function = self.functions.get(id)?;
        let (_, source) = self.files.get(function.file)?;
        let index = ranges(source, [function.whole, function.name]);
        Some(json!([self.item(id, function, &index)?]))
    }

    /// Every name of the function at a position, without its quoted IDs.
    pub(super) fn references(&self, uri: &str, offset: usize, declaration: bool) -> Option<Value> {
        let (id, _) = self.at(uri, offset)?;
        let function = self.functions.get(id)?;
        let mut places = BTreeMap::<usize, Vec<_>>::new();
        for (file, place, target) in &self.names {
            // Validate even unrelated names, as before. Missing files and
            // invalid name slices invalidate the whole checked inventory.
            let (_, source) = self.files.get(*file)?;
            let declares = (*file, *place) == (function.file, function.name);
            let quoted = source.get(place.0..place.1)?.starts_with('"');
            if target == id && !quoted && (declaration || !declares) {
                places.entry(*file).or_default().push(*place);
            }
        }
        let mut rows = Vec::new();
        for (file, mut spans) in places {
            let (uri, source) = self.files.get(file)?;
            spans.sort_unstable();
            let index = ranges(source, spans.iter().copied());
            for (start, end) in spans {
                rows.push(json!({"uri": uri, "range": index.range(start, end)}));
            }
        }
        Some(Value::Array(rows))
    }

    /// The callers of a function, or the functions it calls, each with the
    /// calls in the text of the caller.
    pub(super) fn neighbors(&self, id: &str, incoming: bool) -> Option<Value> {
        let root = self.functions.get(id)?;
        let mut groups = BTreeMap::<&str, Vec<_>>::new();
        for call in &self.calls {
            let (selected, other) = match incoming {
                true => (&call.target, &call.caller),
                false => (&call.caller, &call.target),
            };
            if selected == id {
                groups.entry(other).or_default().push(call.at);
            }
        }

        // Every edge belongs to its caller, even when the item names a
        // different file. Combine edges and items before scanning either.
        let mut spans = BTreeMap::<usize, Vec<_>>::new();
        for (&other, edges) in &groups {
            let peer = self.functions.get(other)?;
            let caller = if incoming { peer } else { root };
            spans
                .entry(caller.file)
                .or_default()
                .extend_from_slice(edges);
            spans
                .entry(peer.file)
                .or_default()
                .extend([peer.whole, peer.name]);
        }
        let mut indexes = BTreeMap::new();
        for (file, requests) in spans {
            let (_, source) = self.files.get(file)?;
            indexes.insert(file, ranges(source, requests));
        }
        let key = if incoming { "from" } else { "to" };
        let mut rows = Vec::with_capacity(groups.len());
        for (other, edges) in groups {
            let peer = self.functions.get(other)?;
            let caller = if incoming { peer } else { root };
            let index = indexes.get(&caller.file)?;
            let from: Vec<_> = edges
                .into_iter()
                .map(|(start, end)| index.range(start, end))
                .collect();
            let item = self.item(other, peer, indexes.get(&peer.file)?)?;
            rows.push(json!({key: item, "fromRanges": from}));
        }
        Some(Value::Array(rows))
    }
}

fn item(
    uri: &str,
    range: impl Fn(usize, usize) -> Value,
    id: &str,
    name: &str,
    kind: u8,
    whole: (usize, usize),
    selection: (usize, usize),
) -> Value {
    json!({
        "name": name, "kind": kind, "detail": id, "uri": uri,
        "range": range(whole.0, whole.1),
        "selectionRange": range(selection.0, selection.1),
        "data": {"id": id},
    })
}

#[derive(Clone, Copy)]
pub(super) enum Types {
    /// The declaration itself.
    Prepare,
    /// The parent of a class and the protocols a type implements.
    Super,
    /// The children of a class and the types that implement a protocol.
    Sub,
}

/// One module: its URI and its text.
pub(super) type Text<'a> = (&'a str, &'a str);

/// `texts` holds one document, or every module of a project without errors.
/// The relations are the union over the modules that name the declaration.
pub(super) fn types(texts: &[Text<'_>], project: bool, id: &str, want: Types) -> Option<Value> {
    let near = |id: &str| -> Option<Vec<(Text<'_>, Value)>> {
        let quoted = Value::from(id).to_string();
        let named = texts.iter().filter(|(_, source)| source.contains(&quoted));
        let rows = named.map(|text| {
            let row = match project {
                true => neighborhood::checked(text.1, id),
                false => neighborhood::project(text.1, id),
            };
            Some((*text, row?))
        });
        rows.collect()
    };
    let item = |id: &str| -> Option<Value> {
        let near = near(id)?;
        let ((uri, source), row) = near.iter().find(|(_, row)| !row["nodes"][id].is_null())?;
        let node = &row["nodes"][id];
        let kind = match node["kind"].as_str()? {
            "class" => 5,
            "record" => 23,
            "protocol" => 11,
            _ => return None,
        };
        let name = bytes(node, "start", "end")?;
        let program = semaprax::parse(source, "editor.spx").ok()?;
        let whole = extent(&program, name.0)?;
        let text = node["name"].as_str()?;
        Some(self::item(
            uri,
            |a, b| text::range(source, a, b),
            id,
            text,
            kind,
            whole,
            name,
        ))
    };
    let root = item(id)?;
    let mut ids = BTreeSet::new();
    for (_, row) in &near(id)? {
        let (own, other) = match want {
            Types::Prepare => return Some(json!([root])),
            Types::Super => {
                ids.extend(row["parent"].as_str().map(str::to_owned));
                ("receiver", "protocol")
            }
            Types::Sub => {
                let children = row["children"].as_array()?.iter();
                ids.extend(children.filter_map(Value::as_str).map(str::to_owned));
                ("protocol", "receiver")
            }
        };
        for binding in row["implementations"].as_array()? {
            if binding[own] == id {
                ids.insert(binding[other].as_str()?.to_owned());
            }
        }
    }
    let rows = ids.iter().map(|id| item(id));
    rows.collect::<Option<Vec<_>>>().map(Value::Array)
}

#[cfg(test)]
mod tests;
