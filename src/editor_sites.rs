//! Checked one-shot navigation for explicit, standalone functions.
//! The lexer supplies name token boundaries. The HIR supplies call identities.
//! Free functions need ordinary semantic patch preflight. Method previews
//! independently resolve and compare both buffers without patch authority.

mod methods;
mod modules;
pub mod reference;
mod targets;
pub use modules::{module_review, modules};

use crate::ast::{Program, Span};
use crate::hir::{self, ResolvedExprKind};
use crate::lexer::{Token, TokenKind};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::Path;

const LABEL: &str = "editor.spx";
const MAX_CALLS: usize = 32768;
const MAX_INPUT: usize = 1024 * 1024;
const MAX_ID: usize = 256;

struct Site<'a> {
    caller: &'a str,
    target: &'a str,
    span: Span,
}

struct Index<'a> {
    functions: BTreeMap<&'a str, &'a crate::ast::Function>,
    methods: methods::Methods<'a>,
    calls: Vec<Site<'a>>,
}

fn name_token(tokens: &[Token], span: Span, name: &str) -> Option<Span> {
    let index = tokens
        .binary_search_by_key(&span.start, |t| t.span.start)
        .ok()?;
    let token = &tokens[index];
    (matches!(&token.kind, TokenKind::Ident(s) if s == name) && token.span.end <= span.end)
        .then_some(token.span)
}

fn index<'a>(program: &'a Program, tokens: &[Token]) -> Option<Index<'a>> {
    if !program.interfaces.is_empty()
        || !program.protocols.is_empty()
        || !program.implementations.is_empty()
        || !program.session_protocols.is_empty()
        || !program.agents.is_empty()
        || !program.module_uses.is_empty()
        || program.functions.len() > 4096
    {
        return None;
    }
    let mut declarations = program.functions.iter().collect::<Vec<_>>();
    let methods = methods::Methods::collect(program, &mut declarations)?;
    let mut functions = BTreeMap::new();
    for f in declarations {
        if !f.explicit_id
            || !f.type_parameters.is_empty()
            || f.stable_id.len() > MAX_ID
            || f.name.len() > 128
            || name_token(tokens, f.name_span, &f.name)?.end != f.name_span.end
            || functions.insert(f.stable_id.as_str(), f).is_some()
        {
            return None;
        }
    }
    let checked = hir::resolve(program).ok()?;
    if checked.functions.len() != functions.len()
        || !checked.function_templates.is_empty()
        || !checked.function_instances.is_empty()
    {
        return None;
    }
    let mut calls = Vec::new();
    for function in &checked.functions {
        let owner = *functions.get(function.id.as_str())?;
        let mut method_tokens = if methods.owners.is_empty() {
            BTreeMap::new()
        } else {
            methods::tokens(owner, tokens)?
        };
        let mut pending = vec![&function.body];
        pending.extend(&function.requires);
        pending.extend(&function.ensures);
        while let Some(expr) = pending.pop() {
            match &expr.kind {
                ResolvedExprKind::Call { callee, .. } => {
                    let target = *functions.get(callee.as_str())?;
                    if calls.len() >= MAX_CALLS {
                        return None;
                    }
                    let span = if methods.owners.contains_key(callee.as_str()) {
                        let method = method_tokens.remove(&(expr.span.start, expr.span.end))?;
                        name_token(tokens, method, &target.name)?
                    } else {
                        name_token(tokens, expr.span, &target.name)?
                    };
                    calls.push(Site {
                        caller: &owner.stable_id,
                        target: &target.stable_id,
                        span,
                    });
                }
                ResolvedExprKind::FunctionReference { .. }
                | ResolvedExprKind::Invoke { .. }
                | ResolvedExprKind::Closure { .. } => return None,
                _ => {}
            }
            hir::push_resolved_expression_children_in_authored_order(expr, &mut pending);
        }
        if !method_tokens.is_empty() {
            return None;
        }
    }
    calls.sort_unstable_by_key(|row| row.span.start);
    if calls.windows(2).any(|p| p[0].span.end > p[1].span.start) {
        return None;
    }
    Some(Index {
        functions,
        methods,
        calls,
    })
}

fn declaration(index: &Index<'_>, f: &crate::ast::Function) -> Value {
    let mut row =
        json!({"id":f.stable_id,"name":f.name,"start":f.name_span.start,"end":f.name_span.end});
    let id = f.stable_id.as_str();
    if let Some(owner) = index.methods.owners.get(id) {
        row["owner"] = json!(owner);
        row["renamable"] = json!(
            f.name != "main"
                && !id.is_empty()
                && !id.chars().any(|ch| ch.is_control() || ch.is_whitespace())
                && !index.methods.overrides.contains(id)
        );
    }
    row
}

