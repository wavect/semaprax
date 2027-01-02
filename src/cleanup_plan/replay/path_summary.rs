use super::*;

/// A decision-only CFG with no cleanup state has no path-dependent state to
/// replay. Its edge expressions, reachability, regions, exits and result source
/// are already checked structurally by the caller, so enumerating every
/// combination of lazy boolean outcomes would add no cleanup evidence.
pub(super) fn cleanup_plan_requires_path_replay(function: &ResolvedFunction) -> bool {
    let plan = &function.cleanup_plan;
    !plan.slots.is_empty()
        || !plan.entry_state.live_owned_parameters.is_empty()
        || !plan.entry_state.conditional_owned_parameters.is_empty()
        || plan
            .blocks
            .iter()
            .any(|block| !block.transitions.is_empty())
        || plan
            .exits
            .iter()
            .any(|exit| !exit.finalize_in_order.is_empty())
}

pub(super) fn cleanup_inert_path_product_can_be_summarized(
    function: &ResolvedFunction,
) -> Result<bool, Diagnostic> {
    if cleanup_plan_requires_path_replay(function) {
        return Ok(false);
    }
    let cfg_paths = branch_sensitive_cfg_bounds(function)?.terminal_paths;
    let semantic_paths = hir_terminal_path_bound(function)?;
    Ok(cfg_paths > MAX_REPLAY_PATHS && semantic_paths > MAX_REPLAY_PATHS)
}

pub(super) const STATUS_ONLY_PATH_SUMMARY_THRESHOLD: usize = 512;
const CLEANUP_INERT_EDGE_SUMMARY_THRESHOLD: usize = 1_024;

pub(super) fn cleanup_inert_large_decisions_can_be_summarized(function: &ResolvedFunction) -> bool {
    !cleanup_plan_requires_path_replay(function)
        && function.cleanup_plan.edges.len() > CLEANUP_INERT_EDGE_SUMMARY_THRESHOLD
}

