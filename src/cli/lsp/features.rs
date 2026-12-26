//! Hover, definition, symbols and formatting over one parsed document and the
//! project modules it imports. Declarations come from the documentation model.
use super::project::Source;
use super::text;
use semaprax::ast::{ModuleUse, Program, Span, Type, TypeDeclarationKind};
use semaprax::doc::{self, Document, Entry, Member};
use semaprax::editor_sites::reference::{self, Reference, Selection};
use semaprax::lexer::{self, Token, TokenKind};
use serde_json::{json, Value};
use std::path::PathBuf;

const LABEL: &str = "editor.spx";

/// The path a document is parsed under. A file without a header takes its
/// module name from it.
pub(super) fn label(uri: &str) -> PathBuf {
    text::path(uri).unwrap_or_else(|| LABEL.into())
}

struct File<'a> {
    uri: &'a str,
    text: &'a str,
    program: Program,
    document: Document,
}

impl<'a> File<'a> {
    fn parse(uri: &'a str, text: &'a str) -> Option<Self> {
        let (program, comments) = semaprax::parse_with_comments(text, label(uri)).ok()?;
        let document = doc::document(&program, &comments);
        Some(Self {
            uri,
            text,
            program,
            document,
        })
    }

    fn at(&self, start: usize, end: usize) -> Value {
        json!({"uri": self.uri, "range": text::range(self.text, start, end)})
    }
}

/// What a name resolved to: its location and its hover text.
struct Target {
    location: Option<Value>,
    hover: String,
}

/// The requested document, then every project module it imports.
pub(super) struct Module<'a> {
    files: Vec<File<'a>>,
    tokens: Vec<Token>,
}

impl<'a> Module<'a> {
    /// `None` while the document has a syntax error.
    pub(super) fn parse(uri: &'a str, text: &'a str, project: &'a [Source]) -> Option<Self> {
        let mut files = vec![File::parse(uri, text)?];
        let tokens = lexer::lex(text, LABEL).ok()?;
        let wanted: Vec<_> = files[0].program.module_uses.clone();
        for source in project.iter().filter(|source| source.uri != uri) {
            // Parse only sources that can declare an imported module.
            let named = wanted
                .iter()
                .any(|w| source.text.contains(&w.target_module));
            let Some(file) = named
                .then(|| File::parse(&source.uri, &source.text))
                .flatten()
            else {
                continue;
            };
            if wanted
                .iter()
                .any(|w| w.target_module == file.program.module)
            {
                files.push(file);
            }
        }
        Some(Self { files, tokens })
    }

    pub(super) fn definition(&self, offset: usize) -> Option<Value> {
        self.target(&self.select(offset)?)?.location
    }

    pub(super) fn hover(&self, offset: usize) -> Option<Value> {
        let selection = self.select(offset)?;
        let value = self.target(&selection)?.hover;
        Some(json!({
            "contents": {"kind": "markdown", "value": value},
            "range": text::range(self.files[0].text, selection.start, selection.end),
        }))
    }

    fn select(&self, offset: usize) -> Option<Selection> {
        reference::reference(&self.files[0].program, &self.tokens, offset)
    }

