//! Direct self tail calls that every engine runs in the caller's frame.
//!
//! This one classification decides which calls reuse the frame. The
//! interpreter, native C11 and both Core Wasm emitters read it and jump back to
//! the function entry after call-depth admission, so the engines cannot
//! disagree about where the 256-frame limit applies. The resolved program, the
//! semantic graph and canonical source keep the authored call.
//!
//! See docs/SELF-TAIL-CALLS-V1.md for the admitted shape.

use super::{
    is_refutable_match_scalar, is_scalar_resolved_type, ResolvedExpr, ResolvedExprKind,
    ResolvedFunction, ResolvedStatement, ResolvedType,
};
use crate::ast::{BinaryOp, LexicalExitKind};
use std::collections::BTreeSet;

/// The self tail calls of `function`, or none when any part of the function is
/// outside the scalar profile. Every other call keeps the call-depth limit.
pub(crate) fn sites(function: &ResolvedFunction) -> Vec<&ResolvedExpr> {
    classify(function).unwrap_or_default()
}

/// Why a direct self call keeps the frame of its caller. All but `AfterCall`
/// and `Generic` hold for the whole function.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RetainedFrame {
    /// The function qualifies, but this call is not its whole result.
    AfterCall,
    /// The call enters an instance of a generic function.
    Generic,
    Postcondition,
    Effects,
    Yields,
    /// The function has a cleanup slot.
    OwnedValue,
    /// A parameter or the result is no Copy scalar.
    Signature,
    /// The body or a `requires` has a value or form outside the profile.
    Expression,
}

/// The direct self calls of `function` that are none of its [`sites`], for
/// advisory reviews. The body of a closure is a separate callable.
pub fn retained_self_calls(function: &ResolvedFunction) -> Vec<(&ResolvedExpr, RetainedFrame)> {
    let (reused, outside) = match classify(function) {
        Ok(sites) => (sites, RetainedFrame::AfterCall),
        Err(reason) => (Vec::new(), reason),
    };
    let reused: BTreeSet<_> = reused.into_iter().map(std::ptr::from_ref).collect();
    let mut retained = Vec::new();
    super::function_value::walk(function, |expression| {
        if let ResolvedExprKind::Call {
            callee, instance, ..
        } = &expression.kind
        {
            if *callee == function.id && !reused.contains(&std::ptr::from_ref(expression)) {
                let reason = if instance.is_some() {
                    RetainedFrame::Generic
                } else {
                    outside
                };
                retained.push((expression, reason));
            }
        }
    });
    retained
}

fn classify(function: &ResolvedFunction) -> Result<Vec<&ResolvedExpr>, RetainedFrame> {
    // `ensures` runs after the callee returns, so such a call is not last. An
    // effect may be metered per frame. A cleanup slot is an owned value.
    if !function.ensures.is_empty() {
        return Err(RetainedFrame::Postcondition);
    }
    if !function.effects.is_empty() {
        return Err(RetainedFrame::Effects);
    }
    if function.yields.is_some() {
        return Err(RetainedFrame::Yields);
    }
    if !function.cleanup_plan.slots.is_empty() {
        return Err(RetainedFrame::OwnedValue);
    }
    if !is_scalar_resolved_type(&function.return_type)
        || !function
            .params
            .iter()
            .all(|param| is_scalar_resolved_type(&param.ty))
    {
        return Err(RetainedFrame::Signature);
    }
    let mut sites = Vec::new();
    let mut pending = vec![(&function.body, true)];
    pending.extend(function.requires.iter().map(|clause| (clause, false)));
    while let Some((expression, tail)) = pending.pop() {
        // Only scalar values may exist in the frame. An owned String, a view or
        // an aggregate anywhere keeps the whole function on ordinary calls.
        if expression.ty != ResolvedType::Never && !is_scalar_resolved_type(&expression.ty) {
            return Err(RetainedFrame::Expression);
        }
        match &expression.kind {
            ResolvedExprKind::Int(_)
            | ResolvedExprKind::Int32(_)
            | ResolvedExprKind::Uint32(_)
            | ResolvedExprKind::Char(_)
            | ResolvedExprKind::Uint8(_)
            | ResolvedExprKind::Usize(_)
            | ResolvedExprKind::Float32(_)
            | ResolvedExprKind::Float64(_)
            | ResolvedExprKind::Bool(_)
            | ResolvedExprKind::Place(_) => {}
            ResolvedExprKind::Unary { value, .. } => pending.push((value, false)),
            ResolvedExprKind::Binary { op, left, right } => {
                pending.push((left, false));
                // The selected right operand of a lazy operator is its result.
                let lazy = matches!(op, BinaryOp::And | BinaryOp::Or);
                pending.push((right, tail && lazy));
            }
            ResolvedExprKind::If {
                condition,
                then_branch,
                else_branch,
            } => {
                pending.push((condition, false));
                pending.push((then_branch, tail));
                pending.push((else_branch, tail));
            }
            ResolvedExprKind::Match {
                scrutinee, arms, ..
            } if is_refutable_match_scalar(&scrutinee.ty) => {
                pending.push((scrutinee, false));
                for arm in arms {
                    pending.extend(arm.guard.as_deref().map(|guard| (guard, false)));
                    pending.push((&arm.value, tail));
                }
            }
            ResolvedExprKind::LexicalExit { kind, value, .. } => {
                let returns = *kind == LexicalExitKind::Return;
                pending.extend(value.as_deref().map(|value| (value, returns)));
            }
            ResolvedExprKind::Block {
                statements,
                tail: last,
            } => {
                for statement in statements {
                    match statement {
                        ResolvedStatement::Let { value, .. }
                        | ResolvedStatement::Assign {
                            field: None, value, ..
                        }
                        | ResolvedStatement::CopyDiscard { value, .. } => {
                            pending.push((value, false));
                        }
                        ResolvedStatement::While {
                            condition, body, ..
                        }
                        | ResolvedStatement::LexicalWhile {
                            condition, body, ..
                        } => {
                            pending.push((condition, false));
                            pending.push((body, false));
                        }
                        ResolvedStatement::Assign { .. } | ResolvedStatement::Unsafe { .. } => {
                            return Err(RetainedFrame::Expression);
                        }
                    }
                }
                pending.push((last, tail));
            }
            ResolvedExprKind::Call {
                callee,
                instance,
                args,
                ..
            } => {
                if tail
                    && instance.is_none()
                    && *callee == function.id
                    && args.len() == function.params.len()
                {
                    sites.push(expression);
                }
                pending.extend(args.iter().map(|argument| (argument, false)));
            }
            _ => return Err(RetainedFrame::Expression),
        }
    }
    Ok(sites)
}
