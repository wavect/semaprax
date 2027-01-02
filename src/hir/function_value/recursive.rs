//! The one self-recursive shape that may carry a callable value.
//!
//! The function forwards its only callback unchanged and lowers one `i64`
//! parameter below a positive guard, so each chain of self calls ends. The
//! proof covers only the edge from the function to itself: the caller must still
//! refuse every longer cycle and every function that a callable value can enter.
//! It grants no frames: a function with a callable parameter has no
//! `hir::self_tail` site, so each self call counts against the call-depth limit.
//!
//! See docs/FUNCTION-VALUES-V1.md, "Bounded recursion with a fixed callback".

use super::{is_signature, private_helper_signature, scalar};
use crate::ast::BinaryOp;
use crate::hir::{
    push_resolved_expression_children_in_authored_order, OwnershipMode, ResolvedExpr,
    ResolvedExprKind, ResolvedFunction, ResolvedStatement, ResolvedType, ValueId,
};

/// Whether every self call of `function` has the admitted shape.
pub(super) fn admits(function: &ResolvedFunction) -> bool {
    if !private_helper_signature(function)
        || function.yields.is_some()
        || !scalar(&function.return_type)
    {
        return false;
    }
    let mut callbacks = function
        .params
        .iter()
        .enumerate()
        .filter(|(_, param)| !scalar(&param.ty));
    let (Some((callback, param)), None) = (callbacks.next(), callbacks.next()) else {
        return false;
    };
    is_signature(&param.ty)
        && function
            .requires
            .iter()
            .chain(&function.ensures)
            .all(|clause| contract_is_closed(function, clause))
        && (0..function.params.len()).any(|measure| {
            function.params[measure].ty == ResolvedType::I64
                && decreases(function, callback, measure)
        })
}

/// A contract has no guard of its own, so it may not take part in the recursion.
fn contract_is_closed(function: &ResolvedFunction, clause: &ResolvedExpr) -> bool {
    let mut pending = vec![clause];
    while let Some(expression) = pending.pop() {
        match &expression.kind {
            ResolvedExprKind::Call { callee, .. } if *callee == function.id => return false,
            ResolvedExprKind::Closure { .. }
            | ResolvedExprKind::FunctionReference { .. }
            | ResolvedExprKind::Invoke { .. } => return false,
            _ => {}
        }
        push_resolved_expression_children_in_authored_order(expression, &mut pending);
    }
    true
}

fn decreases(function: &ResolvedFunction, callback: usize, measure: usize) -> bool {
    let callback_id = &function.params[callback].id;
    let measure_id = &function.params[measure].id;
    // The flag says that the measure is positive wherever the expression runs.
    let mut pending = vec![(&function.body, false)];
    let mut children = Vec::new();
    while let Some((expression, positive)) = pending.pop() {
        match &expression.kind {
            ResolvedExprKind::Call {
                callee,
                type_arguments,
                instance,
                args,
            } if *callee == function.id => {
                if !positive
                    || instance.is_some()
                    || !type_arguments.is_empty()
                    || args.len() != function.params.len()
                    || !reads(&args[callback], callback_id)
                    || !steps_down(&args[measure], measure_id)
                {
                    return false;
                }
            }
            ResolvedExprKind::Invoke { callable, .. } if !reads(callable, callback_id) => {
                return false;
            }
            ResolvedExprKind::Closure { .. } | ResolvedExprKind::FunctionReference { .. } => {
                return false;
            }
            ResolvedExprKind::Block { statements, .. }
            | ResolvedExprKind::VecConstructor { statements, .. }
                if statements.iter().any(|statement| {
                    matches!(statement, ResolvedStatement::Assign { binding, .. }
                        if binding.id == *callback_id || binding.id == *measure_id)
                }) =>
            {
                return false;
            }
            ResolvedExprKind::If {
                condition,
                then_branch,
                else_branch,
            } => {
                let (then_positive, else_positive) = match compares_zero(condition, measure_id) {
                    Some(BinaryOp::Gt) => (true, positive),
                    Some(BinaryOp::Le) => (positive, true),
                    _ => (positive, positive),
                };
                pending.push((condition, positive));
                pending.push((then_branch, then_positive));
                pending.push((else_branch, else_positive));
                continue;
            }
            _ => {}
        }
        push_resolved_expression_children_in_authored_order(expression, &mut children);
        pending.extend(children.drain(..).map(|child| (child, positive)));
    }
    true
}

fn reads(expression: &ResolvedExpr, id: &ValueId) -> bool {
    expression.ownership == OwnershipMode::Value
        && matches!(&expression.kind, ResolvedExprKind::Place(place)
            if place.root == *id && place.projections.is_empty())
}

/// The operator of `measure <op> 0`.
fn compares_zero(condition: &ResolvedExpr, measure: &ValueId) -> Option<BinaryOp> {
    match &condition.kind {
        ResolvedExprKind::Binary { op, left, right }
            if reads(left, measure) && matches!(right.kind, ResolvedExprKind::Int(0)) =>
        {
            Some(*op)
        }
        _ => None,
    }
}

/// `measure - k` with a literal `k > 0`. It cannot overflow for a positive
/// measure.
fn steps_down(argument: &ResolvedExpr, measure: &ValueId) -> bool {
    matches!(&argument.kind, ResolvedExprKind::Binary { op: BinaryOp::Sub, left, right }
        if reads(left, measure) && matches!(right.kind, ResolvedExprKind::Int(step) if step > 0))
}

#[cfg(test)]
mod tests;
