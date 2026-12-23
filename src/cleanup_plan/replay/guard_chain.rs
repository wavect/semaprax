//! Skeleton-work headroom for scalar matches with guards.
//!
//! The path census treats the arms of a scalar match as alternatives. A
//! guard that answers `false` continues with the next arm instead, so its
//! outcomes multiply along the chain and the census is too low for the match
//! and for every expression around it. The CFG census follows each guard edge.
//! Every partial skeleton path extends to at least one terminal path, so the
//! CFG count bounds the active paths at any point of the chain.
use super::*;
use crate::hir::lexical_exit::ChildCursor;

/// Units per arm and path: selection and rejection (8), the true, false and
/// terminal guard continuations (24), and the selected value (8).
const ARM_WORK: usize = 40;
/// Continuation, sequencing and completed-transfer units per child.
const CHILD_WORK: usize = 16;

#[derive(Clone, Copy)]
struct Frame<'a> {
    cursor: ChildCursor<'a>,
    children: usize,
    guarded: bool,
}

/// Extra reservation for a function's guarded scalar matches. It is zero for
/// a function without one, whose reservation stays as it was.
pub(super) fn work_upper(
    function: &ResolvedFunction,
    terminal_paths: usize,
) -> Result<usize, Diagnostic> {
    const DEPTH: usize = 514;
    let mut units = 0usize;
    let mut stack: [Option<Frame<'_>>; DEPTH] = [None; DEPTH];
    for root in function
        .requires
        .iter()
        .chain(std::iter::once(&function.body))
        .chain(&function.ensures)
    {
        stack[0] = Some(enter(root));
        let mut len = 1usize;
        while len != 0 {
            let frame = stack[len - 1].as_mut().expect("guard chain frame retained");
            if let Some(child) = frame.cursor.next() {
                frame.children += 1;
                if len == DEPTH {
                    return Err(replay_error(
                        function,
                        "guard chain census exceeds the admitted expression depth",
                    ));
                }
                stack[len] = Some(enter(child));
                len += 1;
                continue;
            }
            let frame = *frame;
            len -= 1;
            if !frame.guarded {
                continue;
            }
            let arms = match &frame.cursor.expression().kind {
                ResolvedExprKind::Match { arms, .. } => arms.len(),
                _ => 0,
            };
            units = units
                .saturating_add(arms.saturating_mul(ARM_WORK))
                .saturating_add(frame.children.saturating_add(1).saturating_mul(CHILD_WORK));
            if len != 0 {
                stack[len - 1]
                    .as_mut()
                    .expect("guard chain frame retained")
                    .guarded = true;
            }
        }
    }
    checked_skeleton_mul(function, units, terminal_paths.max(1))
}

fn enter(expression: &ResolvedExpr) -> Frame<'_> {
    let guarded = matches!(
        &expression.kind,
        ResolvedExprKind::Match { scrutinee, arms, .. }
            if crate::hir::is_refutable_match_scalar(&scrutinee.ty)
                && arms.iter().any(|arm| arm.guard.is_some())
    );
    Frame {
        cursor: ChildCursor::new(expression),
        children: 0,
        guarded,
    }
}
