//! Exact identity and attached-comment navigation over checked documents.
//! A link is data, never a path, command, or request to load another module.

use super::{Comments, Document, Entry, Member, Placement, Program};
use crate::diagnostic::Diagnostic;
use crate::project::ProjectRevision;
use serde_json::{json, Value};
use std::collections::BTreeMap;

pub const MAX_BYTES: usize = 1_048_576;
pub const DEFAULT_BYTES: usize = 4096;

/// Select one explicit identity or audit all explicit documentation links.
pub enum Query {
    Identity(String),
    Links,
}

/// A complete JSON line. Only a complete link audit can report invalid links.
pub struct Report {
    pub output: String,
    pub valid: bool,
}

type Result<T> = std::result::Result<T, Vec<Diagnostic>>;

fn refusal(message: &'static str) -> Vec<Diagnostic> {
    vec![Diagnostic::io("SPX-V213", message)]
}

fn limit() -> Vec<Diagnostic> {
    refusal("complete documentation report exceeds the byte budget")
}

struct Module<'a> {
    path: &'a str,
    source_digest: &'a str,
    source_revision: Option<&'a str>,
    document: Document,
    placement: Placement,
}

impl<'a> Module<'a> {
    fn new(
        path: &'a str,
        source_digest: &'a str,
        source_revision: Option<&'a str>,
        program: &Program,
        comments: &Comments,
    ) -> Self {
        let placement = Placement::new(program, comments);
        Self {
            path,
            source_digest,
            source_revision,
            document: super::placed(program, &placement),
            placement,
        }
    }

    fn items(&self) -> impl Iterator<Item = Item<'_>> {
        self.document.entries.iter().flat_map(move |entry| {
            let item = Item {
                module: self,
                entry,
                member: None,
            };
            std::iter::once(item).chain(entry.members.iter().map(move |member| Item {
                member: Some(member),
                ..item
            }))
        })
    }
}

#[derive(Clone, Copy)]
struct Item<'a> {
    module: &'a Module<'a>,
    entry: &'a Entry,
    member: Option<&'a Member>,
}

impl<'a> Item<'a> {
    fn id(self) -> &'a str {
        self.member.map_or(&self.entry.id, |member| &member.id)
    }
    fn persistent(self) -> bool {
        self.member
            .map_or(self.entry.persistent, |member| member.persistent)
    }
    fn description(self) -> &'a [String] {
        self.member.map_or(&self.entry.description, |member| {
            self.module.placement.leading_texts(member.location.start)
        })
    }
    fn navigation(self) -> Value {
        let (kind, name, location, owner) = match self.member {
            Some(member) => (
                member.kind,
                &member.name,
                member.location,
                Some(&self.entry.id),
            ),
            None => (
                self.entry.kind,
                &self.entry.name,
                self.entry.location,
                self.entry
                    .facts
                    .iter()
                    .find(|fact| fact.label == "Owner")
                    .and_then(|fact| fact.values.first()),
            ),
        };
        json!({"path": self.module.path, "module": self.module.document.module,
            "id": self.id(), "persistent":self.persistent(), "kind":kind, "name":name, "owner":owner,
            "location":{"line":location.line,"column":location.column,"start":location.start,"end":location.end}})
    }
    fn lookup(self) -> Value {
        let mut item = self.navigation();
        item["source_digest"] = json!(self.module.source_digest);
        item["source_revision"] = json!(self
            .module
            .source_revision
            .unwrap_or(&self.module.document.revision));
        item["revision"] = json!(self.module.document.revision);
        item["description"] = json!(self
            .description()
            .iter()
            .map(|text| if self.member.is_some() {
                text.strip_prefix(' ').unwrap_or(text)
            } else {
                text
            })
            .collect::<Vec<_>>());
        item["signature"] = json!(self
            .member
            .map_or(&self.entry.signature, |member| &member.text));
        item
    }
}

/// Standalone verification precedes every lookup, including missing targets.
pub fn file(path: &str, source: &str, query: &Query, max_bytes: usize) -> Result<Report> {
    let (program, comments) =
        crate::parse_with_comments(source, path).map_err(|error| vec![error])?;
    let diagnostics = crate::verify::verify(&program);
    if diagnostics.iter().any(|item| item.severity.is_error()) {
        return Err(diagnostics);
    }
    let digest = crate::audit_capsule::sha256_digest(source.as_bytes());
    let module = Module::new(path, &digest, None, &program, &comments);
    let provenance =
        json!({"path":path, "source_digest":digest, "revision":module.document.revision});
    render(&[module], None, query, max_bytes, provenance)
}

/// The CLI retains the authenticated snapshot and rechecks it before output.
pub fn project(
    revision: &ProjectRevision,
    selected: Option<&str>,
    query: &Query,
    max_bytes: usize,
) -> Result<Report> {
    revision.check()?;
    let mut modules = Vec::new();
    for source in revision.sources() {
        if source.source_graph_schema() == "semaprax.native-law.v1" {
            continue;
        }
        let (program, comments) = super::project::checked_source(source)?;
        modules.push(Module::new(
            source.path(),
            source.source_digest(),
            Some(source.source_revision()),
            &program,
            &comments,
        ));
    }
    if selected.is_some_and(|path| !modules.iter().any(|module| module.path == path)) {
        return Err(refusal(
            "documentation module must be a declared Project source path",
        ));
    }
    let provenance = json!({"project":revision.manifest().name(),"project_revision":revision.project_revision(),
        "workspace_revision":revision.workspace_revision(),"graph_digest":revision.semantic_graph_digest(),"selected_path":selected});
    render(&modules, selected, query, max_bytes, provenance)
}

