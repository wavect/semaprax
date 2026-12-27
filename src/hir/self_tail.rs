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

/// The self tail calls of `function`, or none when any part of the function is
/// outside the scalar profile. Every other call keeps the call-depth limit.
pub(crate) fn sites(function: &ResolvedFunction) -> Vec<&ResolvedExpr> {
    // `ensures` runs after the callee returns, so such a call is not last. An
    // effect may be metered per frame. A cleanup slot is an owned value.
    if !function.ensures.is_empty()
        || !function.effects.is_empty()
        || function.yields.is_some()
        || !function.cleanup_plan.slots.is_empty()
        || !is_scalar_resolved_type(&function.return_type)
        || !function
            .params
            .iter()
            .all(|param| is_scalar_resolved_type(&param.ty))
    {
        return Vec::new();
    }
    let mut sites = Vec::new();
    let mut pending = vec![(&function.body, true)];
    pending.extend(function.requires.iter().map(|clause| (clause, false)));
    while let Some((expression, tail)) = pending.pop() {
        // Only scalar values may exist in the frame. An owned String, a view or
        // an aggregate anywhere keeps the whole function on ordinary calls.
        if expression.ty != ResolvedType::Never && !is_scalar_resolved_type(&expression.ty) {
            return Vec::new();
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
                            return Vec::new();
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
            _ => return Vec::new(),
        }
    }
    sites
}
