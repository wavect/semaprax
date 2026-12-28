//! Token navigation for declared Project sources. The retained per-module
//! HIR includes providers outside the executable entry and test closures.
//! Source tokens supply positions only. No path in a selector is opened.
use super::semantic_query::{capacity, invalid};
use super::{ProjectRevision, ProjectSource};
use crate::ast::loop_invariants::{check as loop_check, Step};
use crate::ast::{ModuleUseKind, Span};
use crate::diagnostic::Diagnostic;
use crate::hir::{self, ResolvedExprKind};
use crate::lexer::{Token, TokenKind};
use crate::workspace_graph::{is_language_operation, WorkspaceGraphProjectionModule};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

pub mod editor;
mod locals;
mod members;
mod nominal;

pub const MAX_BYTES: usize = 1 << 20;
const SCHEMA: &str = "semaprax.project-references.v1";
const MAX_ID: usize = 256;
const MAX_FUNCTIONS: usize = 4096;
const MAX_SITES: usize = 65_536;
type Result<T> = std::result::Result<T, Vec<Diagnostic>>;

pub enum Selector {
    Id(String),
    At { path: String, offset: usize },
}

struct Site<'a> {
    source: &'a ProjectSource,
    target: String,
    kind: &'static str,
    span: Span,
    call: Option<(String, &'static str)>,
    /// The declaration around a use of a type, and whether `{ name }` stands
    /// for both a field and a local value.
    used: Option<(String, bool)>,
}

impl<'a> Site<'a> {
    fn new(source: &'a ProjectSource, target: &str, kind: &'static str, span: Span) -> Self {
        Self {
            source,
            target: target.to_owned(),
            kind,
            span,
            call: None,
            used: None,
        }
    }

    fn row(&self) -> Value {
        let span = self.span;
        let mut row = json!({"path":self.source.path(), "source_digest":self.source.source_digest(),
            "kind":self.kind, "start":span.start, "end":span.end, "line":span.line, "column":span.column,
            "text":&self.source.source()[span.start..span.end]});
        if let Some((caller, context)) = &self.call {
            row["caller"] = json!(caller);
            row["context"] = json!(context);
        }
        if let Some((owner, shorthand)) = &self.used {
            row["owner"] = json!(owner);
            if *shorthand {
                row["shorthand"] = json!(true);
            }
        }
        row
    }
}

fn ident(token: &Token, expected: &str) -> bool {
    matches!(&token.kind, TokenKind::Ident(name) if name == expected)
}

fn literal(token: &Token, expected: &str) -> bool {
    matches!(&token.kind, TokenKind::String(id) if id == expected)
}

/// A declared function or generic template. An instance repeats the calls of its
/// template at the same source positions, so no instance is a site of its own.
struct Callable<'a> {
    id: &'a str,
    name: &'a str,
    span: Span,
    body: &'a hir::ResolvedExpr,
    requires: &'a [hir::ResolvedExpr],
    ensures: &'a [hir::ResolvedExpr],
}

fn callable(function: &hir::ResolvedFunction) -> Callable<'_> {
    Callable {
        id: function.id.as_str(),
        name: &function.name,
        span: function.span,
        body: &function.body,
        requires: &function.requires,
        ensures: &function.ensures,
    }
}

fn template(template: &hir::ResolvedFunctionTemplate) -> Callable<'_> {
    Callable {
        id: template.id.as_str(),
        name: &template.name,
        span: template.span,
        body: &template.body,
        requires: &template.requires,
        ensures: &template.ensures,
    }
}

fn callables(module: &WorkspaceGraphProjectionModule) -> impl Iterator<Item = Callable<'_>> {
    let functions = module.functions().iter().map(callable);
    let functions = functions.chain(module.function_templates().iter().map(template));
    // No source spells the check of a loop invariant.
    functions.filter(|function| loop_check(function.id).is_none())
}

