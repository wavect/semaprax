//! Loop steps that no iteration reaches.
//!
//! A `for` advances a generated counter or iterator. When every path of the
//! authored body leaves the loop, no block evaluates that step, while the
//! authored status inventory still declares its failure source. Such a source
//! is the only one a plan may declare without a reference. The decision reads
//! typed HIR alone; the plan supplies only the set of referenced sources.
use super::*;
use crate::ast::LexicalExitKind;
use crate::hir::lexical_exit::ChildCursor;
use crate::hir::{ControlTarget, LoopLatchKind};

/// Whether unreachable counter steps account for every declared source that
/// `referenced` lacks. `count` is the number of distinct referenced sources.
/// Callers ask only after the two sets differed.
pub(super) fn explains_missing(
    function: &ResolvedFunction,
    count: usize,
    referenced: impl Fn(&StatusSourceId) -> bool,
    budget: &mut ReplayBudget,
) -> Result<bool, Diagnostic> {
    let declared = &function.cleanup_plan.status_sources;
    let Some(missing) = declared.len().checked_sub(count) else {
        return Ok(false);
    };
    budget.charge(function, declared.len(), "unreachable loop step sources")?;
    let mut present = 0usize;
    for source in declared {
        if referenced(&source.id) {
            present += 1;
        } else if !unreachable_step(function, &source.id, budget)? {
            return Ok(false);
        }
    }
    // Every referenced source is declared, and each declaration counts once.
    Ok(missing != 0 && present == count)
}

fn unreachable_step(
    function: &ResolvedFunction,
    source: &StatusSourceId,
    budget: &mut ReplayBudget,
) -> Result<bool, Diagnostic> {
    if source.lane == StatusLane::ContractFalse {
        return Ok(false);
    }
    let mut step = None;
    walk(function, budget, |expression| {
        let ResolvedExprKind::Block { statements, .. } = &expression.kind else {
            return false;
        };
        step = statements.iter().find_map(|statement| {
            let ResolvedStatement::LexicalWhile {
                condition,
                body,
                latch,
                ..
            } = statement
            else {
                return None;
            };
            let advance = lexical_hir::generated_advance(body, latch)?;
            (advance.id == source.expression).then(|| (condition, authored_body(body, latch)))
        });
        step.is_some()
    })?;
    let Some((condition, Some(authored))) = step else {
        return Ok(false);
    };
    if authored.ty != ResolvedType::Never {
        return Ok(false);
    }
    // A `continue` runs the step from its own exit.
    let mut continues = false;
    walk(function, budget, |expression| {
        continues = matches!(
            &expression.kind,
            ResolvedExprKind::LexicalExit {
                kind: LexicalExitKind::Continue,
                target: ControlTarget::Loop { site, .. },
                ..
            } if *site == condition.id
        );
        continues
    })?;
    Ok(!continues)
}

/// The authored body inside the generated wrapper. A view traversal binds the
/// item, the body and the counter; an owning one keeps only the body before
/// Next in its Yield arm.
fn authored_body<'a>(body: &'a ResolvedExpr, latch: &LoopLatchKind) -> Option<&'a ResolvedExpr> {
    let wrapper = match latch {
        LoopLatchKind::Condition => return None,
        LoopLatchKind::SourceForStep { .. } => body,
        LoopLatchKind::OwnedIteratorStep { .. } => lexical_hir::yield_arm(body)?.1,
    };
    let ResolvedExprKind::Block { statements, .. } = &wrapper.kind else {
        return None;
    };
    match (latch, statements.as_slice()) {
        (LoopLatchKind::SourceForStep { .. }, [_, ResolvedStatement::Let { value, .. }, _])
        | (LoopLatchKind::OwnedIteratorStep { .. }, [ResolvedStatement::Let { value, .. }]) => {
            Some(value)
        }
        _ => None,
    }
}

/// Visit the body in authored order until `found` answers. The cursor stack
/// has the admitted expression depth, and each visited node is charged.
fn walk<'a>(
    function: &'a ResolvedFunction,
    budget: &mut ReplayBudget,
    mut found: impl FnMut(&'a ResolvedExpr) -> bool,
) -> Result<(), Diagnostic> {
    const DEPTH: usize = 514;
    budget.reserve_bytes(
        function,
        std::mem::size_of::<[Option<ChildCursor<'_>>; DEPTH]>(),
        "unreachable loop step cursors",
    )?;
    let mut stack: [Option<ChildCursor<'a>>; DEPTH] = [None; DEPTH];
    stack[0] = Some(ChildCursor::new(&function.body));
    let mut len = 1usize;
    if found(&function.body) {
        return Ok(());
    }
    while len != 0 {
        let cursor = stack[len - 1].as_mut().expect("cursor retained");
        let Some(child) = cursor.next() else {
            len -= 1;
            continue;
        };
        budget.charge(function, 1, "unreachable loop step search")?;
        if found(child) {
            return Ok(());
        }
        if len == DEPTH {
            return Err(replay_error(
                function,
                "unreachable loop step search exceeds the admitted expression depth",
            ));
        }
        stack[len] = Some(ChildCursor::new(child));
        len += 1;
    }
    Ok(())
}
