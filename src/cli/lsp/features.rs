//! Hover, definition, symbols and formatting over one parsed document and the
//! project modules it imports. Declarations come from the documentation model.
use super::project::Source;
use super::text;
use semaprax::ast::{ModuleUse, ModuleUseKind, Program, Span, Type, TypeDeclarationKind};
use semaprax::doc::{self, Document, Entry, Member};
use semaprax::editor_sites::reference::{self, Reference, Selection};
use semaprax::lexer::{self, Token, TokenKind};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

mod header;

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

#[cfg(test)]
thread_local! {
    static METHOD_WORK: std::cell::Cell<(usize, usize)> = const { std::cell::Cell::new((0, 0)) };
    static FILE_WORK: std::cell::Cell<(usize, usize)> = const { std::cell::Cell::new((0, 0)) };
}

impl<'a> File<'a> {
    fn parse(uri: &'a str, text: &'a str) -> Option<Self> {
        Self::parse_if(uri, text, |_| true)
    }

    fn parse_if(uri: &'a str, text: &'a str, wanted: impl FnOnce(&str) -> bool) -> Option<Self> {
        #[cfg(test)]
        FILE_WORK.set((FILE_WORK.get().0 + 1, FILE_WORK.get().1));
        let (program, comments) = semaprax::parse_with_comments(text, label(uri)).ok()?;
        if !wanted(&program.module) {
            return None;
        }
        #[cfg(test)]
        FILE_WORK.set((FILE_WORK.get().0, FILE_WORK.get().1 + 1));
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
        Self::parse_sources(
            uri,
            text,
            project.iter().map(|s| (s.uri.as_str(), s.text.as_str())),
        )
    }

    fn parse_sources(
        uri: &'a str,
        text: &'a str,
        project: impl IntoIterator<Item = (&'a str, &'a str)>,
    ) -> Option<Self> {
        Self::parse_candidates(uri, text, project, header::unrelated)
    }

