//! Recheck the one borrowed-view reader that may run on a worker.
//!
//! The admitted body is an indexed `i64` fold over a whole `Slice<u8>`:
//!
//! ```text
//! let mut index = 0usize;
//! let mut total = <i64 literal or explicit i64 seed parameter>;
//! while index < byte_len(view) {
//!     let value = match byte_get(view, index) {
//!         Option::Some { value: byte } => i64_from_u8(byte),
//!         Option::None {} => <i64 literal>,
//!     };
//!     total = total <arithmetic> value;
//!     index = index + 1usize;
//!     0
//! }
//! total
//! ```
//!
//! The index starts at zero, gains one per iteration and has no other
//! assignment, and nothing can rebind the view. The loop therefore runs at
//! most `byte_len(view)` times. The caller must bound that length at dispatch.
//! Names are never consulted. A refusal means serial lowering.
use super::*;
use crate::ast::{BinaryOp, UnaryOp};
use crate::hir::{OwnershipMode, ResolvedBinding, ResolvedMatchMode, ResolvedMatchPattern};

/// Every expression in the shape above, with a negated initial total.
const READER_NODES: usize = 24;

pub(super) fn admit(function: &ResolvedFunction, nodes: &mut usize) -> bool {
    let Some(remaining) = nodes.checked_sub(READER_NODES) else {
        return false;
    };
    *nodes = remaining;
    // Dispatch guards each view with SPX_SLICE_U8_MAX_BYTES. Charge
    // the maximum trip count plus the call, and the one nonrecursive frame.
    crate::byte_ops::MAX_EXTERNAL_ROOT_BYTES < MAX_STEPS
        && FRAME_WEIGHT + READER_NODES <= MAX_STACK_WEIGHT
        && recognize(function).is_some()
}

/// Return the view and optional seed positions for the closed reader signature.
pub(super) fn positions(function: &ResolvedFunction) -> Option<(usize, Option<usize>)> {
    let view = |p: &hir::ResolvedParam| {
        p.ty == ResolvedType::SliceU8 && p.ownership == OwnershipMode::Borrow
    };
    let seed =
        |p: &hir::ResolvedParam| p.ty == ResolvedType::I64 && p.ownership == OwnershipMode::Value;
    match function.params.as_slice() {
        [v] if view(v) => Some((0, None)),
        [v, s] if view(v) && seed(s) => Some((0, Some(1))),
        [s, v] if seed(s) && view(v) => Some((1, Some(0))),
        _ => None,
    }
}

fn recognize(function: &ResolvedFunction) -> Option<()> {
    use ResolvedExprKind as E;
    use ResolvedStatement as S;
    let (view_position, seed_position) = positions(function)?;
    let view = &function.params[view_position];
    let seed = seed_position.map(|position| &function.params[position]);
    require(
        view.ty == ResolvedType::SliceU8
            && view.ownership == OwnershipMode::Borrow
            && function.return_type == ResolvedType::I64
            && function.effects.is_empty()
            && function.yields.is_none()
            && function.requires.is_empty()
            && function.ensures.is_empty()
            && needs_no_host_state(function)
            && typed(&function.body, &ResolvedType::I64),
    )?;

    let E::Block { statements, tail } = &function.body.kind else {
        return None;
    };
    let [S::Let {
        task: false,
        mutable: true,
        binding: index,
        value: start,
        ..
    }, S::Let {
        task: false,
        mutable: true,
        binding: total,
        value: initial,
        ..
    }, S::While {
        condition, body, ..
    }] = statements.as_slice()
    else {
        return None;
    };
    require(
        scalar_binding(index, &ResolvedType::Usize)
            && usize_literal(start, 0)
            && scalar_binding(total, &ResolvedType::I64)
            && seed.map_or_else(
                || initial_total(initial),
                |seed| reads(initial, &seed.id, &ResolvedType::I64),
            )
            && reads(tail, &total.id, &ResolvedType::I64),
    )?;

    // `index < byte_len(view)`
    let (left, right) = binary(condition, BinaryOp::Lt, &ResolvedType::Bool)?;
    let [measured] = intrinsic(right, crate::byte_ops::LEN_ID, &ResolvedType::Usize)? else {
        return None;
    };
    require(reads(left, &index.id, &ResolvedType::Usize) && reads_view(measured, &view.id))?;

    let E::Block { statements, tail } = &body.kind else {
        return None;
    };
    let [S::Let {
        task: false,
        mutable: false,
        binding: value,
        value: read,
        ..
    }, S::Assign {
        binding: updated,
        field: None,
        value: update,
        ..
    }, S::Assign {
        binding: advanced,
        field: None,
        value: advance,
        ..
    }] = statements.as_slice()
    else {
        return None;
    };
    require(
        typed(body, &ResolvedType::I64)
            && typed(tail, &ResolvedType::I64)
            && matches!(tail.kind, E::Int(0))
            && scalar_binding(value, &ResolvedType::I64)
            && updated.id == total.id
            && updated.ty == total.ty
            && advanced.id == index.id
            && advanced.ty == index.ty,
    )?;
    let byte = element(read, &view.id, &index.id)?;

    // `total <arithmetic> value`, in that order. Overflow and division by
    // zero stay ordinary checked failures of the task.
    let E::Binary { op, left, right } = &update.kind else {
        return None;
    };
    require(
        matches!(
            op,
            BinaryOp::Add | BinaryOp::Sub | BinaryOp::Mul | BinaryOp::Div | BinaryOp::Rem
        ) && typed(update, &ResolvedType::I64)
            && reads(left, &total.id, &ResolvedType::I64)
            && reads(right, &value.id, &ResolvedType::I64),
    )?;

    // `index + 1usize`
    let (left, right) = binary(advance, BinaryOp::Add, &ResolvedType::Usize)?;
    require(reads(left, &index.id, &ResolvedType::Usize) && usize_literal(right, 1))?;

    // With a repeated identity, one of the reads above could mean another value.
    let ids = [
        &view.id,
        &function.result_id,
        &index.id,
        &total.id,
        &value.id,
        &byte.id,
    ];
    require(
        ids.iter()
            .enumerate()
            .all(|(position, id)| !ids[..position].contains(id))
            && seed.is_none_or(|seed| !ids.contains(&&seed.id)),
    )
}