    fn target(&self, selection: &Selection) -> Option<Target> {
        let here = &self.files[0];
        // The name of a declaration refers to itself.
        for entry in &here.document.entries {
            if entry.location.start == selection.start {
                return Some(self.entry(here, entry));
            }
            let own = |member: &&Member| member.location.start == selection.start;
            if let Some(member) = entry.members.iter().find(own) {
                return Some(self.member(here, entry, member));
            }
        }
        match &selection.reference {
            Reference::Local { start, end, text } => Some(Target {
                location: Some(here.at(*start, *end)),
                hover: fenced(text),
            }),
            Reference::Identity(id) => self.identity(here, id).or_else(|| {
                let import = here.program.module_uses.iter();
                self.import(
                    import
                        .into_iter()
                        .find(|import| import.persistent_id == *id)?,
                )
            }),
            Reference::Name(name) => self.name(name),
            Reference::Case { owner, name } => {
                let (file, entry) = self.owner(owner)?;
                let member = entry
                    .members
                    .iter()
                    .find(|member| member.kind == "case" && member.name == *name)?;
                Some(self.member(file, entry, member))
            }
            Reference::Field {
                owner: Some((owner, case)),
                name,
            } => {
                let (file, entry) = self.owner(owner)?;
                Some(self.member(file, entry, field(entry, case.as_deref(), name)?))
            }
            Reference::Field { owner: None, name } => self.unique(|kind| kind == "field", name),
            Reference::Method {
                receiver: Some(class),
                name,
            } => self.method(class, name),
            Reference::Method {
                receiver: None,
                name,
            } => self.unique(|kind| matches!(kind, "method" | "protocol_method"), name),
        }
    }

    fn name(&self, name: &str) -> Option<Target> {
        let here = &self.files[0];
        let entry =
            here.document.entries.iter().find(|entry| {
                entry.name == name && !matches!(entry.kind, "method" | "implementation")
            });
        if let Some(entry) = entry {
            return Some(self.entry(here, entry));
        }
        let mut imports = here.program.module_uses.iter();
        if let Some(import) = imports.find(|import| import.alias == name) {
            return self.import(import);
        }
        let mut members = here.document.entries.iter().flat_map(|entry| {
            let named = |member: &&Member| member.kind == "import" && member.name == name;
            entry.members.iter().filter(named).map(move |m| (entry, m))
        });
        let (entry, member) = members.next()?;
        members
            .next()
            .is_none()
            .then(|| self.member(here, entry, member))
    }

    /// The type a source name spells, here or in an imported module.
    fn owner(&self, name: &str) -> Option<(&File<'a>, &Entry)> {
        let here = &self.files[0];
        let typed = |entry: &&Entry| matches!(entry.kind, "record" | "variant" | "class");
        if let Some(entry) = here
            .document
            .entries
            .iter()
            .filter(typed)
            .find(|entry| entry.name == name)
        {
            return Some((here, entry));
        }
        let mut imports = here.program.module_uses.iter();
        let import = imports.find(|import| import.alias == name)?;
        let file = self.provider(import)?;
        let mut entries = file.document.entries.iter().filter(typed);
        Some((
            file,
            entries.find(|entry| entry.id == import.persistent_id)?,
        ))
    }

    /// The method that a value of a class has: its own, or the one of the
    /// nearest parent.
    fn method(&self, class: &str, name: &str) -> Option<Target> {
        let (file, mut class) = self.owner(class)?;
        for _ in 0..=file.program.types.len() {
            let owned = |fact: &doc::Fact| fact.label == "Owner" && fact.values.contains(&class.id);
            if let Some(method) = file.document.entries.iter().find(|entry| {
                entry.kind == "method" && entry.name == name && entry.facts.iter().any(owned)
            }) {
                return Some(self.entry(file, method));
            }
            let mut types = file.program.types.iter();
            let declared = types.find(|ty| ty.name == class.name)?;
            let Some(Type::Named { name: parent, .. }) = &declared.extends else {
                return None;
            };
            let mut entries = file.document.entries.iter();
            class = entries.find(|entry| entry.kind == "class" && entry.name == *parent)?;
        }
        None
    }

    /// The identity of the type or protocol under the cursor.
    pub(super) fn hierarchy_root(&self, offset: usize) -> Option<String> {
        let selection = self.select(offset)?;
        let here = &self.files[0];
        let entry = here.document.entries.iter().find(|entry| {
            matches!(entry.kind, "class" | "record" | "protocol")
                && (entry.location.start == selection.start
                    || matches!(&selection.reference, Reference::Name(name) if *name == entry.name)
                    || matches!(&selection.reference, Reference::Identity(id) if *id == entry.id))
        });
        if let Some(entry) = entry {
            return Some(entry.id.clone());
        }
        let mut imports = here.program.module_uses.iter();
        let import = imports.find(|import| match &selection.reference {
            Reference::Name(name) => *name == import.alias,
            Reference::Identity(id) => *id == import.persistent_id,
            _ => false,
        })?;
        Some(import.persistent_id.clone())
    }

