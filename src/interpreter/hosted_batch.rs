//! Invocation-local, sequential batching of the checked hosted command lane.
use super::*;
use crate::hosted_interpreter::{
    settle_publication, HostedBudgetedCommandResult, HostedCommandBudget, HostedCommandInput,
    HostedCommandResult, HostedPolicyCommandResult, HostedPublicationPolicy,
};

const MAX_ITEMS: usize = 64;
const MAX_BATCH_INPUT_BYTES: usize = 1024 * 1024;
const MAX_BATCH_OUTPUT_BYTES: usize = MAX_ITEMS * 65_536;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct HostedBatchLimits {
    pub max_steps_per_item: usize,
    pub max_total_steps: usize,
    pub max_total_output_bytes: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HostedBatchStop {
    TotalSteps,
    TotalOutputBytes,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum HostedBatchItem {
    Executed(HostedPolicyCommandResult),
    OutputLimit(HostedPolicyCommandResult),
    NotRun(HostedBatchStop),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HostedBatchResult {
    pub items: Vec<HostedBatchItem>,
    pub steps_used: usize,
    pub output_bytes: usize,
    pub stopped: Option<HostedBatchStop>,
}

/// Preflight every item, then execute in order with fresh invocation-local state.
pub fn execute_language_command_batch(
    program: &hir::ResolvedProgram,
    entry_id: &str,
    inputs: &[HostedCommandInput],
    limits: HostedBatchLimits,
    budget: &HostedCommandBudget,
    policy: &HostedPublicationPolicy,
) -> Result<HostedBatchResult, Vec<Diagnostic>> {
    if inputs.is_empty()
        || inputs.len() > MAX_ITEMS
        || limits.max_total_steps > MAX_STEPS_LIMIT.saturating_mul(MAX_ITEMS)
        || limits.max_total_output_bytes > MAX_BATCH_OUTPUT_BYTES
    {
        return Err(vec![option_error(
            "invalid hosted command batch limits".to_owned(),
        )]);
    }
    let first = &inputs[0];
    let prepared = prepare_hosted_command(
        program,
        entry_id,
        &first.arguments,
        &first.stdin,
        limits.max_steps_per_item,
        Some(budget),
        false,
        None,
    )?;
    let mut total_input = 0usize;
    for input in inputs {
        validate_hosted_input(&input.arguments, &input.stdin, limits.max_steps_per_item)?;
        total_input = input
            .arguments
            .iter()
            .try_fold(input.stdin.len(), |sum, arg| sum.checked_add(arg.len()))
            .and_then(|n| total_input.checked_add(n))
            .ok_or_else(|| {
                vec![argument_error(
                    "hosted batch input length overflowed".to_owned(),
                )]
            })?;
        if total_input > MAX_BATCH_INPUT_BYTES {
            return Err(vec![argument_error(
                "hosted batch input exceeds aggregate limit".to_owned(),
            )]);
        }
    }
    // Validate closure inventories before any item can run; each evaluator owns
    // its fresh copy and cannot retain an earlier item's mutable state.
    closures::checked_functions(program).map_err(|error| vec![error])?;
    let mut remaining = limits.max_total_steps;
    let mut output_bytes = 0usize;
    let mut stopped = None;
    let mut items = Vec::with_capacity(inputs.len());
    for input in inputs {
        if let Some(reason) = stopped {
            items.push(HostedBatchItem::NotRun(reason));
            continue;
        }
        if remaining == 0 {
            stopped = Some(HostedBatchStop::TotalSteps);
            items.push(HostedBatchItem::NotRun(HostedBatchStop::TotalSteps));
            continue;
        }
        let item_steps = remaining.min(limits.max_steps_per_item);
        let (evaluation, stdout, stderr, observation) = execute_prepared_hosted_command(
            program,
            &prepared,
            &input.arguments,
            &input.stdin,
            item_steps,
            Some(budget.clone()),
            HostedExtras::default(),
        )?;
        remaining = remaining
            .checked_sub(evaluation.steps_used)
            .ok_or_else(|| vec![guard_error("hosted batch fuel accounting overflowed")])?;
        let completed = matches!(
            evaluation.outcome,
            CommandEvaluationOutcome::ReturnedBool(_)
        );
        let result = HostedBudgetedCommandResult {
            entry_id: entry_id.to_owned(),
            completed,
            command: HostedCommandResult {
                evaluation,
                stdout,
                stderr,
            },
            budget: observation.expect("batch command has budget"),
        };
        let mut settled = settle_publication(result, policy);
        let length = settled
            .result
            .command
            .stdout
            .len()
            .checked_add(settled.result.command.stderr.len());
        let total = length.and_then(|n| output_bytes.checked_add(n));
        if total.is_none_or(|n| n > limits.max_total_output_bytes) {
            settled.result.command.stdout = Vec::new();
            settled.result.command.stderr = Vec::new();
            settled.result.completed = false;
            settled.result.command.evaluation.outcome = CommandEvaluationOutcome::GuardError(
                "hosted batch output limit exceeded".to_owned(),
            );
            stopped = Some(HostedBatchStop::TotalOutputBytes);
            items.push(HostedBatchItem::OutputLimit(settled));
        } else {
            output_bytes = total.expect("bounded output sum");
            items.push(HostedBatchItem::Executed(settled));
        }
    }
    Ok(HostedBatchResult {
        items,
        steps_used: limits.max_total_steps - remaining,
        output_bytes,
        stopped,
    })
}