/// The invariant clauses of each record, with the record as the caller.
fn clauses(module: &WorkspaceGraphProjectionModule) -> impl Iterator<Item = Callable<'_>> {
    let records = module.record_invariants();
    records.map(|(id, clauses)| Callable {
        id,
        ..callable(clauses)
    })
}

impl ProjectRevision {
    /// Caller and callee of every resolved call and function reference in the
    /// bodies and contracts of the checked modules, each pair once. The caller
    /// of a call in an invariant clause is the record.
    pub(crate) fn checked_calls(&self) -> BTreeSet<(&str, &str)> {
        let mut calls = BTreeSet::new();
        for module in self.semantic.image_modules() {
            for f in callables(module).chain(clauses(module)) {
                let caller = f.id;
                for root in f
                    .requires
                    .iter()
                    .chain(std::iter::once(f.body))
                    .chain(f.ensures)
                {
                    hir::visit_resolved_calls(root, &mut |callee, _, _| {
                        if loop_check(callee.as_str()).is_none() {
                            calls.insert((caller, callee.as_str()));
                        }
                    });
                }
            }
        }
        calls
    }
}

struct Inventory<'a> {
    sites: Vec<Site<'a>>,
    /// The Project also has methods, invariants or law sources of its own.
    members: bool,
    /// The records whose invariant clauses use a function.
    records: Vec<Record<'a>>,
}

/// A caller that is no function: the ranges of its name and of its text.
struct Record<'a> {
    source: &'a ProjectSource,
    id: String,
    name: Span,
    whole: Span,
}

