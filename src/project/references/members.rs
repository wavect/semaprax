//! The functions and uses that a source has beside its free functions: class
//! methods, the invariant clauses of records, and law contracts.
use super::{ident, literal};
use crate::ast::{Expr, ExprKind, Function, Program, Span, TypeDeclaration, TypeDeclarationKind};
use crate::lexer::{Token, TokenKind};
use crate::native_law_source::{NativeLawModule, NativeLawSubject};
use std::collections::BTreeMap;

pub(super) const LAW_SCHEMA: &str = "semaprax.native-law.v1";

pub(super) fn methods(program: &Program) -> impl Iterator<Item = &Function> {
    program.types.iter().flat_map(|declaration| {
        let methods = match &declaration.kind {
            TypeDeclarationKind::Class { methods, .. } => methods.as_slice(),
            _ => &[],
        };
        methods.iter()
    })
}

fn walk<'a>(roots: impl IntoIterator<Item = &'a Expr>, mut visit: impl FnMut(&'a Expr)) {
    let mut pending = roots.into_iter().collect::<Vec<_>>();
    while let Some(expression) = pending.pop() {
        visit(expression);
        expression.for_each_child(|child| pending.push(child));
    }
}

/// The name of the method at the exact range of each method call. The checked
/// call has the range of the whole expression, which starts at the receiver.
pub(super) fn method_calls(program: &Program) -> BTreeMap<(usize, usize), Span> {
    let mut calls = BTreeMap::new();
    for function in program.functions.iter().chain(methods(program)) {
        let clauses = function.requires.iter().chain(&function.ensures);
        walk(
            clauses.chain(std::iter::once(&function.body)),
            |expression| {
                if let ExprKind::MethodCall { method_span, .. }
                | ExprKind::SuperMethod { method_span, .. } = &expression.kind
                {
                    let range = (expression.span.start, expression.span.end);
                    calls.insert(range, *method_span);
                }
            },
        );
    }
    calls
}

/// Each use of a function in the invariant clauses of `record`: its identity,
/// the kind of the site and the position of the name. `names` holds every name
/// that stands for a function in this source. A clause sees the fields as
/// local values. One that can bind other names, or calls a field, is `None`
/// where a function name occurs in it, so no site is guessed.
pub(super) fn invariant_uses<'a>(
    record: &TypeDeclaration,
    names: &BTreeMap<&str, &'a str>,
    tokens: &[Token],
) -> Option<Vec<(&'a str, &'static str, Span)>> {
    let TypeDeclarationKind::Record { fields } = &record.kind else {
        return record.invariants().is_empty().then(Vec::new);
    };
    let is_field = |name: &str| fields.iter().any(|field| field.name == name);
    let mut uses = Vec::new();
    for clause in record.invariants() {
        let (mut found, mut binds, mut exact) = (Vec::new(), false, true);
        walk([clause], |expression| match &expression.kind {
            ExprKind::Closure { .. } | ExprKind::Match { .. } => binds = true,
            ExprKind::Block { statements, .. } => binds |= !statements.is_empty(),
            ExprKind::Call { name, .. } => {
                if let Some(id) = names.get(name.as_str()) {
                    exact &= !is_field(name);
                    found.push((*id, name.as_str(), "call", expression.span));
                }
            }
            ExprKind::Var(name) if !is_field(name) => {
                if let Some(id) = names.get(name.as_str()) {
                    found.push((*id, name.as_str(), "value", expression.span));
                }
            }
            _ => {}
        });
        if !exact || binds && !found.is_empty() {
            return None;
        }
        for (id, name, kind, span) in found {
            let at = tokens
                .binary_search_by_key(&span.start, |token| token.span.start)
                .ok()?;
            if !ident(&tokens[at], name) {
                return None;
            }
            uses.push((id, kind, tokens[at].span));
        }
    }
    Some(uses)
}

/// The subject literal of each law contract with the identity of its law.
pub(super) fn law_subjects<'a>(
    module: &'a NativeLawModule,
    tokens: &[Token],
) -> Option<Vec<(&'a str, &'a str, Span)>> {
    let mut subjects = Vec::new();
    for law in &module.laws {
        let NativeLawSubject::Contract { subject_id, .. } = &law.subject else {
            continue;
        };
        // `@id("...") law contract "subject"`: the second literal of the law.
        let start = tokens.partition_point(|token| token.span.start < law.span.start);
        let mut literals = tokens[start..]
            .iter()
            .take_while(|token| token.span.start < law.span.end)
            .filter(|token| matches!(token.kind, TokenKind::String(_)));
        let (own, subject) = (literals.next()?, literals.next()?);
        if !literal(own, &law.law_id) || !literal(subject, subject_id) {
            return None;
        }
        subjects.push((subject_id.as_str(), law.law_id.as_str(), subject.span));
    }
    Some(subjects)
}