    fn parse_candidates(
        uri: &'a str,
        text: &'a str,
        project: impl IntoIterator<Item = (&'a str, &'a str)>,
        skip: impl Fn(&str, &BTreeSet<String>) -> bool,
    ) -> Option<Self> {
        let mut files = vec![File::parse(uri, text)?];
        let tokens = lexer::lex(text, LABEL).ok()?;
        let wanted: BTreeSet<_> = files[0]
            .program
            .module_uses
            .iter()
            .map(|w| w.target_module.clone())
            .collect();
        if !wanted.is_empty() {
            for (other, source) in project {
                // A qualified name may be split by whitespace or comments.
                // Discard unrelated programs before constructing their docs.
                if other == uri || skip(source, &wanted) {
                    continue;
                }
                if let Some(file) = File::parse_if(other, source, |name| wanted.contains(name)) {
                    files.push(file);
                }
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
        // A type error need not hide an unrelated method, but a duplicate
        // provider, alias, identity or method on the chosen path is ambiguous.
        fn bind<K: Ord, V>(table: &mut BTreeMap<K, Option<V>>, key: K, value: Option<V>) {
            table
                .entry(key)
                .and_modify(|slot| *slot = None)
                .or_insert(value);
        }

        // Only the current file and its direct providers are in scope. A
        // Project importing a derived class must import the ancestors too.
        let mut providers = BTreeMap::new();
        for (file, source) in self.files.iter().enumerate() {
            bind(&mut providers, source.program.module.as_str(), Some(file));
        }
        let mut names = BTreeMap::new();
        let mut types = BTreeMap::new();
        let mut methods = BTreeMap::new();
        for (file, source) in self.files.iter().enumerate() {
            for ty in &source.program.types {
                let key = (file, ty.stable_id.as_str());
                bind(&mut names, (file, ty.name.as_str()), Some(key));
                bind(&mut types, key, Some(ty));
            }
            for import in &source.program.module_uses {
                if import.kind == ModuleUseKind::Type {
                    let provider = providers
                        .get(import.target_module.as_str())
                        .copied()
                        .flatten();
                    let key = provider.map(|p| (p, import.persistent_id.as_str()));
                    bind(&mut names, (file, import.alias.as_str()), key);
                }
            }
            for entry in &source.document.entries {
                #[cfg(test)]
                METHOD_WORK.set((METHOD_WORK.get().0 + 1, METHOD_WORK.get().1));
                if entry.kind == "method" && entry.name == name {
                    for fact in entry.facts.iter().filter(|fact| fact.label == "Owner") {
                        for owner in &fact.values {
                            bind(&mut methods, (file, owner.as_str()), Some(entry));
                        }
                    }
                }
            }
        }

        let mut seen = BTreeSet::new();
        let mut key = names.get(&(0, class)).copied().flatten()?;
        loop {
            if !seen.insert(key) {
                return None;
            }
            #[cfg(test)]
            METHOD_WORK.set((METHOD_WORK.get().0, METHOD_WORK.get().1 + 1));
            let ty = types.get(&key).copied().flatten()?;
            if !matches!(ty.kind, TypeDeclarationKind::Class { .. }) {
                return None;
            }
            if let Some(method) = methods.get(&key) {
                return Some(self.entry(&self.files[key.0], (*method)?));
            }
            let Some(Type::Named { name: parent, .. }) = &ty.extends else {
                return None;
            };
            key = names.get(&(key.0, parent.as_str())).copied().flatten()?;
        }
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
        if let Some(exports) = file.program.exports.as_deref() {
            if exports.exposes(&entry.id) {
                hover.push_str("\n\nPublic in the package exports.");
            } else if !matches!(entry.kind, "method" | "implementation") {
                hover.push_str("\n\nPrivate to this package: other packages cannot import it.");
            }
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
        let index = Outline::new(file);
        let range = |start, end| index.positions.range(start, end);
        let mut rows = Vec::new();
        for entry in &file.document.entries {
            if entry.kind == "method" {
                continue;
            }
            let (start, end) = (entry.location.start, entry.location.end);
            let span = index.span((start, end));
            let mut children: Vec<_> = entry
                .members
                .iter()
                .map(|member| {
                    let name = (member.location.start, member.location.end);
                    symbol(range, &member.name, &member.id, member.kind, name, name)
                })
                .collect();
            if entry.kind == "class" {
                for method in index.methods.get(entry.id.as_str()).into_iter().flatten() {
                    let name = (method.location.start, method.location.end);
                    let span = index.span(name);
                    children.push(symbol(
                        range,
                        &method.name,
                        &method.id,
                        "method",
                        span,
                        name,
                    ));
                }
            }
            let mut row = symbol(
                range,
                &entry.name,
                &entry.id,
                entry.kind,
                span,
                (start, end),
            );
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

#[cfg(test)]
thread_local! {
    pub(super) static EXTENT_VISITS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The original single-lookup path for differential tests.
#[cfg(test)]
pub(super) fn extent(program: &Program, name: usize) -> Option<(usize, usize)> {
    extents(program).find_map(|(start, span)| (start == name).then_some(span))
}

/// Both the outline and standalone call hierarchy use the first declaration
/// at a name start. Store one key and two byte offsets per distinct start.
pub(super) fn extent_index(program: &Program) -> BTreeMap<usize, (usize, usize)> {
    let mut spans = BTreeMap::new();
    for (start, span) in extents(program) {
        spans.entry(start).or_insert(span);
    }
    spans
}

fn extents(program: &Program) -> impl Iterator<Item = (usize, (usize, usize))> + '_ {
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
        .map(|(at, whole): (Span, Span)| {
            #[cfg(test)]
            EXTENT_VISITS.set(EXTENT_VISITS.get() + 1);
            (at.start, (whole.start.min(at.start), whole.end.max(at.end)))
        })
}

/// One projection of one parsed version. Retain only the requested endpoints,
/// even on a document with a million empty lines.
struct Outline<'a> {
    spans: BTreeMap<usize, (usize, usize)>,
    methods: BTreeMap<&'a str, Vec<&'a Entry>>,
    positions: text::Ranges,
}

impl<'a> Outline<'a> {
    fn new(file: &'a File<'_>) -> Self {
        let mut index = Self {
            spans: extent_index(&file.program),
            methods: BTreeMap::new(),
            positions: text::Ranges::default(),
        };
        for entry in &file.document.entries {
            if entry.kind == "method" {
                for fact in entry.facts.iter().filter(|fact| fact.label == "Owner") {
                    for owner in &fact.values {
                        let group = index.methods.entry(owner.as_str()).or_default();
                        // Repeated owner facts still select the method only once.
                        if !group.last().is_some_and(|last| std::ptr::eq(*last, entry)) {
                            group.push(entry);
                        }
                    }
                }
            }
        }
        let spans = file.document.entries.iter().flat_map(|entry| {
            let name = (entry.location.start, entry.location.end);
            let members = entry
                .members
                .iter()
                .map(|m| (m.location.start, m.location.end));
            [name, index.span(name)].into_iter().chain(members)
        });
        index.positions = text::Ranges::new(file.text, spans);
        index
    }

    fn span(&self, name: (usize, usize)) -> (usize, usize) {
        self.spans.get(&name.0).copied().unwrap_or(name)
    }
}

fn symbol(
    range: impl Fn(usize, usize) -> Value,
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
        "range": range(span.0, span.1),
        "selectionRange": range(selection.0, selection.1),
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

#[test]
fn dense_imports_parse_each_candidate_once_and_document_only_providers() {
    use std::fmt::Write as _;
    let uri = "file:///app.spx";
    let provider = "file:///base.spx";
    for count in [1, 64] {
        let mut app = String::from("module family.app;\n");
        let mut base = String::from("module family // 🙂\r\n . base;\n");
        for i in 0..count {
            writeln!(
                app,
                "use function @id(\"math.f{i}\") from family.base as alias{i};"
            )
            .unwrap();
            writeln!(base, "@id(\"math.f{i}\") fn f{i}() -> i64 {{ {i} }}").unwrap();
        }
        app.push_str("@id(\"app.main\") fn main() -> i64 { alias0() }\n");
        FILE_WORK.set((0, 0));
        let module = Module::parse_sources(
            uri,
            &app,
            [
                (uri, app.as_str()),
                (
                    "file:///decoy.spx",
                    "module other; // family.base\n@id(\"other.f\") fn f() -> i64 { 0 }",
                ),
                ("file:///broken.spx", "module family.base; @"),
                (provider, base.as_str()),
            ],
        )
        .unwrap();
        assert_eq!(FILE_WORK.get(), (4, 2));
        assert_eq!(module.files.len(), 2);
        let offset = app.rfind("alias0").unwrap();
        let start = base.find("f0()").unwrap();
        assert_eq!(
            module.definition(offset),
            Some(json!({
                "uri": provider, "range": text::range(&base, start, start + 2)
            }))
        );
        assert!(module.hover(offset).unwrap()["contents"]["value"]
            .as_str()
            .unwrap()
            .contains("fn f0"));
    }
    FILE_WORK.set((0, 0));
    Module::parse_sources(
        uri,
        "module app; fn main() -> i64 { 0 }",
        [(provider, "module other;")],
    )
    .unwrap();
    assert_eq!(FILE_WORK.get(), (1, 1));
}

#[test]
fn inherited_method_indexes_once_and_visits_each_ancestor_once() {
    use std::fmt::Write as _;
    let mut source = String::from(
        "module chain;\n@id(\"chain.c0\") class C0 {\n@id(\"chain.root\") fn read(self: C0) -> i64 { 7 }\n}\n",
    );
    for n in 1..64 {
        writeln!(source, "@id(\"chain.c{n}\") class C{n} : C{} {{}}", n - 1).unwrap();
    }
    source.push_str("@id(\"chain.main\") fn main() -> i64 { 0 }\n");
    FILE_WORK.set((0, 0));
    let module = Module::parse("file:///chain.spx", &source, &[]).unwrap();
    let entries = module.files[0].document.entries.len();
    let start = source.find("read(").unwrap();
    METHOD_WORK.set((0, 0));
    let target = module.method("C63", "read").unwrap();
    assert_eq!(target.location, Some(module.files[0].at(start, start + 4)));
    assert!(target.hover.contains("chain.root"));
    assert_eq!(METHOD_WORK.get(), (entries, 64));
    assert_eq!(FILE_WORK.get(), (1, 1));
}

#[test]
fn inherited_method_uses_declaring_aliases_and_refuses_stale_ambiguous_or_cyclic_links() {
    let app = r#"module app;
use type @id("mid.child") from mid as Child;
use type @id("base.root") from base as Direct;
@id("app.main") fn main() -> i64 { 0 }
"#;
    let mid = r#"module mid;
use type @id("base.root") from base as Parent;
@id("mid.child") class Leaf : Parent {
    @id("mid.child.speak") fn speak(self: Leaf) -> i64 { 2 }
}
@id("mid.helper") fn helper() -> i64 { 0 }
"#;
    let base = r#"module base;
@id("base.root") class Root {
    @id("base.read") fn read(self: Root) -> i64 { 1 }
    @id("base.speak") fn speak(self: Root) -> i64 { 1 }
}
@id("base.helper") fn helper() -> i64 { 0 }
"#;
    let providers = [("file:///mid.spx", mid), ("file:///base.spx", base)];
    fn lookup<'a>(
        source: &'a str,
        providers: &[(&'a str, &'a str)],
        method: &str,
    ) -> Option<Target> {
        Module::parse_sources("file:///app.spx", source, providers.iter().copied())
            .unwrap()
            .method("Child", method)
    }
    assert!(lookup(app, &providers, "read")
        .unwrap()
        .hover
        .contains("base.read"));
    assert!(lookup(app, &providers, "speak")
        .unwrap()
        .hover
        .contains("mid.child.speak"));
    let stale = mid.replace("base.root", "base.old");
    assert!(lookup(app, &[("file:///mid.spx", &stale), providers[1]], "read").is_none());
    let duplicate = [providers[0], providers[1], ("file:///second.spx", base)];
    assert!(lookup(app, &duplicate, "read").is_none());
    let indirect = app.replace("use type @id(\"base.root\") from base as Direct;", "");
    assert!(lookup(&indirect, &providers, "read").is_none());

    let cycle = r#"module base;
use type @id("mid.child") from mid as Back;
@id("base.root") class Root : Back {}
@id("cycle.helper") fn helper() -> i64 { 0 }
"#;
    METHOD_WORK.set((0, 0));
    assert!(lookup(app, &[providers[0], ("file:///base.spx", cycle)], "read").is_none());
    assert_eq!(METHOD_WORK.get().1, 2);
}

#[cfg(test)]
mod outline_tests {
    use super::*;

    // Original projection, with independent prefix scans and per-entry searches.
    fn previous(file: &File<'_>) -> (Value, usize, usize) {
        let prefixes = std::cell::Cell::new(0);
        let range = |start: usize, end: usize| {
            prefixes.set(prefixes.get() + start + end.max(start));
            text::range(file.text, start, end)
        };
        let mut probes = 0;
        let mut first = |name| {
            extents(&file.program)
                .inspect(|_| probes += 1)
                .find_map(|(start, span)| (start == name).then_some(span))
        };
        let mut rows = Vec::new();
        for entry in &file.document.entries {
            let (start, end) = (entry.location.start, entry.location.end);
            let span = first(start).unwrap_or((start, end));
            let mut children: Vec<_> = entry
                .members
                .iter()
                .map(|member| {
                    let name = (member.location.start, member.location.end);
                    symbol(range, &member.name, &member.id, member.kind, name, name)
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
                    let span = first(name.0).unwrap_or(name);
                    children.push(symbol(
                        range,
                        &method.name,
                        &method.id,
                        "method",
                        span,
                        name,
                    ));
                }
            }
            if entry.kind == "method" {
                continue;
            }
            let mut row = symbol(
                range,
                &entry.name,
                &entry.id,
                entry.kind,
                span,
                (start, end),
            );
            row["children"] = json!(children);
            rows.push((start, row));
        }
        rows.sort_by_key(|(start, _)| *start);
        let result = rows.into_iter().map(|(_, row)| row).collect();
        (result, probes, prefixes.get())
    }

    #[test]
    fn outline_indexes_match_all_byte_boundaries_and_first_extent() {
        let source = "module lab;\r\nfn a() -> i64 { 1 }\rfn b() -> i64 { 2 }\n// é🙂";
        let mut file = File::parse(LABEL, source).unwrap();
        let first = file.program.functions[0].name_span;
        file.program.functions[1].name_span = first;
        let mut index = Outline::new(&file);
        assert_eq!(
            index.spans[&first.start],
            extent(&file.program, first.start).unwrap()
        );
        index.positions =
            text::Ranges::new(source, (0..=source.len() + 1).map(|byte| (byte, byte)));
        for byte in 0..=source.len() + 1 {
            assert_eq!(index.positions.range(byte, 0), text::range(source, byte, 0));
        }
    }

    #[test]
    fn outline_indexes_preserve_method_order_and_ownership() {
        let source = r#"module lab;
@id("lab.a")
class A {
    @id("a.x") x: i64,
    @id("a.second") fn second(self: A) -> i64 { 2 }
    @id("a.first") fn first(self: A) -> i64 { 1 }
}
@id("lab.b")
class B {
    @id("b.x") x: i64,
    @id("b.first") fn first(self: B) -> i64 { 3 }
}
@id("lab.main") fn main() -> i64 { 0 }
"#;
        let module = Module::parse(LABEL, source, &[]).unwrap();
        let actual = module.symbols();
        assert_eq!(actual[0]["children"][1]["detail"], "a.second");
        assert_eq!(actual[0]["children"][2]["detail"], "a.first");
        assert_eq!(actual[1]["children"][1]["detail"], "b.first");
        assert_eq!(actual.to_string(), previous(&module.files[0]).0.to_string());
    }

    #[test]
    fn outline_indexes_scan_each_prefix_once() {
        use std::fmt::Write;
        for count in [1usize, 16, 128, 512] {
            let mut source = String::from("module lab;\r\n");
            for i in 0..count {
                let newline = ["\r", "\n", "\r\n"][i % 3];
                write!(
                    source,
                    "@id(\"lab.f{i}\") fn f{i}() -> i64 {{ string_len(\"é🙂\") }}{newline}"
                )
                .unwrap();
            }
            let module = Module::parse(LABEL, &source, &[]).unwrap();
            let file = &module.files[0];
            let (before, probes, prefixes) = previous(file);
            let after = module.symbols();
            assert_eq!(after.as_array().unwrap().len(), count);
            assert_eq!(after.to_string(), before.to_string());
            EXTENT_VISITS.set(0);
            let index = Outline::new(file);
            assert_eq!(probes, count * (count + 1) / 2);
            assert_eq!(EXTENT_VISITS.get(), count);
            assert_eq!(index.positions.len(), 4 * count);
            assert_eq!(index.positions.scanned_bytes(), source.trim_end().len());
            assert!(prefixes > count * index.positions.scanned_bytes());
            eprintln!(
                "{count} functions: extent visits {probes} -> {}, endpoint prefix bytes \
                 {prefixes} -> {} (excludes line lookahead, tree operations and JSON)",
                EXTENT_VISITS.get(),
                index.positions.scanned_bytes()
            );
        }
    }
}
