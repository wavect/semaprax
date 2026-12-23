//! Token navigation for declared Project sources. The retained per-module
//! HIR includes providers outside the executable entry and test closures.
//! Source tokens supply positions only. No path in a selector is opened.
use super::semantic_query::{capacity, invalid};
use super::{ProjectRevision, ProjectSource};
use crate::ast::{ModuleUseKind, Span};
use crate::diagnostic::Diagnostic;
use crate::hir::{self, ResolvedExprKind};
use crate::lexer::{Token, TokenKind};
use crate::workspace_graph::WorkspaceGraphProjectionModule;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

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
}

impl Site<'_> {
    fn row(&self) -> Value {
        let span = self.span;
        let mut row = json!({"path":self.source.path(), "source_digest":self.source.source_digest(),
            "kind":self.kind, "start":span.start, "end":span.end, "line":span.line, "column":span.column,
            "text":&self.source.source()[span.start..span.end]});
        if let Some((caller, context)) = &self.call {
            row["caller"] = json!(caller);
            row["context"] = json!(context);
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

fn callables(module: &WorkspaceGraphProjectionModule) -> impl Iterator<Item = Callable<'_>> {
    let functions = module.functions().iter().map(|f| Callable {
        id: f.id.as_str(),
        name: &f.name,
        span: f.span,
        body: &f.body,
        requires: &f.requires,
        ensures: &f.ensures,
    });
    let templates = module.function_templates().iter().map(|f| Callable {
        id: f.id.as_str(),
        name: &f.name,
        span: f.span,
        body: &f.body,
        requires: &f.requires,
        ensures: &f.ensures,
    });
    functions.chain(templates)
}

/// Whether the compiler declares this callee. No Project source does, so a call
/// of it is not a reference; its arguments may have some. The command
/// operations include clock, process, environment, file and network ones.
fn is_language_operation(id: &str) -> bool {
    crate::string_ops::by_id(id).is_some()
        || crate::str_ops::by_id(id).is_some()
        || crate::byte_ops::by_id(id).is_some()
        || crate::vec_ops::by_id(id).is_some()
        || crate::box_ops::by_id(id).is_some()
        || crate::map_ops::by_id(id).is_some()
        || crate::list_ops::by_id(id).is_some()
        || crate::iterator_ops::by_id(id).is_some()
        || crate::host_io_ops::by_id(id).is_some()
        || crate::command_io_ops::by_id(id).is_some()
        || crate::stdin_stream_ops::pure_by_id(id).is_some()
}

fn inventory(revision: &ProjectRevision) -> Option<Vec<Site<'_>>> {
    let modules = revision.semantic.image_modules();
    if modules.len() != revision.sources().len()
        || modules.len() != revision.manifest().sources().len()
    {
        return None;
    }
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

    let mut sites = Vec::new();
    let mut seen = BTreeSet::new();
    for source in revision.sources() {
        let module = modules
            .iter()
            .find(|module| module.path() == source.path())?;
        if module.source_digest() != source.source_digest()
            || module.source_revision() != source.source_revision()
            || module.source_graph_schema() != source.source_graph_schema()
            || !revision
                .manifest()
                .sources()
                .iter()
                .any(|path| path == source.path())
        {
            return None;
        }
        let (program, tokens) =
            crate::parse_with_tokens(source.source(), Path::new(source.path())).ok()?;
        if program.module != module.module()
            || program.functions.len()
                != module.functions().len() + module.function_templates().len()
            || !program.agents.is_empty()
            || program.types.iter().any(|ty| !ty.invariants().is_empty())
        {
            return None;
        }
        let mut push = |target: &str,
                        kind: &'static str,
                        span: Span,
                        call: Option<(&str, &'static str)>| {
            if sites.len() >= MAX_SITES || span.start >= span.end || span.end - span.start > 1024 {
                return None;
            }
            source.source().get(span.start..span.end)?;
            sites.push(Site {
                source,
                target: target.to_owned(),
                kind,
                span,
                call: call.map(|(caller, context)| (caller.to_owned(), context)),
            });
            Some(())
        };
        for f in &program.functions {
            let id = f.stable_id.as_str();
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
        for f in callables(module) {
            let roots = std::iter::once((f.body, "body"))
                .chain(f.requires.iter().map(|e| (e, "requires")))
                .chain(f.ensures.iter().map(|e| (e, "ensures")));
            for (root, context) in roots {
                let mut pending = vec![root];
                while let Some(expr) = pending.pop() {
                    match &expr.kind {
                        ResolvedExprKind::Call { callee, .. }
                            if !owners.contains_key(callee.as_str())
                                && is_language_operation(callee.as_str()) => {}
                        ResolvedExprKind::Call { callee, .. } => {
                            let &(path, _, name) = owners.get(callee.as_str())?;
                            let spelling = if path == source.path() {
                                name
                            } else {
                                *aliases.get(callee.as_str())?
                            };
                            let at = tokens
                                .binary_search_by_key(&expr.span.start, |t| t.span.start)
                                .ok()?;
                            let token = &tokens[at];
                            if !ident(token, spelling) || token.span.end > expr.span.end {
                                return None;
                            }
                            push(callee.as_str(), "call", token.span, Some((f.id, context)))?;
                        }
                        ResolvedExprKind::FunctionReference { .. }
                        | ResolvedExprKind::Invoke { .. }
                        | ResolvedExprKind::Closure { .. } => return None,
                        _ => {}
                    }
                    hir::push_resolved_expression_children_in_authored_order(expr, &mut pending);
                }
            }
        }
    }
    sites.sort_unstable_by_key(|s| (s.source.path(), s.span.start));
    if seen.len() != owners.len()
        || sites
            .windows(2)
            .any(|p| p[0].source.path() == p[1].source.path() && p[0].span.end > p[1].span.start)
    {
        return None;
    }
    Some(sites)
}

/// Direct-function editor projection in lexical Project source path order.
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
    let mut paths: Vec<_> = revision.sources().iter().map(ProjectSource::path).collect();
    paths.sort_unstable();
    let mut spans = BTreeMap::new();
    for module in revision.semantic.image_modules() {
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
    for site in inventory(revision)? {
        let doc = paths.binary_search(&site.source.path()).ok()?;
        let text = site.source.source();
        let (start, end) = (site.span.start, site.span.end);
        let name = text.get(start..end)?;
        let target = site.target.as_str();
        if target.chars().any(char::is_control) {
            return None;
        }
        let (slot, row) = match site.kind {
            "declaration_id" | "import_id" => (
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
    let sites = inventory(revision).ok_or_else(||invalid("project references require an exact declared-source inventory of functions with explicit identities and direct calls"))?;
    let id = match selector {
        Selector::Id(id) => id.as_str(),
        Selector::At { path, offset } => sites
            .iter()
            .find(|site| {
                site.source.path() == path
                    && (site.span.start..site.span.end).contains(offset)
                    && site.source.source().is_char_boundary(*offset)
            })
            .map(|site| site.target.as_str())
            .ok_or_else(|| invalid("position is outside a checked project reference"))?,
    };
    let matching = sites
        .iter()
        .filter(|site| site.target == id)
        .collect::<Vec<_>>();
    if matching.is_empty() {
        return Err(invalid("project reference identity was not found"));
    }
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
