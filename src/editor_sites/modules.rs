//! Read-only module inventories derived from the checked workspace HIR.
//! Synthetic slot names are compiler labels only. No path is opened.
use super::{name_token, MAX_CALLS, MAX_ID};
use crate::ast::ModuleUseKind;
use crate::hir::{self, ResolvedExprKind};
use crate::lexer::TokenKind;
use crate::workspace_graph::{build_owned, WorkspaceSource};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// Return a complete projection, or refuse a malformed or unsupported set.
pub fn modules(sources: &[String]) -> Option<Value> {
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
    let mut origins = Vec::new();
    let mut remaining = 1 << 20;
    for input in &mut inputs {
        let (p, tokens) = crate::parse_with_tokens(&input.source, Path::new(&input.path)).ok()?;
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
            if matches!(token.kind, TokenKind::Ident(_)) {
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
    let graph = build_owned(inputs).ok()?;
    let mut functions = Vec::new();
    let mut owners = BTreeMap::new();
    for (doc, (p, tokens)) in parsed.iter().enumerate() {
        for f in &p.functions {
            let id = f.stable_id.as_str();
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
    let mut calls = Vec::new();
    let mut visited = BTreeSet::new();
    for f in graph.validated_functions() {
        let caller = f.id.as_str();
        let (doc, owner) = *owners.get(caller)?;
        if !visited.insert(caller) {
            return None;
        }
        let mut pending = vec![&f.body];
        pending.extend(&f.requires);
        pending.extend(&f.ensures);
        while let Some(expr) = pending.pop() {
            match &expr.kind {
                ResolvedExprKind::Call { callee, .. } => {
                    let target = callee.as_str();
                    let (provider, def) = *owners.get(target)?;
                    let name = if doc == provider {
                        def.name.as_str()
                    } else {
                        *aliases.get(&(doc, target))?
                    };
                    let &(end, source_span) = origins[doc].get(&expr.span.start)?;
                    if end > expr.span.end {
                        return None;
                    }
                    let span = name_token(&parsed[doc].1, source_span, name)?;
                    if calls.len() >= MAX_CALLS
                        || span.start < owner.span.start
                        || span.end > owner.span.end
                    {
                        return None;
                    }
                    calls.push((
                        doc,
                        span.start,
                        span.end,
                        json!({"doc":doc,"caller":caller,"target":target,
                        "name":name,"start":span.start,"end":span.end}),
                    ));
                }
                ResolvedExprKind::FunctionReference { .. }
                | ResolvedExprKind::Invoke { .. }
                | ResolvedExprKind::Closure { .. } => return None,
                _ => {}
            }
            hir::push_resolved_expression_children_in_authored_order(expr, &mut pending);
        }
    }
    if visited.len() != owners.len() {
        return None;
    }
    calls.sort_unstable_by_key(|r| (r.0, r.1));
    if calls
        .windows(2)
        .any(|p| p[0].0 == p[1].0 && p[0].2 > p[1].1)
    {
        return None;
    }
    let calls: Vec<_> = calls.into_iter().map(|r| r.3).collect();
    Some(json!({"functions":functions,"calls":calls,"imports":imports}))
}
