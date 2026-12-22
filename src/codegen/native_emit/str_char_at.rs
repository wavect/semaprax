//! The private decode helper of `str_char_at`, present only in programs that
//! call it.

use super::COutput;
use crate::hir::{ResolvedExprKind, ResolvedProgram};

pub(super) fn emit_runtime(output: &mut impl COutput, program: &ResolvedProgram) {
    if uses(program) {
        output.push_str(include_str!("str_char_at.c"));
    }
}

fn uses(program: &ResolvedProgram) -> bool {
    let mut pending = Vec::new();
    for function in program
        .functions
        .iter()
        .chain(program.function_instances.iter().map(|i| &i.function))
    {
        pending.push(&function.body);
        pending.extend(function.requires.iter().chain(&function.ensures));
    }
    while let Some(expression) = pending.pop() {
        if matches!(&expression.kind, ResolvedExprKind::Call { callee, .. }
            if callee.as_str() == crate::str_ops::CHAR_AT_ID)
        {
            return true;
        }
        crate::hir::push_resolved_expression_children_in_authored_order(expression, &mut pending);
    }
    false
}