type Index<'a> = BTreeMap<&'a str, Option<Item<'a>>>;

fn resolve<'a>(items: &Index<'a>, id: &str) -> std::result::Result<Item<'a>, &'static str> {
    match items.get(id) {
        None => Err("unresolved"),
        Some(None) => Err("ambiguous"),
        Some(Some(item)) if !item.persistent() => Err("automatic"),
        Some(Some(item)) => Ok(*item),
    }
}

/// Only leading runs open fences. A shorter run inside a longer example
/// cannot resume link checking. State is local to one attached description.
fn fenced(line: &str, fence: &mut Option<(u8, usize)>) -> bool {
    let text = line.trim_start();
    let marker = text.as_bytes().first().copied();
    let count = text
        .bytes()
        .take_while(|byte| Some(*byte) == marker)
        .count();
    if let Some((opening, minimum)) = *fence {
        if marker == Some(opening) && count >= minimum && text[count..].trim().is_empty() {
            *fence = None;
        }
        return true;
    }
    if let Some(byte @ (b'`' | b'~')) = marker {
        if count >= 3 {
            *fence = Some((byte, count));
            return true;
        }
    }
    false
}

/// One linear pass per line. All delimiters are ASCII, so a returned byte
/// offset is always a UTF-8 boundary. Unclosed inline code hides the suffix.
fn next_marker(text: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut at = 0;
    let mut inline = 0;
    while at < bytes.len() {
        match bytes[at] {
            b'`' => {
                let count = bytes[at..].iter().take_while(|&&byte| byte == b'`').count();
                if inline == 0 {
                    inline = count;
                } else if inline == count {
                    inline = 0;
                }
                at += count;
            }
            b'\\' if inline == 0 => at += 2,
            b'[' if inline == 0 && bytes[at..].starts_with(b"[spx:") => return Some(at),
            _ => at += 1,
        }
    }
    None
}

fn render(
    modules: &[Module<'_>],
    selected: Option<&str>,
    query: &Query,
    max_bytes: usize,
    mut report: Value,
) -> Result<Report> {
    if !(1..=MAX_BYTES).contains(&max_bytes) {
        return Err(limit());
    }
    let mut index = Index::new();
    for item in modules.iter().flat_map(Module::items) {
        index
            .entry(item.id())
            .and_modify(|slot| *slot = None)
            .or_insert(Some(item));
    }
    let mut valid = true;
    match query {
        Query::Identity(id) => {
            let item = resolve(&index, id).map_err(|reason| {
                refusal(match reason {
                    "ambiguous" => "documentation identity is ambiguous",
                    "automatic" => "documentation lookup requires an explicit persistent @id",
                    _ => "documentation identity was not found",
                })
            })?;
            if selected.is_some_and(|path| item.module.path != path) {
                return Err(refusal(
                    "documentation identity is outside the selected module",
                ));
            }
            report["schema"] = json!("semaprax.doc-lookup.v1");
            report["declaration"] = item.lookup();
        }
        Query::Links => {
            let mut rows = Vec::new();
            let mut remaining = max_bytes;
            for item in modules
                .iter()
                .filter(|module| selected.is_none_or(|path| module.path == path))
                .flat_map(Module::items)
            {
                let mut fence = None;
                for (line, text) in item.description().iter().enumerate() {
                    let text = if item.member.is_some() {
                        text.strip_prefix(' ').unwrap_or(text)
                    } else {
                        text
                    };
                    if fenced(text, &mut fence) {
                        continue;
                    }
                    let mut rest = text;
                    while let Some(open) = next_marker(rest) {
                        let column = text.len() - rest.len() + open + 1;
                        let body = &rest[open + 5..];
                        let closed = body.split_once(']');
                        let (id, tail) = closed.unwrap_or((body, ""));
                        rest = tail;
                        if tail.starts_with('(') {
                            continue;
                        }
                        let target = if closed.is_none()
                            || id.is_empty()
                            || id.contains('[')
                            || id.chars().any(char::is_control)
                        {
                            Err("malformed")
                        } else {
                            resolve(&index, id)
                        };
                        valid &= target.is_ok();
                        let row = json!({"source":item.navigation(), "description_line":line+1,"byte_column":column,
                            "reference":id,"status":target.err().unwrap_or("resolved"),"target":target.ok().map(Item::navigation)});
                        // Stop before repeated references can amplify a large
                        // target into an unbounded retained collection.
                        remaining = remaining
                            .checked_sub(row.to_string().len())
                            .ok_or_else(limit)?;
                        rows.push(row);
                    }
                }
            }
            report["schema"] = json!("semaprax.doc-links.v1");
            report["valid"] = json!(valid);
            report["links"] = Value::Array(rows);
        }
    }
    let mut output = report.to_string();
    output.push('\n');
    if output.len() > max_bytes {
        return Err(limit());
    }
    Ok(Report { output, valid })
}