/// The function sites of the Project. A dependency is read only: its functions
/// have their declaration sites, and no source of it is searched for calls.
fn inventory(revision: &ProjectRevision) -> Option<Inventory<'_>> {
    let modules = revision.semantic.image_modules();
    // A law source has no module: its laws are no declarations of a program.
    let is_law = |schema: &str| schema == members::LAW_SCHEMA;
    let retained = modules
        .iter()
        .filter(|module| !is_law(module.source_graph_schema()))
        .count();
    let authored = revision
        .sources()
        .iter()
        .filter(|source| !is_law(source.source_graph_schema()))
        .count();
    if retained != authored {
        return None;
    }
    let own = |path: &str| revision.manifest().sources().iter().any(|p| p == path);
    let mut owners = BTreeMap::new();
    for module in modules {
        for f in callables(module) {
            if owners.len() >= MAX_FUNCTIONS
                || f.id.is_empty()
                || f.id.len() > MAX_ID
                || f.name.len() > 128
                || owners
                    .insert(f.id, (module.path(), module.module(), f.name))
                    .is_some()
            {
                return None;
            }
        }
    }

    let records = modules
        .iter()
        .flat_map(|module| module.types().iter())
        .map(|declaration| declaration.id.as_str())
        .collect::<BTreeSet<_>>();
    // The check that the compiler puts around a record with invariants.
    let is_check = |id: &str| {
        !owners.contains_key(id)
            && id
                .strip_suffix("#check")
                .is_some_and(|record| records.contains(record))
    };

    let mut has_members = false;
    let mut callers = Vec::new();
    let mut sites = Vec::new();
    let mut seen = BTreeSet::new();
    for source in revision.sources() {
        if is_law(source.source_graph_schema()) {
            has_members = true;
            let laws = crate::native_law_source::parse(source.source(), source.path()).ok()?;
            let tokens = crate::lexer::lex(source.source(), source.path()).ok()?;
            for (subject, law, span) in members::law_subjects(&laws, &tokens)? {
                if !owners.contains_key(subject) || sites.len() >= MAX_SITES {
                    return None;
                }
                sites.push(Site {
                    used: Some((law.to_owned(), false)),
                    ..Site::new(source, subject, "law_subject", span)
                });
            }
            continue;
        }
        let module = modules
            .iter()
            .find(|module| module.path() == source.path())?;
        if module.source_digest() != source.source_digest()
            || module.source_revision() != source.source_revision()
            || module.source_graph_schema() != source.source_graph_schema()
        {
            return None;
        }
        let (program, tokens) =
            crate::parse_with_tokens(source.source(), Path::new(source.path())).ok()?;
        let own_source = own(source.path());
        let declared = || program.functions.iter().chain(members::methods(&program));
        if program.module != module.module()
            || own_source
                && declared().count()
                    != module.functions().len() + module.function_templates().len()
        {
            return None;
        }
        has_members |= own_source
            && (members::methods(&program).next().is_some()
                || program.types.iter().any(|ty| !ty.invariants().is_empty()));
        let mut push = |target: &str,
                        kind: &'static str,
                        span: Span,
                        call: Option<(&str, &'static str)>| {
            if sites.len() >= MAX_SITES || span.start >= span.end || span.end - span.start > 1024 {
                return None;
            }
            source.source().get(span.start..span.end)?;
            sites.push(Site {
                call: call.map(|(caller, context)| (caller.to_owned(), context)),
                ..Site::new(source, target, kind, span)
            });
            Some(())
        };
        for f in declared() {
            let id = f.stable_id.as_str();
            if loop_check(id).is_some() {
                continue;
            }
            // The build drops the unused functions of a dependency.
            if !own_source && !owners.contains_key(id) {
                continue;
            }
            let &(path, _, name) = owners.get(id)?;
            if path != source.path()
                || !f.explicit_id
                || name != f.name
                || !seen.insert(f.stable_id.clone())
            {
                return None;
            }
            let at = tokens
                .binary_search_by_key(&f.name_span.start, |t| t.span.start)
                .ok()?;
            // The parser already admitted @id("...") fn name. Require its
            // precise literal token, even with comments or escaped contents.
            let attribute = tokens.get(at.checked_sub(3)?)?;
            if !literal(attribute, id)
                || !ident(&tokens[at], name)
                || tokens[at].span != f.name_span
            {
                return None;
            }
            push(id, "declaration_id", attribute.span, None)?;
            push(id, "declaration", f.name_span, None)?;
        }
        if !own_source {
            continue;
        }
        for agent in &program.agents {
            let operations = agent
                .operations
                .iter()
                .filter(|operation| operation.embedded_function_index.is_none())
                .map(|operation| (operation.stable_id.as_str(), operation.span));
            let helper = agent
                .model_wait
                .iter()
                .map(|wait| (wait.helper_id.as_str(), wait.span));
            for (id, span) in operations.chain(helper) {
                // A model or effect operation has no function of its own.
                if !owners.contains_key(id) {
                    continue;
                }
                let at = tokens.partition_point(|t| t.span.start < span.start);
                let attribute = tokens
                    .get(at.checked_sub(3)?..at)?
                    .iter()
                    .find(|t| literal(t, id))?;
                push(id, "agent_id", attribute.span, None)?;
            }
        }
        let mut aliases = BTreeMap::new();
        for import in &program.module_uses {
            if import.kind != ModuleUseKind::Function {
                continue;
            }
            let id = import.persistent_id.as_str();
            let &(provider, owner, _) = owners.get(id)?;
            if owner != import.target_module
                || provider == source.path()
                || aliases.insert(id, import.alias.as_str()).is_some()
            {
                return None;
            }
            let start = tokens.partition_point(|t| t.span.start < import.span.start);
            let end = tokens.partition_point(|t| t.span.start < import.span.end);
            let clause = tokens.get(start..end)?;
            let id_token = clause.iter().find(|t| literal(t, id))?;
            let alias = clause
                .iter()
                .rev()
                .find(|t| matches!(t.kind, TokenKind::Ident(_)))?;
            if !ident(alias, &import.alias) {
                return None;
            }
            push(id, "import_id", id_token.span, None)?;
            push(id, "alias", alias.span, None)?;
        }
        let methods = members::methods(&program)
            .map(|method| method.stable_id.as_str())
            .collect::<BTreeSet<_>>();
        let method_calls = members::method_calls(&program);
        let mut records = BTreeSet::new();
        for f in callables(module).chain(clauses(module)) {
            let roots = std::iter::once((f.body, "body"))
                .chain(f.requires.iter().map(|e| (e, "requires")))
                .chain(f.ensures.iter().map(|e| (e, "ensures")));
            for (root, context) in roots {
                let mut pending = vec![root];
                while let Some(expr) = pending.pop() {
                    match &expr.kind {
                        // The clause is read once, by its check after a pass.
                        ResolvedExprKind::Call { callee, .. }
                            if loop_check(callee.as_str())
                                .is_some_and(|check| check.step == Step::Entry) =>
                        {
                            continue
                        }
                        ResolvedExprKind::Call { callee, .. }
                            if loop_check(callee.as_str()).is_some() => {}
                        ResolvedExprKind::Call { callee, .. }
                            if !owners.contains_key(callee.as_str())
                                && is_language_operation(callee.as_str())
                                || is_check(callee.as_str()) => {}
                        ResolvedExprKind::Call { callee, .. }
                        | ResolvedExprKind::FunctionReference { target: callee } => {
                            let kind = match &expr.kind {
                                ResolvedExprKind::Call { .. } => "call",
                                _ => "value",
                            };
                            let &(path, _, name) = owners.get(callee.as_str())?;
                            // A method has its own name in every source.
                            let method =
                                method_calls.get(&(expr.span.start, expr.span.end)).copied();
                            let spelling = if method.is_some() || path == source.path() {
                                name
                            } else {
                                *aliases.get(callee.as_str())?
                            };
                            if method.is_none() && methods.contains(callee.as_str()) {
                                return None;
                            }
                            let start = method.unwrap_or(expr.span).start;
                            let at = tokens.binary_search_by_key(&start, |t| t.span.start).ok()?;
                            let token = &tokens[at];
                            if !ident(token, spelling) || token.span.end > expr.span.end {
                                return None;
                            }
                            push(callee.as_str(), kind, token.span, Some((f.id, context)))?;
                            if !owners.contains_key(f.id) {
                                records.insert(f.id);
                            }
                        }
                        // The children of a closure are its captures only.
                        ResolvedExprKind::Closure { body, .. } => pending.push(body),
                        _ => {}
                    }
                    hir::push_resolved_expression_children_in_authored_order(expr, &mut pending);
                }
            }
        }
        for record in &program.types {
            if let (true, Some(clause)) = (
                records.contains(record.stable_id.as_str()),
                record.invariants().last(),
            ) {
                callers.push(Record {
                    source,
                    id: record.stable_id.clone(),
                    name: record.name_span,
                    whole: record.span.merge(clause.span),
                });
            }
        }
    }
    sites.sort_unstable_by_key(|s| (s.source.path(), s.span.start));
    let own_functions = owners.values().filter(|(path, _, _)| own(path)).count();
    if seen.iter().filter(|id| own(owners[id.as_str()].0)).count() != own_functions
        || sites
            .windows(2)
            .any(|p| p[0].source.path() == p[1].source.path() && p[0].span.end > p[1].span.start)
    {
        return None;
    }
    Some(Inventory {
        sites,
        members: has_members,
        records: callers,
    })
}

