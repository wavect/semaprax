//! The parts of a normalized `for name in names { … }` that differ from a range
//! loop: the bounds and the item come from one `Vec<string>` name.
//!
//! A crate that includes the formatter by path has no `vec_ops`, so the two
//! operation names are written out here.
use super::{Expr, Statement};
use crate::ast::{ExprKind, Type};
use std::collections::HashMap;

/// The traversed name, when the first bound, the limit and the item binding are
/// exactly what `parser::vec_for` mints around `counter`.
pub(super) fn source<'a>(
    first: &Expr,
    limit: &'a Expr,
    current: &Expr,
    counter: &str,
) -> Option<&'a Expr> {
    let ExprKind::Call {
        name,
        type_arguments,
        args,
    } = &limit.kind
    else {
        return None;
    };
    let (
        [names],
        ExprKind::Call {
            name: read,
            type_arguments: none,
            args: slot,
        },
    ) = (args.as_slice(), &current.kind)
    else {
        return None;
    };
    let ([from, index], ExprKind::Var(vector)) = (slot.as_slice(), &names.kind) else {
        return None;
    };
    (first.kind == ExprKind::Usize(0)
        && name == "vec_len"
        && type_arguments == &[Type::String]
        && read == "vec_str_at"
        && none.is_empty()
        && super::range_for::reads(from, vector)
        && super::range_for::reads(index, counter))
    .then_some(names)
}

/// Every generated node occupies zero source bytes; the traversed name records
/// its own length when it is printed.
pub(super) fn measure_erased(block: &[Statement], lengths: &mut HashMap<(usize, u8), usize>) {
    let [counter, limit, Statement::While {
        condition, body, ..
    }, ..] = block
    else {
        unreachable!("prepared vector loop");
    };
    let ExprKind::Block { statements, .. } = &body.kind else {
        unreachable!("prepared vector loop");
    };
    for root in [
        counter.value(),
        limit.value(),
        condition.as_ref(),
        statements[0].value(),
        statements[1].value(),
    ] {
        lengths.extend(
            super::rendered_expr_lengths(root, 0)
                .into_keys()
                .map(|key| (key, 0)),
        );
    }
}