// A straight-line borrowed range chain has one success spine and one
// immediate failure exit per call. Match the complete ordered skeleton
// directly against HIR. Replaying every prefix separately is quadratic.
// Ordinary inventory, status, reachability, edge and exit validation still
// run. Any other shape must go through the general comparison.
fn linear_ranges(function: &ResolvedFunction) -> bool {
    use crate::cleanup_plan::ExitTargetId;
    use ResolvedExprKind as K;
    let plan = &function.cleanup_plan;
    let n = plan.status_sources.len();
    let K::Block { statements, tail } = &function.body.kind else {
        return false;
    };
    let [region] = plan.regions.as_slice() else {
        return false;
    };
    if !(16..=crate::byte_ops::MAX_RANGE_DEPTH).contains(&n)
        || statements.len() > n * 3 + 1
        || !function.requires.is_empty()
        || !function.ensures.is_empty()
        || function.return_type != ResolvedType::Usize
        || !matches!(function.params.as_slice(), [p] if p.ty == ResolvedType::SliceU8 && p.ownership == OwnershipMode::Borrow)
        || plan.schema != CLEANUP_PLAN_SCHEMA_V4
        || plan.lexical_control.is_some()
        || !plan.slots.is_empty()
        || !plan.entry_state.live_owned_parameters.is_empty()
        || !plan.entry_state.conditional_owned_parameters.is_empty()
        || region.id != CleanupRegionId(0)
        || region.parent.is_some()
        || !region.slots.is_empty()
        || region.normal_scope_end != ExitTargetId(n as u32)
        || plan.blocks.len() != 2 * n + 1
        || plan.edges.len() != 2 * n
        || plan.exits.len() != n + 1
        || plan.entry != BlockId(0)
    {
        return false;
    }
    let mut previous = &function.params[0].id;
    let place = |expr: &ResolvedExpr, root: &crate::hir::ValueId| matches!(&expr.kind, K::Place(p) if p.projections.is_empty() && &p.root == root);
    let committed = |i: usize, expr: &ResolvedExpr| {
        let block = &plan.blocks[i];
        block.id.0 as usize == i
            && block.region == region.id
            && matches!(block.transitions.as_slice(),
                [CleanupTransition::CallCommit { call, arguments }] if call == &expr.id && arguments.is_empty())
    };
    let exits = |block: usize, index: usize| {
        let exit = &plan.exits[index];
        exit.id.0 as usize == index
            && exit.from.0 as usize == block
            && exit.leaves_regions.as_slice() == [region.id]
            && exit.finalize_in_order.is_empty()
            && plan.blocks[block].terminator == CleanupTerminator::Exit(exit.id)
    };
    let mut i = 0;
    let mut current = 0;
    for stmt in statements {
        let ResolvedStatement::Let {
            task: false,
            mutable: false,
            value,
            binding,
            ..
        } = stmt
        else {
            return false;
        };
        if binding.ty != ResolvedType::SliceU8 {
            return false;
        }
        if place(value, previous) {
            previous = &binding.id;
            continue;
        }
        let K::ByteRange {
            operation,
            source,
            start,
            end,
        } = &value.kind
        else {
            return false;
        };
        if i >= n
            || operation.as_str() != crate::byte_ops::RANGE_ID
            || !place(source, previous)
            || !matches!(start.kind, K::Usize(_))
            || !matches!(end.kind, K::Usize(_))
        {
            return false;
        }
        let status = &plan.status_sources[i];
        let ok = &plan.edges[2 * i];
        let err = &plan.edges[2 * i + 1];
        let failed = &plan.blocks[2 * i + 2];
        if status.id.expression != value.id
            || status.id.lane != StatusLane::OperationFailure
            || !matches!(&status.producer, StatusProducer::PropagatedCall { callee } if callee == operation)
            || !committed(current, value)
            || !matches!(&plan.blocks[current].terminator, CleanupTerminator::Branch(edges)
                if edges.as_slice() == [ok.id, err.id])
            || ok.id.0 as usize != 2 * i
            || err.id.0 as usize != 2 * i + 1
            || ok.from.0 as usize != current
            || err.from != ok.from
            || ok.to.0 as usize != 2 * i + 1
            || err.to.0 as usize != 2 * i + 2
            || !matches!(&ok.condition, EdgeCondition::StatusZero(s) if s == &status.id)
            || !matches!(&err.condition, EdgeCondition::StatusNonzero(s) if s == &status.id)
            || failed.id != err.to
            || failed.region != region.id
            || !matches!(failed.transitions.as_slice(), [CleanupTransition::SelectFailure{source}] if source == &status.id)
            || !exits(2 * i + 2, i)
            || !matches!(&plan.exits[i].continuation, ExitContinuation::ReturnFailure{source} if source == &status.id)
        {
            return false;
        }
        previous = &binding.id;
        current = 2 * i + 1;
        i += 1;
    }
    i == n
        && matches!(&tail.kind, K::Call { callee, args, instance: None, type_arguments }
        if callee.as_str() == crate::byte_ops::LEN_ID && type_arguments.is_empty()
        && matches!(args.as_slice(), [arg] if place(arg,previous)))
        && committed(current, tail)
        && exits(current, n)
        && matches!(&plan.exits[n].continuation, ExitContinuation::CommitResult {
            source: CleanupResultSource::Scalar { expression } } if expression == &function.body.id)
}

/// Long scalar sequences can have one checked-status failure path per
/// statement. Every retained suffix repeats its complete successful prefix,
/// even though the plan carries no ownership state. Above the bounded exact
/// replay window, the independent status-source, edge, exit, reachability and
/// sticky-selection validators are the canonical summary for this shape.
pub(super) fn status_only_paths_can_be_summarized(function: &ResolvedFunction) -> bool {
    let plan = &function.cleanup_plan;
    linear_ranges(function)
        || plan.status_sources.len() > STATUS_ONLY_PATH_SUMMARY_THRESHOLD
            && plan.slots.is_empty()
            && plan.entry_state.live_owned_parameters.is_empty()
            && plan.entry_state.conditional_owned_parameters.is_empty()
            && plan
                .blocks
                .iter()
                .flat_map(|block| &block.transitions)
                .all(|transition| matches!(transition, CleanupTransition::SelectFailure { .. }))
            && plan
                .exits
                .iter()
                .all(|exit| exit.finalize_in_order.is_empty())
}

