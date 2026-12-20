//! Checked one-shot navigation for explicit, standalone functions.
//! The lexer supplies name token boundaries. The HIR supplies call identities.
//! A rename additionally needs the ordinary semantic patch preflight.

mod modules;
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
    if !program.types.is_empty()
        || !program.interfaces.is_empty()
        || !program.protocols.is_empty()
        || !program.implementations.is_empty()
        || !program.session_protocols.is_empty()
        || !program.agents.is_empty()
        || !program.module_uses.is_empty()
        || program.functions.len() > 4096
    {
        return None;
    }
    let mut functions = BTreeMap::new();
    for f in &program.functions {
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
                    let span = name_token(tokens, expr.span, &target.name)?;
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
    }
    calls.sort_unstable_by_key(|row| row.span.start);
    if calls.windows(2).any(|p| p[0].span.end > p[1].span.start) {
        return None;
    }
    Some(Index { functions, calls })
}

fn declaration(f: &crate::ast::Function) -> Value {
    json!({"id":f.stable_id,"name":f.name,"start":f.name_span.start,"end":f.name_span.end})
}

fn site(row: &Site<'_>) -> Value {
    json!({"caller":row.caller,"target":row.target,"start":row.span.start,"end":row.span.end})
}

/// Return all admitted sites, or the declaration and use count at a byte offset.
/// An in-bounds position outside a resolved name has a null match.
pub fn symbols(source: &str, at: Option<usize>) -> Option<Value> {
    if source.len() > MAX_INPUT || at.is_some_and(|offset| !source.is_char_boundary(offset)) {
        return None;
    }
    let (program, tokens) = crate::parse_with_tokens(source, Path::new(LABEL)).ok()?;
    let index = index(&program, &tokens)?;
    if let Some(offset) = at {
        let contains = |s: Span| (s.start..s.end).contains(&offset);
        let hit = index.calls.iter().find(|row| contains(row.span));
        let target = match hit {
            Some(row) => *index.functions.get(row.target)?,
            None => match program.functions.iter().find(|f| contains(f.name_span)) {
                Some(f) => f,
                None => return Some(json!({"match":null})),
            },
        };
        let uses = index
            .calls
            .iter()
            .filter(|row| row.target == target.stable_id)
            .count();
        return Some(
            json!({"match":{"function":declaration(target),"call":hit.map(site),"uses":uses}}),
        );
    }
    let functions = program
        .functions
        .iter()
        .map(declaration)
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
    let mut groups = Vec::<NeighborCalls>::new();
    let mut positions = BTreeMap::new();
    for call in index.calls {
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
    Some(groups)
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
    if f.name == "main"
        || replacement == "main"
        || program
            .functions
            .iter()
            .any(|other| other.name == replacement)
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