/// The payload binding of the exact match on `byte_get(view, index)`.
fn element<'a>(
    read: &'a ResolvedExpr,
    view: &hir::ValueId,
    index: &hir::ValueId,
) -> Option<&'a ResolvedBinding> {
    let ResolvedExprKind::Match {
        mode: ResolvedMatchMode::Value,
        scrutinee,
        arms,
    } = &read.kind
    else {
        return None;
    };
    require(typed(read, &ResolvedType::I64) && scrutinee.ty.is_compiler_byte_option())?;
    let [source, position] = intrinsic(scrutinee, crate::byte_ops::GET_ID, &scrutinee.ty)? else {
        return None;
    };
    require(reads_view(source, view) && reads(position, index, &ResolvedType::Usize))?;

    let [some, none] = arms.as_slice() else {
        return None;
    };
    require(some.guard.is_none() && none.guard.is_none())?;
    let [payload] = case_fields(&some.pattern, crate::prelude::OPTION_SOME_ID)? else {
        return None;
    };
    let [] = case_fields(&none.pattern, crate::prelude::OPTION_NONE_ID)? else {
        return None;
    };
    let byte = &payload.binding;
    let [converted] = intrinsic(
        &some.value,
        crate::string_ops::I64_FROM_U8_ID,
        &ResolvedType::I64,
    )?
    else {
        return None;
    };
    require(
        payload.field.as_str() == crate::prelude::OPTION_SOME_VALUE_ID
            && scalar_binding(byte, &ResolvedType::U8)
            && reads(converted, &byte.id, &ResolvedType::U8)
            && i64_literal(&none.value),
    )?;
    Some(byte)
}

/// The fields of a pattern for one exact case of the compiler's `Option`.
fn case_fields<'a>(
    pattern: &'a ResolvedMatchPattern,
    expected: &str,
) -> Option<&'a [hir::ResolvedMatchPatternField]> {
    match pattern {
        ResolvedMatchPattern::Variant {
            variant,
            case,
            fields,
        } if variant.as_str() == crate::prelude::OPTION_ID && case.as_str() == expected => {
            Some(fields)
        }
        _ => None,
    }
}

/// The arguments of a by-value call of one exact compiler operation.
fn intrinsic<'a>(
    expr: &'a ResolvedExpr,
    operation: &str,
    result: &ResolvedType,
) -> Option<&'a [ResolvedExpr]> {
    match &expr.kind {
        ResolvedExprKind::Call {
            callee,
            type_arguments,
            instance: None,
            args,
        } if callee.as_str() == operation && type_arguments.is_empty() && typed(expr, result) => {
            Some(args)
        }
        _ => None,
    }
}

fn binary<'a>(
    expr: &'a ResolvedExpr,
    expected: BinaryOp,
    result: &ResolvedType,
) -> Option<(&'a ResolvedExpr, &'a ResolvedExpr)> {
    match &expr.kind {
        ResolvedExprKind::Binary { op, left, right } if *op == expected && typed(expr, result) => {
            Some((left, right))
        }
        _ => None,
    }
}

fn typed(expr: &ResolvedExpr, ty: &ResolvedType) -> bool {
    expr.ownership == OwnershipMode::Value && expr.ty == *ty
}

fn scalar_binding(binding: &ResolvedBinding, ty: &ResolvedType) -> bool {
    binding.ownership == OwnershipMode::Value && binding.ty == *ty
}

fn reads(expr: &ResolvedExpr, id: &hir::ValueId, ty: &ResolvedType) -> bool {
    typed(expr, ty) && place_root(expr) == Some(id)
}

fn reads_view(expr: &ResolvedExpr, view: &hir::ValueId) -> bool {
    expr.ownership == OwnershipMode::Borrow
        && expr.ty == ResolvedType::SliceU8
        && place_root(expr) == Some(view)
}

fn usize_literal(expr: &ResolvedExpr, expected: u64) -> bool {
    typed(expr, &ResolvedType::Usize)
        && matches!(expr.kind, ResolvedExprKind::Usize(found) if found == expected)
}

fn i64_literal(expr: &ResolvedExpr) -> bool {
    typed(expr, &ResolvedType::I64) && matches!(expr.kind, ResolvedExprKind::Int(_))
}

/// A negative literal resolves to a negation of its magnitude.
fn initial_total(expr: &ResolvedExpr) -> bool {
    match &expr.kind {
        ResolvedExprKind::Unary {
            op: UnaryOp::Neg,
            value,
        } => typed(expr, &ResolvedType::I64) && i64_literal(value),
        _ => i64_literal(expr),
    }
}

fn require(condition: bool) -> Option<()> {
    condition.then_some(())
}