pub(super) fn plan_structure_units(plan: &crate::cleanup_plan::CleanupPlan) -> usize {
    let mut units = plan
        .slots
        .len()
        .saturating_add(plan.status_sources.len())
        .saturating_add(plan.blocks.len())
        .saturating_add(plan.edges.len())
        .saturating_add(plan.regions.len())
        .saturating_add(plan.exits.len());
    for block in &plan.blocks {
        units = units.saturating_add(block.transitions.len());
    }
    for exit in &plan.exits {
        units = units
            .saturating_add(exit.leaves_regions.len())
            .saturating_add(exit.finalize_in_order.len());
    }
    units
}

pub(super) fn validate_replay_size_budget(function: &ResolvedFunction) -> Result<(), Diagnostic> {
    let structure_units = plan_structure_units(&function.cleanup_plan);
    if structure_units > MAX_REPLAY_WORK_UNITS {
        return Err(replay_error(
            function,
            "cleanup replay structure exceeds the global work budget",
        ));
    }
    if status_only_paths_can_be_summarized(function)
        || cleanup_inert_large_decisions_can_be_summarized(function)
    {
        return Ok(());
    }
    let cfg = branch_sensitive_cfg_bounds(function)?;
    let semantic_paths = hir_terminal_path_bound(function)?;
    if !cleanup_plan_requires_path_replay(function)
        && cfg.terminal_paths > MAX_REPLAY_PATHS
        && semantic_paths > MAX_REPLAY_PATHS
    {
        return Ok(());
    }
    // The factored skeleton comparison grows with distinct cleanup states,
    // not with the product of independent decisions, and charges its own work.
    if super::factored::selected_paid(
        function,
        cfg.terminal_paths,
        semantic_paths,
        &mut ReplayBudget::new(),
    )? {
        return Ok(());
    }
    path_budget_errors(function, cfg.terminal_paths, semantic_paths)?;
    let expression_units = expression_facts(function)?.len();
    if cfg.work.saturating_add(expression_units) > MAX_REPLAY_WORK_UNITS {
        return Err(replay_error(
            function,
            "cleanup replay combined path/work bound exceeds the global budget",
        ));
    }
    Ok(())
}

/// The enumerating comparison's path budget.
pub(super) fn path_budget_errors(
    function: &ResolvedFunction,
    cfg_paths: usize,
    semantic_paths: usize,
) -> Result<(), Diagnostic> {
    if cfg_paths > MAX_REPLAY_PATHS {
        return Err(replay_error(
            function,
            format_args!(
                "cleanup replay found {} terminal control-flow paths, exceeding the {} path \
                 budget: path count multiplies combinatorially (2^N) when N branch outcomes are \
                 combined independently within one function, not additively with branch count, \
                 so splitting into smaller functions only helps if it removes that combination \
                 -- restructure the branches to be mutually exclusive (a single dispatch chain, \
                 at most one branch executed per call) or combine their results across separate \
                 calls instead",
                cfg_paths, MAX_REPLAY_PATHS
            ),
        ));
    }
    if semantic_paths > MAX_REPLAY_PATHS {
        return Err(replay_error(
            function,
            format_args!(
                "cleanup replay found {semantic_paths} semantic terminal paths, exceeding the \
                 {MAX_REPLAY_PATHS} path budget: path count multiplies combinatorially (2^N) \
                 when N branch outcomes are combined independently within one function, not \
                 additively with branch count, so splitting into smaller functions only helps \
                 if it removes that combination -- restructure the branches to be mutually \
                 exclusive (a single dispatch chain, at most one branch executed per call) or \
                 combine their results across separate calls instead"
            ),
        ));
    }
    Ok(())
}

pub(super) fn has_active_paths(paths: &[ExprSkeletonPath]) -> bool {
    paths.iter().any(|path| !path.failed && !path.residual)
}

/// An or-pattern arm of a variant match is selected through one decision per
/// alternative, so every path through its value repeats once per alternative.
pub(super) fn or_arm_path_counts(
    expression: &ResolvedExpr,
    child_index: usize,
    result: HirPathCounts,
) -> HirPathCounts {
    let ResolvedExprKind::Match { arms, .. } = &expression.kind else {
        return result;
    };
    let alternatives = child_index
        .checked_sub(1)
        .and_then(|arm| arms.get(arm))
        .and_then(|arm| arm.pattern.case_iter())
        .map_or(1, |cases| cases.len());
    HirPathCounts {
        normal: result.normal.saturating_mul(alternatives),
        failed: result.failed.saturating_mul(alternatives),
        residual: result.residual.saturating_mul(alternatives),
    }
}
