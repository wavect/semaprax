//! A plain statement's inline value already has its own complete expression
//! account. Tighten only the other bytes in inline_expr_parent, never the
//! expression, name, identity, raw AST, bookkeeping or live builder charges.
use super::{super::StructuralCost, Scratch};
use crate::ast::{Expr, ExprKind, Function, LetSyntax, Statement};
use crate::hir::{ResolvedBinding, ResolvedStatement};
use std::mem::size_of;

// BlockAfterLet moves one binding and one value into one statement. Keep
// that entire statement (including its inline value), an extra binding, and
// a second binding plus key for the scope, even on assignment. The latter
// reuses the target ID. No annotation can re-enter the initializer here.
// Heap payloads, scope-map bookkeeping and all live attempts stay separate.
const SLACK: usize = {
    let header = size_of::<Statement>() - size_of::<Expr>();
    (header * crate::workspace_graph::HIR_FIXED_EXPANSION_FACTOR).saturating_sub(
        size_of::<ResolvedStatement>() + 2 * size_of::<ResolvedBinding>() + size_of::<String>(),
    )
};

// Owner, block and prefix cursors, checked arithmetic and result receivers.
// Each probe, even a miss, covers its borrowed statement and name, spans,
// prior-local and parameter cursors, tests and checked results. At most
// 32 sibling and 16 parameter comparisons of at most 64 bytes each. No
// collection, unbounded rescanning or descent into initializer subtrees.
const OWNER: usize = size_of::<([usize; 24], [Option<usize>; 4], [bool; 16])>();
const PROBE: usize = size_of::<([usize; 48], [Option<usize>; 6], [bool; 32])>();

pub(super) fn account(scratch: &Scratch, raw: &mut StructuralCost, owner: &Function) -> Option<()> {
    #[cfg(test)]
    if tests::PRIOR.get()
        || super::entry_headers::PRIOR.get()
        || super::parameter_reads::PRIOR.get()
        || !super::byte_reads::enabled()
    {
        return Some(());
    }

    scratch.reserve(OWNER)?;
    let ExprKind::Block { statements, tail } = &owner.body.kind else {
        return Some(());
    };
    if SLACK == 0
        || !raw.is_raw_fallback()
        || owner.params.len() > 16
        || statements.len() > 32
        || tail.span.start >= tail.span.end
        || tail.span.end > owner.body.span.end
    {
        return Some(());
    }
    let mut end = owner.body.span.start;
    let mut count = 0usize;
    for (index, statement) in statements.iter().enumerate() {
        scratch.reserve(PROBE)?;
        let (name, token, value, span, assignment) = match statement {
            Statement::Let {
                syntax: LetSyntax::Authored,
                declared: None,
                name,
                name_span,
                value,
                span,
                mutable,
            } if span.start.checked_add(if *mutable { 8 } else { 4 }) == Some(name_span.start) => {
                (name, name_span, value, span, false)
            }
            Statement::Assign {
                field: None,
                name,
                name_span,
                value,
                span,
            } if span.start == name_span.start => (name, name_span, value, span, true),
            _ => break,
        };
        if name.is_empty()
            || name == "result"
            || name.len() > 64
            || token.start.checked_add(name.len()) != Some(token.end)
            || end > span.start
            || span.start <= owner.body.span.start
            || token.end.checked_add(3) != Some(value.span.start)
            || value.span.start >= value.span.end
            || value.span.end >= span.end
            || span.end > tail.span.start
            || owner.params.iter().any(|p| p.name == *name)
        {
            break;
        }
        // Only a unique prior plain mutable declaration can authorize an
        // assignment. Every earlier item passed these same checks. A second
        // declaration anywhere in the block withholds even the first credit.
        let mut target = false;
        for (i, sibling) in statements.iter().enumerate() {
            if let Statement::Let {
                name: other,
                mutable,
                ..
            } = sibling
            {
                if other == name && i != index {
                    if !assignment || !*mutable || i >= index || target {
                        return Some(());
                    }
                    target = true;
                }
            }
        }
        if assignment && !target {
            break;
        }
        end = span.end;
        count += 1;
    }
    raw.exact_fixed_discount = raw
        .exact_fixed_discount
        .checked_add(count.checked_mul(SLACK)?)?;
    Some(())
}

#[cfg(test)]
pub(super) mod tests;