    fn provider(&self, import: &ModuleUse) -> Option<&File<'a>> {
        self.files[1..]
            .iter()
            .find(|file| file.program.module == import.target_module)
    }

    fn import(&self, import: &ModuleUse) -> Option<Target> {
        if let Some(file) = self.provider(import) {
            return self.identity(file, &import.persistent_id);
        }
        let entry = super::super::help::library::library_entry(&import.persistent_id);
        // A package has no file here; the name comes from its import.
        let mut names = self.tokens.iter().rev().filter(|token| {
            import.span.start <= token.span.start
                && token.span.end <= import.span.end
                && matches!(&token.kind, TokenKind::Ident(name) if *name == import.alias)
        });
        let alias = names.next().filter(|_| entry.is_ok());
        Some(Target {
            location: alias.map(|token| self.files[0].at(token.span.start, token.span.end)),
            hover: fenced(&entry.unwrap_or_else(|_| {
                format!(
                    "@id(\"{}\") from {}",
                    import.persistent_id, import.target_module
                )
            })),
        })
    }

    fn identity(&self, file: &File<'a>, id: &str) -> Option<Target> {
        for entry in &file.document.entries {
            if entry.id == id {
                return Some(self.entry(file, entry));
            }
            let declared = |member: &&Member| member.kind != "binding" && member.id == id;
            if let Some(member) = entry.members.iter().find(declared) {
                return Some(self.member(file, entry, member));
            }
        }
        None
    }

    /// The only member with this name in reach. Two candidates, or an import
    /// whose module is not available, give no answer.
    fn unique(&self, kind: impl Fn(&str) -> bool, name: &str) -> Option<Target> {
        let here = &self.files[0];
        let mut imports = here.program.module_uses.iter();
        if imports.any(|import| self.provider(import).is_none()) {
            return None;
        }
        let mut found = None;
        for file in &self.files {
            for entry in &file.document.entries {
                if kind(entry.kind) && entry.name == name {
                    if found.is_some() {
                        return None;
                    }
                    found = Some(self.entry(file, entry));
                }
                for member in &entry.members {
                    if kind(member.kind) && member.name == name {
                        if found.is_some() {
                            return None;
                        }
                        found = Some(self.member(file, entry, member));
                    }
                }
            }
        }
        found
    }

    fn entry(&self, file: &File<'a>, entry: &Entry) -> Target {
        let mut hover = fenced(&entry.signature);
        if !entry.description.is_empty() {
            hover.push_str("\n\n");
            hover.push_str(&entry.description.join("\n"));
        }
        if !entry.persistent {
            hover.push_str("\n\nNo persistent `@id`.");
        }
        Target {
            location: Some(file.at(entry.location.start, entry.location.end)),
            hover,
        }
    }

    fn member(&self, file: &File<'a>, entry: &Entry, member: &Member) -> Target {
        let id = if member.persistent {
            format!("@id(\"{}\")\n", member.id)
        } else {
            String::new()
        };
        let kind = member.kind.replace('_', " ");
        Target {
            location: Some(file.at(member.location.start, member.location.end)),
            hover: format!(
                "{}\n\n{kind} of {} `{}`",
                fenced(&format!("{id}{}", member.text)),
                entry.kind,
                entry.name
            ),
        }
    }

    pub(super) fn symbols(&self) -> Value {
        let file = &self.files[0];
        let mut rows = Vec::new();
        for entry in &file.document.entries {
            let (start, end) = (entry.location.start, entry.location.end);
            let span = extent(&file.program, start).unwrap_or((start, end));
            let mut children: Vec<_> = entry
                .members
                .iter()
                .map(|member| {
                    let name = (member.location.start, member.location.end);
                    symbol(file, &member.name, &member.id, member.kind, name, name)
                })
                .collect();
            if entry.kind == "class" {
                let owned = |method: &&Entry| {
                    method.kind == "method"
                        && method
                            .facts
                            .iter()
                            .any(|fact| fact.label == "Owner" && fact.values.contains(&entry.id))
                };
                for method in file.document.entries.iter().filter(owned) {
                    let name = (method.location.start, method.location.end);
                    let span = extent(&file.program, name.0).unwrap_or(name);
                    children.push(symbol(file, &method.name, &method.id, "method", span, name));
                }
            }
            if entry.kind == "method" {
                continue;
            }
            let mut row = symbol(file, &entry.name, &entry.id, entry.kind, span, (start, end));
            row["children"] = json!(children);
            rows.push((start, row));
        }
        rows.sort_by_key(|(start, _)| *start);
        rows.into_iter().map(|(_, row)| row).collect()
    }
}