fn site(row: &Site<'_>) -> Value {
    json!({"caller":row.caller,"target":row.target,"start":row.span.start,"end":row.span.end})
}

/// Maximum number of byte offsets in one checked navigation request.
pub const MAX_AT_OFFSETS: usize = 64;

struct Position<'a> {
    target: &'a crate::ast::Function,
    call: Option<&'a Site<'a>>,
}

fn with_positions<T>(
    source: &str,
    offsets: &[usize],
    project: impl FnOnce(&Index<'_>, Vec<Option<Position<'_>>>) -> Option<T>,
) -> Option<T> {
    if source.len() > MAX_INPUT
        || !(1..=MAX_AT_OFFSETS).contains(&offsets.len())
        || offsets.iter().any(|&at| !source.is_char_boundary(at))
    {
        return None;
    }
    let (program, tokens) = crate::parse_with_tokens(source, Path::new(LABEL)).ok()?;
    let index = index(&program, &tokens)?;
    // The index orders calls by non-overlapping span, but declarations
    // by ID. Visit the latter once and retain only the positions requested.
    let mut declarations: BTreeMap<_, _> = offsets.iter().map(|&at| (at, None)).collect();
    for &function in index.functions.values() {
        let span = function.name_span;
        for (_, target) in declarations.range_mut(span.start..span.end) {
            target.get_or_insert(function);
        }
    }
    let mut positions = Vec::with_capacity(offsets.len());
    for &at in offsets {
        let i = index.calls.partition_point(|row| row.span.end <= at);
        let call = index.calls.get(i).filter(|row| row.span.start <= at);
        let target = match call {
            Some(row) => Some(*index.functions.get(row.target)?),
            None => declarations[&at],
        };
        positions.push(target.map(|target| Position { target, call }));
    }
    project(&index, positions)
}

/// Resolve positions against one checked snapshot. Validate every position
/// before indexing and keep nulls and duplicates in the original order.
pub fn at_batch(source: &str, offsets: &[usize]) -> Option<Vec<Value>> {
    with_positions(source, offsets, |index, positions| {
        let mut uses = BTreeMap::new();
        for row in &index.calls {
            *uses.entry(row.target).or_insert(0usize) += 1;
        }
        let matches = positions
            .into_iter()
            .map(|position| {
                let Some(Position { target, call }) = position else {
                    return Value::Null;
                };
                let count = uses.get(target.stable_id.as_str()).copied().unwrap_or(0);
                json!({"function":declaration(index, target),"call":call.map(site),"uses":count})
            })
            .collect();
        Some(matches)
    })
}

/// Return all admitted sites, or the declaration and use count at a byte offset.
/// An in-bounds position outside a resolved name has a null match.
pub fn symbols(source: &str, at: Option<usize>) -> Option<Value> {
    if let Some(offset) = at {
        let hit = at_batch(source, &[offset])?.pop()?;
        return Some(json!({"match":hit}));
    }
    if source.len() > MAX_INPUT {
        return None;
    }
    let (program, tokens) = crate::parse_with_tokens(source, Path::new(LABEL)).ok()?;
    let index = index(&program, &tokens)?;
    let mut ordered = index.functions.values().copied().collect::<Vec<_>>();
    ordered.sort_unstable_by_key(|f| f.name_span.start);
    let functions = ordered
        .into_iter()
        .map(|f| declaration(&index, f))
        .collect::<Vec<_>>();
    let calls = index.calls.iter().map(site).collect::<Vec<_>>();
    Some(json!({"functions":functions,"calls":calls}))
}

/// Which endpoint of a resolved direct call is the selected function.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CallDirection {
    /// Find callers of the selected target.
    Incoming,
    /// Find targets invoked by the selected caller.
    Outgoing,
}

/// Direct calls to or from one neighboring declaration in a checked buffer.
#[derive(Debug, Eq, PartialEq)]
pub struct NeighborCalls {
    /// The neighbor's explicit stable identity.
    pub id: String,
    /// Half-open UTF-8 byte ranges of the callee tokens in source order.
    pub sites: Vec<[usize; 2]>,
}

/// Group the same verified direct calls as `symbols` by first occurrence of
/// each neighbor. An admitted declaration with no such calls yields an empty
/// list. Unsupported buffers and missing declarations yield no projection.
pub fn grouped_calls(
    source: &str,
    id: &str,
    direction: CallDirection,
) -> Option<Vec<NeighborCalls>> {
    if source.len() > MAX_INPUT || id.is_empty() || id.len() > MAX_ID {
        return None;
    }
    let (program, tokens) = crate::parse_with_tokens(source, Path::new(LABEL)).ok()?;
    let index = index(&program, &tokens)?;
    index.functions.get(id)?;
    Some(group_sites(&index, id, direction))
}

