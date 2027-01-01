//! Nonlexical terminal cleanup of ordinary byte-owning record parameters.
//! Execute a complete vector while its values are still available, either
//! before root block truncation or at the parameter-only call boundary.
use super::*;
use crate::cleanup_plan::{ExitContinuation, FinalizeAction, StatusLane, StorageId};

pub(super) enum Exit<'a> {
    Commit,
    Operation,
    Contract(&'a hir::ExpressionId),
}

pub(super) fn eligible(function: &ResolvedFunction) -> bool {
    let plan = &function.cleanup_plan;
    plan.lexical_control.is_none()
        && !plan.entry_state.live_owned_parameters.is_empty()
        && hir::is_scalar_resolved_type(&function.return_type)
        && function.yields.is_none()
        && function.params.iter().any(|p| {
            p.ownership == hir::OwnershipMode::Own && matches!(p.ty, ResolvedType::Nominal { .. })
        })
}

impl Evaluator<'_> {
    pub(in crate::interpreter) fn settle_byte_block(
        &self,
        block: &ResolvedExpr,
        frame: &mut Environment,
        base: usize,
        outcome: &Result<Value, Flow>,
    ) -> Result<(), Flow> {
        let Some(owner) = &frame.byte_cleanup_owner else {
            return Ok(());
        };
        let Some(function) = self.admitted.get(owner.as_str()) else {
            return Ok(());
        };
        if block.id != function.body.id
            || frame.slot_function != Some(function as *const ResolvedFunction as usize)
        {
            return Ok(());
        }
        // A commit cannot precede postconditions. A selected failure is
        // sticky. After truncation the call boundary cannot execute a vector
        // that named one of these locals a second time.
        match outcome {
            Ok(_) if function.ensures.is_empty() => {
                settle_at(function, frame, Exit::Commit, Some(base))?;
            }
            Err(Flow::Failure(_)) => {
                let _ = settle_at(function, frame, Exit::Operation, Some(base));
            }
            _ => {}
        }
        Ok(())
    }
}

pub(super) fn settle(
    function: &ResolvedFunction,
    frame: &mut Environment,
    exit: Exit<'_>,
) -> Result<(), Flow> {
    if frame.byte_cleanup_owner.is_none() {
        return Ok(());
    }
    settle_at(function, frame, exit, None)
}

fn settle_at(
    function: &ResolvedFunction,
    frame: &mut Environment,
    exit: Exit<'_>,
    local_base: Option<usize>,
) -> Result<(), Flow> {
    let plan = &function.cleanup_plan;
    // Every call has its own frame. For a failed call it is the caller's call
    // expression that selects its exit, even when the fault detail names an
    // arithmetic operation inside the callee.
    let selected = match exit {
        Exit::Commit => {
            let Some(root) = plan.regions.first() else {
                return Ok(());
            };
            plan.exits
                .get(root.normal_scope_end.0 as usize)
                .filter(|target| {
                    target.id == root.normal_scope_end
                        && root.parent.is_none()
                        && matches!(target.continuation, ExitContinuation::CommitResult { .. })
                        && target.leaves_regions.as_slice() == [root.id]
                })
        }
        Exit::Operation | Exit::Contract(_) => {
            let (expression, lane) = match exit {
                Exit::Operation => (
                    frame.failed_operation.as_ref(),
                    StatusLane::OperationFailure,
                ),
                Exit::Contract(id) => (Some(id), StatusLane::ContractFalse),
                Exit::Commit => unreachable!(),
            };
            let Some(expression) = expression else {
                return Ok(());
            };
            let mut matching = plan.exits.iter().filter(|target| {
                matches!(
                    &target.continuation, ExitContinuation::ReturnFailure {source}
                        if &source.expression == expression && source.lane == lane
                )
            });
            let target = matching.next();
            if matching.next().is_some() {
                return Ok(());
            }
            target
        }
    };
    let Some(target) = selected else {
        return Ok(());
    };
    let actions = &target.finalize_in_order;
    if let Some(base) = local_base {
        if !actions.iter().any(|action| {
            matches!(&action.source.storage, StorageId::Value(root)
                if frame.position(root).is_some_and(|index| index >= base))
        }) {
            return Ok(());
        }
    }
    if actions
        .iter()
        .all(|action| available(function, frame, action, local_base))
    {
        // The preflight excludes fused and partition storage, and ensures
        // every live record on each path is uniquely held. Moved ancestors
        // and leaves are tombstones, as for lexical cleanup.
        lexical_control::settle_actions_with_fused(frame, actions, None, None)?;
    }
    Ok(())
}

fn available(
    function: &ResolvedFunction,
    frame: &Environment,
    action: &FinalizeAction,
    local_base: Option<usize>,
) -> bool {
    let StorageId::Value(root) = &action.source.storage else {
        return false;
    };
    if action.active_case.is_some()
        || action.lifecycle_id.as_str() != crate::cleanup::BYTES_DROP_LIFECYCLE_ID
        || !(local_base.is_some_and(|base| {
            action.source.projections.is_empty()
                && frame.position(root).is_some_and(|index| index >= base)
        }) || function
            .params
            .iter()
            .any(|p| p.id == *root && p.ownership == hir::OwnershipMode::Own))
    {
        return false;
    }
    let Some(mut value) = frame.get(root) else {
        return false;
    };
    for field in &action.source.projections {
        let record = match value {
            Value::Moved => return true,
            Value::Record(record) => record,
            _ => return false,
        };
        if Arc::strong_count(record) != 1 || Arc::weak_count(record) != 0 {
            return false;
        }
        let Some(child) = record.fields.get(field) else {
            return false;
        };
        value = child;
    }
    match value {
        Value::Moved => true,
        Value::Bytes(bytes) => matches!(&bytes.bytes, construction_fusion::Backing::Ordinary(_)),
        _ => false,
    }
}
