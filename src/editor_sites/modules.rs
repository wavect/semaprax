//! Read-only module inventories derived from the checked workspace HIR.
//! Synthetic slot names are compiler labels only. No path is opened.
use super::targets::{Bindings, Flow};
use super::{name_token, MAX_CALLS, MAX_ID};
use crate::ast::loop_invariants::{check as loop_check, Step};
use crate::ast::{ModuleUseKind, Span};
use crate::diagnostic::Diagnostic;
use crate::hir::{self, ResolvedExprKind};
use crate::lexer::TokenKind;
use crate::workspace_graph::{build_owned, WorkspaceSource};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// Return a complete projection, or refuse a malformed or unsupported set.
pub fn modules(sources: &[String]) -> Option<Value> {
    collect(sources, false, &mut Vec::new())
}

/// A review also admits function values and calls through locals. Each such
/// call lists its known targets and whether that list is complete. A refused
/// group retains source-bound diagnostic information.
pub fn module_review(sources: &[String]) -> (Option<Value>, Vec<Value>) {
    let mut diagnostics = Vec::new();
    let projection = collect(sources, true, &mut diagnostics);
    (projection, diagnostics)
}

type Origins = BTreeMap<usize, (usize, Span)>;

enum Site<'s, 'a> {
    /// A call (0) or a function value (1) that spells its declaration.
    Named(usize, &'a str),
    /// A call through a local, with every target that local can hold.
    Local(&'a str, &'s Flow<'a>),
}

fn diagnostic(error: &Diagnostic, doc: Option<usize>, span: Option<Span>) -> Value {
    // Slot labels are internal. Trim the original before copying or expanding it.
    let mut last = error.message.len().min(512);
    while !error.message.is_char_boundary(last) {
        last -= 1;
    }
    let mut message = error.message[..last].to_string();
    for i in 0..16 {
        message = message.replace(&format!("editor{i:02}.spx"), &format!("buffer {i}"));
    }
    message = message
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    if message.trim().is_empty() {
        message = "Module check failed.".to_string();
    }
    json!({"doc":doc,"code":error.code,"message":message,
        "start":span.map(|s|s.start),"end":span.map(|s|s.end)})
}

fn collect(sources: &[String], review: bool, diagnostics: &mut Vec<Value>) -> Option<Value> {
    if !(2..=16).contains(&sources.len())
        || sources
            .iter()
            .try_fold(0usize, |n, s| n.checked_add(s.len()))?
            > 256 * 1024
    {
        return None;
    }
    let mut inputs: Vec<_> = sources
        .iter()
        .enumerate()
        .map(|(i, source)| WorkspaceSource {
            path: format!("editor{i:02}.spx"),
            source: source.clone(),
        })
        .collect();
    let mut parsed = Vec::new();
    let mut origins = Vec::<Origins>::new();
    let mut remaining = 1 << 20;
    for (doc, input) in inputs.iter_mut().enumerate() {
        let (p, tokens) = match crate::parse_with_tokens(&input.source, Path::new(&input.path)) {
            Ok(parsed) => parsed,
            Err(error) => {
                if review {
                    let span = error
                        .span
                        .filter(|s| input.source.get(s.start..s.end).is_some());
                    diagnostics.push(diagnostic(&error, Some(doc), span));
                }
                return None;
            }
        };
        if !p.types.is_empty()
            || !p.interfaces.is_empty()
            || !p.protocols.is_empty()
            || !p.implementations.is_empty()
            || !p.agents.is_empty()
            || !p.session_protocols.is_empty()
            || p.module_uses
                .iter()
                .any(|u| u.kind != ModuleUseKind::Function)
        {
            return None;
        }
        // The workspace checker accepts only canonical modules. Render the
        // parsed tree in memory and map its significant tokens back to the
        // exact client bytes. Formatting can change grouping parentheses.
        let (canonical, overflow) =
            crate::bounded_output::with_limit(remaining, || crate::format::canonical(&p));
        if overflow {
            return None;
        }
        remaining = remaining.checked_sub(canonical.len())?;
        let normalized = crate::lexer::lex(&canonical, &input.path).ok()?;
        let significant =
            |t: &&crate::lexer::Token| !matches!(t.kind, TokenKind::LParen | TokenKind::RParen);
        let mut original = tokens.iter().filter(significant);
        let mut names = BTreeMap::new();
        for token in normalized.iter().filter(significant) {
            let from = original.next()?;
            if from.kind != token.kind {
                return None;
            }
            if review || matches!(token.kind, TokenKind::Ident(_)) {
                names.insert(token.span.start, (token.span.end, from.span));
            }
        }
        if original.next().is_some() {
            return None;
        }
        origins.push(names);
        input.source = canonical;
        parsed.push((p, tokens));
    }
    let graph = match build_owned(inputs) {
        Ok(graph) => graph,
        Err(errors) => {
            if review {
                for error in errors.iter().take(16) {
                    let doc = error.path.as_ref().and_then(|path| {
                        (0..sources.len()).find(|i| path == &format!("editor{i:02}.spx"))
                    });
                    // Map only endpoints proven by the canonical token alignment.
                    // An unlocated diagnostic stays unlocated.
                    let span = doc.and_then(|i| {
                        let map = &origins[i];
                        let range = error.span?;
                        let (_, start) = map.get(&range.start)?;
                        let (_, (end, last)) = map.range(..range.end).next_back()?;
                        (*end == range.end && start.start <= last.end).then(|| start.merge(*last))
                    });
                    diagnostics.push(diagnostic(error, doc, span));
                }
            }
            return None;
        }
    };
    let mut functions = Vec::new();
    let mut owners = BTreeMap::new();
    for (doc, (p, tokens)) in parsed.iter().enumerate() {
        for f in &p.functions {
            let id = f.stable_id.as_str();
            // No source spells the check of a loop invariant.
            if loop_check(id).is_some() {
                continue;
            }
            if !f.explicit_id
                || id.is_empty()
                || id.len() > MAX_ID
                || id.chars().any(char::is_control)
                || !f.type_parameters.is_empty()
                || f.name.len() > 128
                || functions.len() >= 4096
                || owners.insert(id, (doc, f)).is_some()
                || name_token(tokens, f.name_span, &f.name)?.end != f.name_span.end
            {
                return None;
            }
            functions.push(json!({"doc":doc,"id":id,"name":f.name,"start":f.span.start,
                "end":f.span.end,"name_start":f.name_span.start,"name_end":f.name_span.end}));
        }
    }
    let mut imports = Vec::new();
    let mut aliases = BTreeMap::new();
    for (doc, (p, tokens)) in parsed.iter().enumerate() {
        for u in &p.module_uses {
            let target = u.persistent_id.as_str();
            let (provider, _) = *owners.get(target)?;
            if provider == doc
                || parsed[provider].0.module != u.target_module
                || u.alias.len() > 128
                || imports.len() >= 4096
                || aliases.insert((doc, target), u.alias.as_str()).is_some()
            {
                return None;
            }
            // The final identifier before the semicolon is the local alias.
            let stop = tokens.partition_point(|t| t.span.start < u.span.end);
            let name = tokens[..stop]
                .iter()
                .rev()
                .take_while(|t| t.span.start >= u.span.start)
                .find(|t| matches!(&t.kind, TokenKind::Ident(_)))?;
            if !matches!(&name.kind,TokenKind::Ident(s) if *s==u.alias) {
                return None;
            }
            imports.push(json!({"doc":doc,"target":target,"name":u.alias,"start":name.span.start,"end":name.span.end}));
        }
    }
    let mut sites = Vec::new();
    let mut visited = BTreeSet::new();
    let mut alternatives = 0usize;
    for f in graph.validated_functions() {
        let caller = f.id.as_str();
        if loop_check(caller).is_some() {
            continue;
        }
        let (doc, owner) = *owners.get(caller)?;
        if !visited.insert(caller) {
            return None;
        }
        let mut bindings = Bindings::new(f);
        let mut pending = vec![&f.body];
        pending.extend(&f.requires);
        pending.extend(&f.ensures);
        while let Some(expr) = pending.pop() {
            let site = match &expr.kind {
                ResolvedExprKind::Call { callee, .. } if loop_check(callee.as_str()).is_some() => {
                    // The check after a pass reads the same clause.
                    if loop_check(callee.as_str()).is_some_and(|check| check.step == Step::Entry) {
                        continue;
                    }
                    None
                }
                ResolvedExprKind::Call { callee, .. } => Some(Site::Named(0, callee.as_str())),
                ResolvedExprKind::Block { statements, .. }
                | ResolvedExprKind::VecConstructor { statements, .. }
                    if review =>
                {
                    bindings.block(statements, 0);
                    None
                }
                ResolvedExprKind::FunctionReference { target } if review => {
                    Some(Site::Named(1, target.as_str()))
                }
                ResolvedExprKind::Invoke { callable, .. } if review => {
                    let ResolvedExprKind::Place(place) = &callable.kind else {
                        return None;
                    };
                    if !place.projections.is_empty() {
                        return None;
                    }
                    let (local, flow) = bindings.get(place.root.as_str())?;
                    // One row can name many targets. Bound their total too.
                    alternatives += flow.targets.len();
                    if alternatives > MAX_CALLS {
                        return None;
                    }
                    Some(Site::Local(*local, flow))
                }
                ResolvedExprKind::FunctionReference { .. }
                | ResolvedExprKind::Invoke { .. }
                | ResolvedExprKind::Closure { .. } => return None,
                _ => None,
            };
            if let Some(site) = site {
                let (kind, name) = match &site {
                    Site::Named(kind, target) => {
                        let (provider, def) = *owners.get(target)?;
                        let name = if doc == provider {
                            def.name.as_str()
                        } else {
                            *aliases.get(&(doc, *target))?
                        };
                        (*kind, name)
                    }
                    Site::Local(name, flow) => {
                        if flow.targets.iter().any(|id| !owners.contains_key(id)) {
                            return None;
                        }
                        (2, *name)
                    }
                };
                let &(end, source_span) = origins[doc].get(&expr.span.start)?;
                if end > expr.span.end || name.len() > 128 {
                    return None;
                }
                let span = name_token(&parsed[doc].1, source_span, name)?;
                if sites.len() >= MAX_CALLS
                    || span.start < owner.span.start
                    || span.end > owner.span.end
                {
                    return None;
                }
                let row = match site {
                    Site::Named(_, target) => json!({"doc":doc,"caller":caller,"target":target,
                        "name":name,"start":span.start,"end":span.end}),
                    Site::Local(_, flow) => json!({"doc":doc,"caller":caller,
                        "targets":flow.targets,"resolution":flow.resolution(),
                        "name":name,"start":span.start,"end":span.end}),
                };
                sites.push((doc, span.start, span.end, kind, row));
            }
            hir::push_resolved_expression_children_in_authored_order(expr, &mut pending);
        }
    }
    if visited.len() != owners.len() {
        return None;
    }
    sites.sort_unstable_by_key(|r| (r.0, r.1));
    if sites
        .windows(2)
        .any(|p| p[0].0 == p[1].0 && p[0].2 > p[1].1)
    {
        return None;
    }
    let mut groups = [Vec::new(), Vec::new(), Vec::new()];
    for (_, _, _, kind, row) in sites {
        groups[kind].push(row);
    }
    let [calls, references, indirect] = groups;
    if review {
        Some(
            json!({"functions":functions,"calls":calls,"imports":imports,"references":references,"indirect":indirect}),
        )
    } else {
        Some(json!({"functions":functions,"calls":calls,"imports":imports}))
    }
}
