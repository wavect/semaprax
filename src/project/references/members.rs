//! The functions and uses that a source has beside its free functions: class
//! methods and law contracts.
use super::literal;
use crate::ast::{Expr, ExprKind, Function, Program, Span, TypeDeclarationKind};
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