/// Resolve the same declaration as `at` and group calls on that exact index.
/// An offset outside a checked name has no identity to page over.
pub fn grouped_calls_at(
    source: &str,
    offset: usize,
    direction: CallDirection,
) -> Option<(String, Vec<NeighborCalls>)> {
    with_positions(source, &[offset], |index, mut positions| {
        let target = positions.pop().flatten()?.target;
        let id = &target.stable_id;
        if id.is_empty() || id.len() > MAX_ID {
            return None;
        }
        Some((id.clone(), group_sites(index, id, direction)))
    })
}

fn group_sites(index: &Index<'_>, id: &str, direction: CallDirection) -> Vec<NeighborCalls> {
    let mut groups = Vec::<NeighborCalls>::new();
    let mut positions = BTreeMap::new();
    for call in &index.calls {
        let (root, neighbor) = match direction {
            CallDirection::Incoming => (call.target, call.caller),
            CallDirection::Outgoing => (call.caller, call.target),
        };
        if root == id {
            let position = positions.entry(neighbor).or_insert_with(|| {
                groups.push(NeighborCalls {
                    id: neighbor.to_owned(),
                    sites: Vec::new(),
                });
                groups.len() - 1
            });
            groups[*position]
                .sites
                .push([call.span.start, call.span.end]);
        }
    }
    groups
}

/// A preview has no path or commit authority. Keep comments, spacing and CRLF
/// intact by applying only the exact, preflight-approved identifier ranges.
pub fn rename(source: &str, target: &str, replacement: &str) -> Option<Value> {
    if source.len() > MAX_INPUT
        || target.is_empty()
        || target.len() > MAX_ID
        || target.chars().any(|c| c.is_whitespace() || c.is_control())
        || replacement.is_empty()
        || replacement.len() > 128
        || !replacement
            .bytes()
            .enumerate()
            .all(|(i, b)| b.is_ascii_lowercase() || b == b'_' || (i > 0 && b.is_ascii_digit()))
    {
        return None;
    }
    let (program, tokens) = crate::parse_with_tokens(source, Path::new(LABEL)).ok()?;
    let index = index(&program, &tokens)?;
    let f = *index.functions.get(target)?;
    let method = index.methods.owners.contains_key(target);
    if f.name == "main"
        || replacement == "main"
        || f.name == replacement
        || index.methods.overrides.contains(target)
        || (!method
            && program
                .functions
                .iter()
                .any(|other| other.name == replacement))
    {
        return None;
    }
    let mut spans = vec![(f.name_span.start, f.name_span.end)];
    spans.extend(
        index
            .calls
            .iter()
            .filter(|c| c.target == target)
            .map(|c| (c.span.start, c.span.end)),
    );
    spans.sort_unstable();
    // Bound the existing v1 preflight's per-site token search on this live route.
    if spans.len().checked_mul(tokens.len())? > 8_000_000 {
        return None;
    }
    let mut candidate = String::with_capacity(source.len());
    let mut last = 0;
    for &(start, end) in &spans {
        candidate.push_str(source.get(last..start)?);
        if source.get(start..end)? != f.name {
            return None;
        }
        candidate.push_str(replacement);
        last = end;
    }
    candidate.push_str(source.get(last..)?);
    if candidate.len() > MAX_INPUT {
        return None;
    }
    if method {
        methods::preserves(&index, &candidate, target, replacement)?;
    } else {
        let patch = format!(
            "base {}\nrename {target} to {replacement}\nrequire no-new-effects\n",
            crate::graph::revision(&program)
        );
        let checked =
            crate::patch::preflight_impact_owned(source.to_owned(), patch, LABEL.into()).ok()?;
        let mut actual = checked
            .planned_edits()
            .iter()
            .map(|edit| (edit.replacement == replacement).then_some((edit.start, edit.end)))
            .collect::<Option<Vec<_>>>()?;
        actual.sort_unstable();
        if actual != spans {
            return None;
        }
    }
    let edits = spans
        .into_iter()
        .map(|(start, end)| json!({"start":start,"end":end}))
        .collect::<Vec<_>>();
    let digest = format!(
        "sha256:{:x}",
        crate::digest_hex::LowerHex(Sha256::digest(candidate.as_bytes()))
    );
    Some(
        json!({"target":target,"name":f.name,"replacement":replacement,"edits":edits,"candidate_sha256":digest}),
    )
}