/// Editor projection in lexical Project source path order. A Project with class
/// methods, invariants or law sources also has `records`, the records whose
/// invariant clauses call a function, an `owner` for each method, and the
/// subjects of law contracts in `identities`.
pub fn editor_index(revision: &ProjectRevision) -> Option<Value> {
    editor_snapshot_index(revision, false, false)
}

// Serialize borrowed rows into a counting writer before retaining any JSON.
// An unchanged reply validates all of the same rows but retains none of them.
#[derive(serde::Serialize)]
#[serde(untagged)]
enum EditorRow<'a> {
    Declaration {
        doc: usize,
        id: &'a str,
        name: &'a str,
        start: usize,
        end: usize,
        name_start: usize,
        name_end: usize,
        /// The class of a method.
        #[serde(skip_serializing_if = "Option::is_none")]
        owner: Option<&'a str>,
    },
    Identity {
        doc: usize,
        kind: &'a str,
        target: &'a str,
        start: usize,
        end: usize,
    },
    Alias {
        doc: usize,
        target: &'a str,
        name: &'a str,
        start: usize,
        end: usize,
    },
    Call {
        doc: usize,
        target: &'a str,
        caller: &'a str,
        name: &'a str,
        start: usize,
        end: usize,
    },
}

/// The wide editor has a separate 4 MiB complete index allowance. v1 keeps
/// its original 1 MiB sum of row sizes, independent of the report cap.
pub fn editor_snapshot_index(
    revision: &ProjectRevision,
    wide: bool,
    unchanged: bool,
) -> Option<Value> {
    editor_index_with_contracts(revision, wide, unchanged, false)
}

