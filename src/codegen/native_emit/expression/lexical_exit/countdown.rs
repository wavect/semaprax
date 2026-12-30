//! Narrow structural admission for a scalar countdown fold.

use crate::ast::BinaryOp;
use crate::hir::{
    OwnershipMode, ResolvedExpr, ResolvedExprKind, ResolvedFunction, ResolvedStatement,
    ResolvedType, ValueId,
};

fn place(expression: &ResolvedExpr) -> Option<&ValueId> {
    if expression.ownership != OwnershipMode::Value {
        return None;
    }
    match &expression.kind {
        ResolvedExprKind::Place(place) if place.projections.is_empty() => Some(&place.root),
        _ => None,
    }
}

fn integer(expression: &ResolvedExpr, expected: i64) -> bool {
    expression.ty == ResolvedType::I64
        && expression.ownership == OwnershipMode::Value
        && matches!(expression.kind, ResolvedExprKind::Int(value) if value == expected)
}

pub(super) fn eligible(
    function: &ResolvedFunction,
    condition: &ResolvedExpr,
    body: &ResolvedExpr,
    ordinary: impl FnOnce(&crate::hir::DeclarationId) -> bool,
) -> bool {
    if !function.effects.is_empty()
        || function.yields.is_some()
        || !function.cleanup.slots.is_empty()
        || !function.cleanup.flags.is_empty()
        || !function.cleanup_plan.slots.is_empty()
        || !function.loan_plan.loans.is_empty()
        || !function.loan_plan.endpoints.is_empty()
        || !function.loan_plan.edges.is_empty()
        || function.params.iter().any(|p| {
            p.ownership != OwnershipMode::Value
                || !matches!(p.ty, ResolvedType::I64 | ResolvedType::Bool)
        })
    {
        return false;
    }
    let ResolvedExprKind::Binary {
        op: BinaryOp::Gt,
        left,
        right,
    } = &condition.kind
    else {
        return false;
    };
    if condition.ty != ResolvedType::Bool
        || condition.ownership != OwnershipMode::Value
        || left.ty != ResolvedType::I64
        || !integer(right, 0)
    {
        return false;
    }
    let Some(counter) = place(left) else {
        return false;
    };
    if function.params.iter().any(|p| &p.id == counter) {
        return false;
    }
    let ResolvedExprKind::Block { statements, tail } = &body.kind else {
        return false;
    };
    if body.ty != ResolvedType::I64 || body.ownership != OwnershipMode::Value || !integer(tail, 0) {
        return false;
    }
    let [ResolvedStatement::Assign {
        binding: count,
        field: None,
        value: decrement,
        ..
    }, ResolvedStatement::Assign {
        binding: accumulator,
        field: None,
        value: step,
        ..
    }] = statements.as_slice()
    else {
        return false;
    };
    if &count.id != counter
        || count.ty != ResolvedType::I64
        || count.ownership != OwnershipMode::Value
        || accumulator.id == count.id
        || accumulator.ty != ResolvedType::I64
        || accumulator.ownership != OwnershipMode::Value
        || decrement.ty != ResolvedType::I64
        || decrement.ownership != OwnershipMode::Value
    {
        return false;
    }
    let ResolvedExprKind::Binary {
        op: BinaryOp::Sub,
        left,
        right,
    } = &decrement.kind
    else {
        return false;
    };
    if left.ty != ResolvedType::I64 || place(left) != Some(counter) || !integer(right, 1) {
        return false;
    }
    let ResolvedExprKind::Call {
        callee,
        type_arguments,
        instance,
        args,
    } = &step.kind
    else {
        return false;
    };
    if step.ty != ResolvedType::I64
        || step.ownership != OwnershipMode::Value
        || !type_arguments.is_empty()
        || instance.is_some()
        || args.len() > 4
        || !ordinary(callee)
    {
        return false;
    }
    let mut reads_counter = false;
    let mut reads_accumulator = false;
    for arg in args {
        if arg.ownership != OwnershipMode::Value {
            return false;
        }
        match (&arg.ty, &arg.kind) {
            (ResolvedType::I64, ResolvedExprKind::Int(_))
            | (ResolvedType::Bool, ResolvedExprKind::Bool(_)) => {}
            (ResolvedType::I64 | ResolvedType::Bool, ResolvedExprKind::Place(p))
                if p.projections.is_empty() =>
            {
                if (&p.root == counter || p.root == accumulator.id) && arg.ty != ResolvedType::I64 {
                    return false;
                }
                reads_counter |= &p.root == counter;
                reads_accumulator |= p.root == accumulator.id;
            }
            _ => return false,
        }
    }
    reads_counter && reads_accumulator
}
