//! Exact class method tokens for standalone editor navigation.
//! AST expression bounds are only a join key. The verified HIR owns dispatch.
use super::{name_token, Index, MAX_CALLS, MAX_ID};
use crate::ast::{ExprKind, Function, Program, Span, Type, TypeDeclarationKind};
use crate::lexer::Token;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default, Eq, PartialEq)]
pub(super) struct Methods<'a> {
    pub owners: BTreeMap<&'a str, &'a str>,
    pub overrides: BTreeSet<&'a str>,
}

impl<'a> Methods<'a> {
    pub fn collect(program: &'a Program, functions: &mut Vec<&'a Function>) -> Option<Self> {
        let mut result = Self::default();
        let mut parents = BTreeMap::new();
        let mut by_name = BTreeMap::new();
        if program.types.len() > 4096 {
            return None;
        }
        for ty in &program.types {
            if !ty.explicit_id
                || ty.stable_id.len() > MAX_ID
                || !ty.type_parameters.is_empty()
                || !ty.invariants().is_empty()
            {
                return None;
            }
            let methods = match &ty.kind {
                TypeDeclarationKind::Record { .. } => continue,
                TypeDeclarationKind::Class { methods, .. } => methods,
                _ => return None,
            };
            if let Some(parent) = &ty.extends {
                let Type::Named { name, .. } = parent else {
                    return None;
                };
                parents.insert(ty.name.as_str(), name.as_str());
            }
            if functions.len().checked_add(methods.len())? > 4096 {
                return None;
            }
            for method in methods {
                let id = method.stable_id.as_str();
                result.owners.insert(id, ty.stable_id.as_str());
                by_name.insert((ty.name.as_str(), method.name.as_str()), id);
                functions.push(method);
            }
        }
        // A single-token rename cannot safely rename an entire override
        // family. Mark the ancestor as well as each overriding declaration.
        for (&(class, name), &id) in &by_name {
            let mut cursor = class;
            let mut remaining = 64usize;
            while let Some(&parent) = parents.get(cursor) {
                remaining = remaining.checked_sub(1)?;
                if let Some(&ancestor) = by_name.get(&(parent, name)) {
                    result.overrides.extend([id, ancestor]);
                }
                cursor = parent;
            }
        }
        Some(result)
    }
}

/// A chained call can share its start with both the receiver and another
/// method. Require both outer bounds and the exact lexer token of the member.
pub(super) fn tokens(
    function: &Function,
    tokens: &[Token],
) -> Option<BTreeMap<(usize, usize), Span>> {
    let mut sites = BTreeMap::new();
    let mut pending = vec![&function.body];
    pending.extend(&function.requires);
    pending.extend(&function.ensures);
    while let Some(expr) = pending.pop() {
        if let ExprKind::MethodCall {
            method,
            method_span,
            ..
        }
        | ExprKind::SuperMethod {
            method,
            method_span,
            ..
        } = &expr.kind
        {
            if sites.len() >= MAX_CALLS
                || method_span.start < expr.span.start
                || method_span.end > expr.span.end
                || name_token(tokens, *method_span, method)?.end != method_span.end
                || sites
                    .insert((expr.span.start, expr.span.end), *method_span)
                    .is_some()
            {
                return None;
            }
        }
        pending.extend(expr.children());
    }
    Some(sites)
}

/// The editor offers no method patch operation. This independent preview
/// rechecks the entire candidate and compares all bindings in source order.
/// New or lost overrides are a refusal even without any affected call sites.
pub(super) fn preserves(
    before: &Index<'_>,
    candidate: &str,
    target: &str,
    replacement: &str,
) -> Option<()> {
    let (program, tokens) =
        crate::parse_with_tokens(candidate, std::path::Path::new(super::LABEL)).ok()?;
    let after = super::index(&program, &tokens)?;
    if before.methods != after.methods || before.functions.len() != after.functions.len() {
        return None;
    }
    for (&id, old) in &before.functions {
        let expected = if id == target {
            replacement
        } else {
            old.name.as_str()
        };
        if after.functions.get(id)?.name != expected {
            return None;
        }
    }
    before
        .calls
        .iter()
        .map(|site| (site.caller, site.target))
        .eq(after.calls.iter().map(|site| (site.caller, site.target)))
        .then_some(())
}