/// Optionally include a parallel, compiler-owned contract inventory. Both
/// profiles charge the clause records against the same index budget.
pub fn editor_index_with_contracts(
    revision: &ProjectRevision,
    wide: bool,
    unchanged: bool,
    contracts: bool,
) -> Option<Value> {
    revision.check().ok()?;
    // An editor shows the sources of the manifest, not those of a dependency.
    let mut paths: Vec<_> = revision
        .manifest()
        .sources()
        .iter()
        .map(String::as_str)
        .collect();
    paths.sort_unstable();
    let mut spans = BTreeMap::new();
    for module in revision.semantic.image_modules() {
        if paths.binary_search(&module.path()).is_err() {
            continue;
        }
        for f in callables(module) {
            if spans.len() >= MAX_FUNCTIONS || spans.insert(f.id, f).is_some() {
                return None;
            }
        }
    }
    const KEYS: [&str; 4] = ["functions", "imports", "identities", "calls"];
    let mut counts = [0usize; 4];
    let mut arrays: [Vec<Value>; 4] = Default::default();
    let mut remaining = if wide {
        (4usize << 20) - r#"{"functions":[],"imports":[],"identities":[],"calls":[]}"#.len()
    } else {
        MAX_BYTES
    };
    let mut headers = Vec::new();
    if contracts && wide {
        remaining = remaining.checked_sub(r#","contracts":[]"#.len())?;
    }
    let own = spans.keys().copied().collect::<BTreeSet<&str>>();
    let mut inventory = inventory(revision)?;
    let members = inventory.members;
    let mut owners = BTreeMap::new();
    if members {
        if wide {
            remaining = remaining.checked_sub(r#","records":[]"#.len())?;
        }
        let records = &mut inventory.records;
        records.sort_unstable_by_key(|record| (record.source.path(), record.whole.start));
        for module in revision.semantic.image_modules() {
            for class in module.types().iter() {
                if let hir::ResolvedTypeDeclarationKind::Class { methods, .. } = &class.kind {
                    owners.extend(methods.iter().map(|m| (m.as_str(), class.id.as_str())));
                }
            }
        }
    }
    let mut records = Vec::new();
    for record in &inventory.records {
        let doc = paths.binary_search(&record.source.path()).ok()?;
        let name = record
            .source
            .source()
            .get(record.name.start..record.name.end)?;
        let row = json!({"doc":doc,"id":record.id,"name":name,
            "start":record.whole.start,"end":record.whole.end,
            "name_start":record.name.start,"name_end":record.name.end});
        if wide && !records.is_empty() {
            remaining = remaining.checked_sub(1)?;
        }
        remaining -= super::bounded_json::serialized_len(&row, remaining, false)?;
        records.push(row);
    }
    for site in inventory.sites {
        if !own.contains(site.target.as_str()) {
            continue;
        }
        let doc = paths.binary_search(&site.source.path()).ok()?;
        let text = site.source.source();
        let (start, end) = (site.span.start, site.span.end);
        let name = text.get(start..end)?;
        let target = site.target.as_str();
        if target.chars().any(char::is_control) {
            return None;
        }
        let (slot, row) = match site.kind {
            "declaration_id" | "import_id" | "law_subject" => (
                2,
                EditorRow::Identity {
                    doc,
                    kind: site.kind,
                    target,
                    start,
                    end,
                },
            ),
            "declaration" => {
                let f = spans.remove(target)?;
                let span = f.span;
                if contracts {
                    let header_end = f.body.span.start;
                    if header_end < end
                        || header_end >= span.end
                        || text.as_bytes().get(header_end) != Some(&b'{')
                    {
                        return None;
                    }
                    let ranges = |expressions: &[hir::ResolvedExpr]| {
                        let mut previous = end;
                        expressions
                            .iter()
                            .map(|expr| {
                                let span = expr.span;
                                if span.start < previous
                                    || span.start >= span.end
                                    || span.end > header_end
                                {
                                    return None;
                                }
                                text.get(span.start..span.end)?;
                                previous = span.end;
                                Some([span.start, span.end])
                            })
                            .collect::<Option<Vec<_>>>()
                    };
                    let header = json!({"doc":doc,"id":target,"header_end":header_end,
                        "requires":ranges(f.requires)?,"ensures":ranges(f.ensures)?});
                    if wide && counts[0] != 0 {
                        remaining = remaining.checked_sub(1)?;
                    }
                    remaining -= super::bounded_json::serialized_len(&header, remaining, false)?;
                    if !unchanged {
                        headers.push(header);
                    }
                }
                if span.start > start || span.end < end || text.get(span.start..span.end).is_none()
                {
                    return None;
                }
                (
                    0,
                    EditorRow::Declaration {
                        doc,
                        id: target,
                        name,
                        start: span.start,
                        end: span.end,
                        name_start: start,
                        name_end: end,
                        owner: owners.get(target).copied(),
                    },
                )
            }
            "alias" if counts[1] < 4096 && name.len() <= 128 => (
                1,
                EditorRow::Alias {
                    doc,
                    target,
                    name,
                    start,
                    end,
                },
            ),
            "call" if counts[3] < 32768 && name.len() <= 128 => {
                let (caller, _) = site.call.as_ref()?;
                (
                    3,
                    EditorRow::Call {
                        doc,
                        target,
                        caller,
                        name,
                        start,
                        end,
                    },
                )
            }
            _ => return None,
        };
        if wide && counts[slot] != 0 {
            remaining = remaining.checked_sub(1)?;
        }
        let bytes = super::bounded_json::serialized_len(&row, remaining, false)?;
        remaining -= bytes;
        counts[slot] += 1;
        if !unchanged {
            arrays[slot].push(serde_json::to_value(row).ok()?);
        }
    }
    if !spans.is_empty() {
        return None;
    }
    if unchanged {
        return Some(Value::Null);
    }
    let mut out = json!({});
    for (key, rows) in KEYS.into_iter().zip(arrays) {
        out[key] = Value::Array(rows);
    }
    if members {
        out["records"] = Value::Array(records);
    }
    if contracts {
        out["contracts"] = Value::Array(headers);
    }
    Some(out)
}

fn cursor(revision: &ProjectRevision, selector: &Selector, id: &str, offset: usize) -> String {
    let selected = match selector {
        Selector::Id(_) => json!(["id", id]),
        Selector::At { path, offset } => json!(["at", path, offset]),
    };
    let binding = json!([
        SCHEMA,
        revision.project_revision(),
        revision.semantic_graph_digest(),
        selected,
        id,
        offset
    ]);
    format!(
        "{offset}.{}",
        crate::audit_capsule::sha256_digest(binding.to_string().as_bytes())
    )
}

/// The selected identity with its sites: a function first, then a type or one
/// of its members.
fn select<'a>(
    revision: &'a ProjectRevision,
    selector: &Selector,
) -> Result<(String, Vec<Site<'a>>)> {
    let target = |sites: &[Site]| {
        sites
            .iter()
            .find(|site| match selector {
                Selector::Id(id) => site.target == *id,
                Selector::At { path, offset } => {
                    site.source.path() == path
                        && (site.span.start..site.span.end).contains(offset)
                        && site.source.source().is_char_boundary(*offset)
                }
            })
            .map(|site| site.target.clone())
    };
    let functions = inventory(revision);
    let complete = functions.is_some();
    if let Some(Inventory { sites, .. }) = functions {
        if let Some(id) = target(&sites) {
            return Ok((id, sites));
        }
    }
    let sites = nominal::sites(revision, selector)?;
    if let Some(id) = target(&sites) {
        return Ok((id, sites));
    }
    Err(invalid(missing(selector, complete)))
}

/// Why no site was found. `complete` says whether every function has its sites.
fn missing(selector: &Selector, complete: bool) -> &'static str {
    match selector {
        _ if !complete => "project references require an exact declared-source inventory of functions with explicit identities whose calls all have a position",
        Selector::Id(_) => "project reference identity was not found",
        Selector::At { .. } => "position is outside a checked project reference",
    }
}

