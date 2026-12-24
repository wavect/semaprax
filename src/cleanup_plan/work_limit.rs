//! Program-wide work limits that grow with the source, never with the number
//! of times a generic function is instantiated.
use crate::hir::{ResolvedFunction, ResolvedProgram};

fn body_bytes(span: crate::ast::Span) -> usize {
    span.end.saturating_sub(span.start)
}

/// Bytes of every written function body. A generic function counts once.
fn authored_bytes(program: &ResolvedProgram) -> usize {
    let functions = program.functions.iter().map(|f| f.body.span);
    let templates = program.function_templates.iter().map(|t| t.body.span);
    functions
        .chain(templates)
        .fold(0, |sum: usize, span| sum.saturating_add(body_bytes(span)))
}

/// `base` units for any program and `per_byte` more for each written byte.
pub(crate) fn allowance(program: &ResolvedProgram, base: usize, per_byte: usize) -> usize {
    base.saturating_add(authored_bytes(program).saturating_mul(per_byte))
}

/// The function a refusal of the whole program names: the longest body.
pub(crate) fn largest(program: &ResolvedProgram) -> Option<&ResolvedFunction> {
    program
        .functions
        .iter()
        .chain(program.function_instances.iter().map(|i| &i.function))
        .max_by_key(|function| body_bytes(function.body.span))
}
