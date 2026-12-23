//! A postcondition runs after the body has handed over its result. An owned
//! parameter that the body returns by name is gone by then, as one that the
//! body passes on is: reading it in `ensures` is the same use after a move.

use crate::ast::{ExprKind, Function, LexicalExitKind, Type};
use crate::diagnostic::Diagnostic;
use crate::source_verify::binding::{Availability, Binding};
use crate::source_verify::type_table::TypeTable;
use std::collections::HashMap;

/// Mark every owned parameter, or field of one, that some path returns. A
/// returned `string` is a copy, so it stays readable.
pub(super) fn mark(
    function: &Function,
    variables: &mut HashMap<String, Binding>,
    types: &TypeTable,
) -> bool {
    if function.ensures.is_empty()
        || function.return_type == Type::String
        || !types.needs_drop(&function.return_type)
    {
        return false;
    }
    let mut results = vec![&function.body];
    let mut nodes = vec![&function.body];
    while let Some(node) = nodes.pop() {
        if let ExprKind::LexicalExit {
            kind: LexicalExitKind::Return,
            value: Some(value),
        } = &node.kind
        {
            results.push(value);
        }
        node.for_each_child(|child| nodes.push(child));
    }
    let mut marked = false;
    while let Some(result) = results.pop() {
        match &result.kind {
            ExprKind::Block { tail, .. } => results.push(tail),
            ExprKind::If {
                then_branch,
                else_branch,
                ..
            } => results.extend([&**then_branch, &**else_branch]),
            ExprKind::Match { arms, .. } => results.extend(arms.iter().map(|arm| &arm.value)),
            ExprKind::Var(_) | ExprKind::Project { .. } => {
                let mut fields = Vec::new();
                let mut root = result;
                while let ExprKind::Project { base, field, .. } = &root.kind {
                    fields.push(field.clone());
                    root = base;
                }
                let ExprKind::Var(name) = &root.kind else {
                    continue;
                };
                // Locals are out of scope here, so only a parameter is found.
                let Some(binding) = variables.get_mut(name) else {
                    continue;
                };
                if !types.needs_drop(&binding.ty) {
                    continue;
                }
                marked = true;
                if fields.is_empty() {
                    binding.availability = Availability::Moved;
                } else {
                    fields.reverse();
                    binding.moved_places.insert(fields, Availability::Moved);
                }
            }
            _ => {}
        }
    }
    marked
}

/// The general help, to borrow, does not fit a value that is returned.
pub(super) fn explain(refusals: &mut [Diagnostic]) {
    for refusal in refusals {
        if matches!(refusal.code, "SPX-O101" | "SPX-O109") {
            refusal.help = Some(
                "the body returns this value before `ensures` runs; pass what the postcondition needs as its own parameter, for example `size: usize` with `requires vec_len<i64>(items) == size`, and read `size` in `ensures`"
                    .to_owned(),
            );
        }
    }
}