/// Whole-site pages only. A cursor is a public consistency check. The CLI
/// obtains and rechecks its ordinary authenticated Project on every request.
pub fn page(
    revision: &ProjectRevision,
    selector: &Selector,
    after: Option<&str>,
    maximum: usize,
) -> Result<String> {
    revision.check()?;
    if !(1..=MAX_BYTES).contains(&maximum) {
        return Err(capacity(
            "project reference byte limit is outside the supported range",
        ));
    }
    let (id, sites) = select(revision, selector)?;
    let id = id.as_str();
    let matching = sites
        .iter()
        .filter(|site| site.target == id)
        .collect::<Vec<_>>();
    let total = matching.len();
    let offset = match after {
        None => 0,
        Some(token) => token
            .split_once('.')
            .and_then(|(n, _)| n.parse::<usize>().ok())
            .filter(|&n| n > 0 && n < total && cursor(revision, selector, id, n) == token)
            .ok_or_else(|| {
                vec![Diagnostic::io(
                    "SPX-G533",
                    "invalid or stale project reference cursor",
                )]
            })?,
    };
    let mut report = json!({"schema":SCHEMA,"target":id,"project_revision":revision.project_revision(),
        "graph_digest":revision.semantic_graph_digest(),"offset":offset,"total":total,"next":null,"sites":[]});
    let mut spent = report.to_string().len() + 1;
    let mut rows = Vec::new();
    let mut best = 0;
    for site in &matching[offset..] {
        let row = site.row();
        spent += row.to_string().len() + usize::from(!rows.is_empty());
        if spent > maximum {
            break;
        }
        rows.push(row);
        let end = offset + rows.len();
        // Final null can be shorter than a continuation, so retain every
        // fitting prefix until even the minimum envelope would overflow.
        if end == total || spent + cursor(revision, selector, id, end).len() + 2 - 4 <= maximum {
            best = rows.len();
        }
    }
    if best == 0 {
        return Err(capacity(
            "project reference budget cannot fit one complete site and its envelope",
        ));
    }
    rows.truncate(best);
    if offset + best < total {
        report["next"] = json!(cursor(revision, selector, id, offset + best));
    }
    report["sites"] = Value::Array(rows);
    super::bounded_json::render(report, maximum, true)
        .ok_or_else(|| capacity("project reference page exceeds its byte limit"))
}