/// A field of a record or class, or of one case of a variant. Case fields
/// follow their case in the member list.
fn field<'e>(entry: &'e Entry, case: Option<&str>, name: &str) -> Option<&'e Member> {
    let Some(case) = case else {
        let mut members = entry.members.iter();
        return members.find(|member| member.kind == "field" && member.name == name);
    };
    entry
        .members
        .iter()
        .skip_while(|member| member.kind != "case" || member.name != case)
        .skip(1)
        .take_while(|member| member.kind == "case_field")
        .find(|member| member.name == name)
}

/// The full range of the declaration whose name starts at `name`.
pub(super) fn extent(program: &Program, name: usize) -> Option<(usize, usize)> {
    let functions = program.functions.iter().map(|f| (f.name_span, f.span));
    let types = program.types.iter().flat_map(|ty| {
        let methods = match &ty.kind {
            TypeDeclarationKind::Class { methods, .. } => methods.as_slice(),
            _ => &[],
        };
        std::iter::once((ty.name_span, ty.span))
            .chain(methods.iter().map(|method| (method.name_span, method.span)))
    });
    let interfaces = program.interfaces.iter().map(|i| (i.name_span, i.span));
    let protocols = program.protocols.iter().map(|p| (p.name_span, p.span));
    functions
        .chain(types)
        .chain(interfaces)
        .chain(protocols)
        .find(|(at, _): &(Span, Span)| at.start == name)
        .map(|(at, whole)| (whole.start.min(at.start), whole.end.max(at.end)))
}

fn symbol(
    file: &File<'_>,
    name: &str,
    id: &str,
    kind: &str,
    span: (usize, usize),
    selection: (usize, usize),
) -> Value {
    let kind = match kind {
        "class" => 5,
        "method" | "protocol_method" => 6,
        "field" | "case_field" => 8,
        "variant" => 10,
        "interface" | "protocol" | "session_protocol" => 11,
        "function" | "import" => 12,
        "case" => 22,
        "record" | "resource" => 23,
        _ => 19,
    };
    json!({
        "name": name, "detail": id, "kind": kind,
        "range": text::range(file.text, span.0, span.1),
        "selectionRange": text::range(file.text, selection.0, selection.1),
    })
}

/// A code block whose fence is longer than any run of backquotes inside.
fn fenced(code: &str) -> String {
    let mut fence = String::from("```");
    while code.contains(&fence) {
        fence.push('`');
    }
    format!("{fence}semaprax\n{}\n{fence}", code.trim_end())
}

/// One edit to canonical source, no edit when the source is canonical, and
/// `None` while it has a syntax error.
pub(super) fn format(uri: &str, source: &str) -> Option<Value> {
    let canonical = super::super::fmt::formatted_at(source, &label(uri)).ok()?;
    if canonical == source {
        return Some(json!([]));
    }
    let (start, end, replacement) = super::super::fmt::editor_edit(source, &canonical);
    Some(json!([{"range": text::range(source, start, end), "newText": replacement}]))
}
