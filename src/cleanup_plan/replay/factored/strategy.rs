//! Deferred lexical resources and exact post-authentication representation.
//! A resource plan or terminal census carries no equality/ownership authority.
//! Factored admission retains the independently rebuilt observation languages.
use super::*;

fn select_resource_representation(
    function: &ResolvedFunction,
    cfg_paths: usize,
    semantic_paths: usize,
    budget: &mut ReplayBudget,
) -> Result<bool, Diagnostic> {
    if matches!(budget.payer, AllocationPayer::ActiveBuilder) {
        return selected_builder_paid(function, cfg_paths, semantic_paths, budget);
    }
    // Ordinary replay after the active builder has ended uses the same
    // bounded comparison for large languages. Keep the existing selector
    // for small languages and the selected/reference reservation routes.
    if matches!(
        budget,
        ReplayBudget {
            payer: AllocationPayer::LegacyUnobserved,
            admission: AdmissionMode::Ordinary,
            ..
        }
    ) && cfg_paths.max(semantic_paths) > paired::BUILDER_FACTORED_PATH_THRESHOLD
    {
        selected_builder_paid(function, cfg_paths, semantic_paths, budget)
    } else {
        selected_paid(function, cfg_paths, semantic_paths, budget)
    }
}

// The enumerating census already resolved every target and checked its
// complete reachable graph for cycles. A complete census covering all blocks
// supplies the same preflight facts as the separate reachability walk.
pub(in crate::cleanup_plan::replay) fn select_from_enumerating_census(
    function: &ResolvedFunction,
    cfg: &CfgReplayBounds,
    semantic_paths: usize,
    budget: &ReplayBudget,
) -> bool {
    let wide = cfg.terminal_paths.max(semantic_paths) > paired::BUILDER_FACTORED_PATH_THRESHOLD;
    if matches!(budget.payer, AllocationPayer::ActiveBuilder)
        || (matches!(budget.payer, AllocationPayer::LegacyUnobserved)
            && budget.admission == AdmissionMode::Ordinary
            && wide)
    {
        return wide && cfg.all_blocks_reachable;
    }
    cfg.all_blocks_reachable
        && representation_candidate(function, cfg.terminal_paths, semantic_paths)
}

#[cfg(test)]
pub(in crate::cleanup_plan::replay) fn defer_enumerating_reservation(
    function: &ResolvedFunction,
    budget: &mut ReplayBudget,
) -> Result<bool, Diagnostic> {
    let cfg_paths = cfg_bounds::bounds(function, budget)?.terminal_paths;
    let semantic_paths = hir_terminal_path_bound(function)?;
    select_resource_representation(function, cfg_paths, semantic_paths, budget)
}

pub(in crate::cleanup_plan::replay) fn validate_with_deferred_index_storage<'hir>(
    program: &'hir dyn crate::cleanup::ReplayContext,
    function: &'hir ResolvedFunction,
    budget: &mut ReplayBudget,
    helpers: Option<&crate::loop_calls::byte_writer::ModuleIndex<'hir>>,
    continuations: Option<&mut continuation_storage::Storage<'hir>>,
) -> Result<bool, Diagnostic> {
    #[cfg(test)]
    let _operation = crate::bounded_output::stage_debits::operation_guard(
        crate::bounded_output::stage_debits::Operation::ReplayFactored,
    );
    #[cfg(feature = "unstable-workflow-profiling")]
    let _exclusive_operation = crate::bounded_output::exclusive_debits::operation_guard(
        crate::bounded_output::exclusive_debits::Operation::ReplayFactored,
    );
    let cfg_paths = branch_sensitive_cfg_bounds(function)?.terminal_paths;
    let semantic_paths = hir_terminal_path_bound(function)?;
    let selected = select_resource_representation(function, cfg_paths, semantic_paths, budget)?;
    #[cfg(test)]
    let continuations = {
        let mut continuations = continuations;
        if !selected
            || (cfg_paths <= ENUMERATION_CROSS_CHECK_THRESHOLD
                && semantic_paths <= ENUMERATION_CROSS_CHECK_THRESHOLD)
        {
            oracle_hook::cross_check_with_storage(
                program,
                function,
                budget,
                continuations.as_deref_mut(),
            )?;
        }
        continuations
    };
    if !selected {
        return Ok(false);
    }
    match compare_with_index_storage(program, function, budget, helpers, continuations) {
        Ok(Some(true)) => Ok(true),
        Ok(Some(false)) => Err(skeleton_mismatch(function)),
        Err(error)
            if cfg_paths <= MAX_REPLAY_PATHS
                && semantic_paths <= MAX_REPLAY_PATHS
                && (budget.refusal_spent || crate::bounded_output::active_refused()) =>
        {
            Err(error)
        }
        verdict => {
            if cfg_paths <= MAX_REPLAY_PATHS && semantic_paths <= MAX_REPLAY_PATHS {
                // Enumeration still fits; an attempted factored comparison
                // keeps every work and physical debit already spent.
                // This function's enumeration was deliberately not held at
                // program entry. Keep all factored debits and acquire its full
                // original reservation before the fallback can consume it.
                let upper = skeleton_work_upper(program, function)?;
                reserve_enumerated(function, budget, upper)?;
                return Ok(false);
            }
            // Any resource refusal of the factored attempt (work text names a
            // "budget"; a physical/builder refusal is recorded as spent or
            // ACTIVE-refused) is the same over-limit verdict. Which resource
            // runs out first must not select the reported reason.
            match verdict {
                Err(error)
                    if !error.message.contains("budget")
                        && !budget.refusal_spent
                        && !crate::bounded_output::active_refused() =>
                {
                    Err(error)
                }
                _ => path_summary::path_budget_errors(function, cfg_paths, semantic_paths)
                    .map(|()| false),
            }
        }
    }
}

#[cfg(test)]
#[path = "strategy/compact_receiving.rs"]
mod compact_receiving;

/// Selected from actual lexical HIR before an enumerating census may refuse.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::cleanup_plan::replay) enum ResourceStrategy {
    EnumeratedUpper,
    DeferredLexical,
}
pub(in crate::cleanup_plan::replay) fn provisional(
    function: &ResolvedFunction,
) -> ResourceStrategy {
    if lexical_cert::requires_lexical(function) {
        ResourceStrategy::DeferredLexical
    } else {
        ResourceStrategy::EnumeratedUpper
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Number {
    Known(u64),
    ArithmeticOverflow,
}
impl Number {
    fn add(self, other: Self) -> Self {
        match (self, other) {
            (Self::Known(left), Self::Known(right)) => left
                .checked_add(right)
                .map_or(Self::ArithmeticOverflow, Self::Known),
            _ => Self::ArithmeticOverflow,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct TerminalCounts {
    success: Number,
    failure: Number,
    latch: Number,
}
impl TerminalCounts {
    const ZERO: Self = Self {
        success: Number::Known(0),
        failure: Number::Known(0),
        latch: Number::Known(0),
    };
    fn add(self, other: Self) -> Self {
        Self {
            success: self.success.add(other.success),
            failure: self.failure.add(other.failure),
            latch: self.latch.add(other.latch),
        }
    }
    fn terminal(terminal: SkeletonTerminal) -> Self {
        let mut counts = Self::ZERO;
        *match terminal {
            SkeletonTerminal::Success => &mut counts.success,
            SkeletonTerminal::Failure => &mut counts.failure,
            SkeletonTerminal::LoopLatch => &mut counts.latch,
        } = Number::Known(1);
        counts
    }
    fn census(self) -> Census {
        match self.success.add(self.failure).add(self.latch) {
            Number::Known(total) if total <= MAX_REPLAY_PATHS as u64 => Census::Known {
                classes: self,
                total,
            },
            Number::Known(total) => Census::Exceeded {
                classes: self,
                total,
            },
            Number::ArithmeticOverflow => Census::ArithmeticOverflow { classes: self },
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Census {
    Known { classes: TerminalCounts, total: u64 },
    Exceeded { classes: TerminalCounts, total: u64 },
    ArithmeticOverflow { classes: TerminalCounts },
}

#[derive(Clone, Copy)]
struct Cursor {
    node: usize,
    next: usize,
    counts: TerminalCounts,
}

/// Count all accepted routes without inspecting observation values. Duplicate
/// epsilon and labelled movements contribute separately. A cycle is refused,
/// not saturated; each overflowing terminal class remains explicitly unknown.
fn census(
    function: &ResolvedFunction,
    built: &BuiltComparison,
    root: usize,
    budget: &mut ReplayBudget,
) -> Result<Census, Diagnostic> {
    let nodes = &built.automaton.nodes;
    if root >= nodes.len() || built.sink >= nodes.len() {
        return Err(replay_error(
            function,
            "factored census has an unknown root or sink",
        ));
    }
    if !nodes[built.sink].moves().is_empty() || !nodes[built.sink].epsilon().is_empty() {
        return Err(replay_error(
            function,
            "exact census sink has outgoing movements",
        ));
    }
    let initialization = nodes
        .len()
        .checked_mul(2)
        .ok_or_else(|| replay_error(function, "exact census initialization work overflowed"))?;
    budget.charge(
        function,
        initialization,
        "exact census color and class initialization",
    )?;
    budget.reserve_array::<u8>(function, nodes.len(), "exact census node colors")?;
    budget.reserve_array::<TerminalCounts>(
        function,
        nodes.len(),
        "exact census terminal classes",
    )?;
    budget.reserve_array::<Cursor>(function, nodes.len(), "exact census traversal frontier")?;
    let mut colors = vec![0u8; nodes.len()];
    let mut counts = vec![TerminalCounts::ZERO; nodes.len()];
    let mut frontier = Vec::with_capacity(nodes.len());
    budget.charge(function, 2, "exact census root and release")?;
    colors[root] = 1;
    frontier.push(Cursor {
        node: root,
        next: 0,
        counts: TerminalCounts::ZERO,
    });
    while let Some(cursor) = frontier.last_mut() {
        let node = &nodes[cursor.node];
        let moves = node
            .epsilon()
            .len()
            .checked_add(node.moves().len())
            .ok_or_else(|| replay_error(function, "exact census movement count overflowed"))?;
        if cursor.next == moves {
            budget.charge(function, 1, "exact census completed node")?;
            counts[cursor.node] = cursor.counts;
            colors[cursor.node] = 2;
            frontier.pop();
            continue;
        }
        budget.charge(function, 1, "exact census route")?;
        let index = cursor.next;
        let target = if index < node.epsilon().len() {
            node.epsilon()[index]
        } else {
            let (label, target) = &node.moves()[index - node.epsilon().len()];
            if let Label::End(terminal) = label {
                if *target != built.sink {
                    return Err(replay_error(
                        function,
                        "exact census terminal differs from its sink",
                    ));
                }
                cursor.counts = cursor.counts.add(TerminalCounts::terminal(*terminal));
                cursor.next += 1;
                continue;
            }
            *target
        };
        let color = colors
            .get(target)
            .ok_or_else(|| replay_error(function, "exact census movement has an unknown target"))?;
        match color {
            0 => {
                if frontier.len() == frontier.capacity() {
                    return Err(replay_error(
                        function,
                        "exact census frontier exceeds node count",
                    ));
                }
                // The parent cursor keeps this edge pending until the exact
                // child count is memoized. Only active ancestors are gray.
                budget.charge(function, 2, "exact census child and release")?;
                colors[target] = 1;
                frontier.push(Cursor {
                    node: target,
                    next: 0,
                    counts: TerminalCounts::ZERO,
                });
            }
            1 => return Err(replay_error(function, "exact census reached a cycle")),
            2 => {
                cursor.counts = cursor.counts.add(counts[target]);
                cursor.next += 1;
            }
            _ => unreachable!("census owns its colors"),
        }
    }
    Ok(counts[root].census())
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::cleanup_plan::replay) enum Strategy {
    Enumerated,
    LexicalFactored,
    RefusedArithmeticOverflow,
}

struct Candidate {
    built: BuiltComparison,
    hir: Census,
    plan: Census,
    strategy: Strategy,
}
impl Candidate {
    #[cfg(test)]
    fn reconstruct(
        program: &dyn ReplayContext,
        function: &ResolvedFunction,
        budget: &mut ReplayBudget,
    ) -> Result<Self, Diagnostic> {
        if function.cleanup_plan.lexical_control.is_none() {
            return Err(replay_error(
                function,
                "lexical strategy requires a lexical function",
            ));
        }
        let built = build_comparison(program, function, budget, None, None)?;
        Self::from_built(function, built, budget)
    }
    fn from_built(
        function: &ResolvedFunction,
        built: BuiltComparison,
        budget: &mut ReplayBudget,
    ) -> Result<Self, Diagnostic> {
        let hir = census(function, &built, built.hir_root, budget)?;
        let plan = census(function, &built, built.plan_root, budget)?;
        let strategy = match (hir, plan) {
            (Census::ArithmeticOverflow { .. }, _) | (_, Census::ArithmeticOverflow { .. }) => {
                Strategy::RefusedArithmeticOverflow
            }
            (Census::Known { .. }, Census::Known { .. }) => Strategy::Enumerated,
            _ => Strategy::LexicalFactored,
        };
        // No equality or ownership authority follows from this census.
        // The backing remains owned and charged through the selected proof.
        Ok(Self {
            built,
            hir,
            plan,
            strategy,
        })
    }
}

#[cfg(test)]
#[path = "strategy/activation_tests.rs"]
mod activation_tests;
#[cfg(test)]
#[path = "strategy/before_fitting.rs"]
mod before_fitting;
#[cfg(test)]
#[path = "strategy/coverage_tests.rs"]
mod coverage_tests;
#[cfg(test)]
#[path = "strategy/fitting_tests.rs"]
mod fitting_tests;
#[cfg(test)]
#[path = "strategy/hostile_tests.rs"]
mod hostile_tests;
#[cfg(test)]
#[path = "strategy/tests.rs"]
mod tests;

/// Called only after structural IDs, HIR/certificates, acyclicity and the
/// unchanged exact ownership-state replay have authenticated the lexical plan.
pub(in crate::cleanup_plan::replay) fn validate_authenticated(
    program: &dyn ReplayContext,
    function: &ResolvedFunction,
    budget: &mut ReplayBudget,
    helpers: Option<&crate::loop_calls::byte_writer::ModuleIndex<'_>>,
    expression_count: usize,
) -> Result<(), Diagnostic> {
    #[cfg(test)]
    if compact_receiving::before_requested() {
        return compact_receiving::before::validate_authenticated(
            program,
            function,
            budget,
            helpers,
            expression_count,
        );
    }
    // Explicit test forcing retains the complete old double-enumeration receiver.
    // Shipping builds construct no forwarding Result or borrowed arguments here.
    #[cfg(test)]
    if forced_strategy() == Some(Strategy::Enumerated) {
        return before_fitting::validate_authenticated(
            program,
            function,
            budget,
            helpers,
            expression_count,
        );
    }
    let built = build_comparison(program, function, budget, helpers, None)?;
    let mut candidate = Candidate::from_built(function, built, budget)?;
    // A large exact language uses the weighted proof within the ordinary
    // ledger. The enumeration ceiling still governs the retained enumerator.
    // Select from the authenticated graph counts before acquiring any
    // enumeration allowance, independently of the remaining work balance.
    // A total beyond `u64` is far above every enumeration ceiling. The weighted
    // proof checks its own multiplicities and never needs the total.
    if budget.selected()
        || candidate.strategy == Strategy::RefusedArithmeticOverflow
        || matches!(
            (&candidate.hir, &candidate.plan),
            (Census::Known { total: hir, .. }, Census::Known { total: plan, .. })
                if *hir > ENUMERATION_CROSS_CHECK_THRESHOLD as u64
                    || *plan > ENUMERATION_CROSS_CHECK_THRESHOLD as u64
        )
    {
        candidate.strategy = Strategy::LexicalFactored;
    }
    #[cfg(test)]
    if let Some(forced) = forced_strategy() {
        candidate.strategy = forced;
    }
    match candidate.strategy {
        Strategy::Enumerated => {
            if budget.selected() {
                return Err(replay_error(
                    function,
                    "selected physical replay requires its metered factored strategy",
                ));
            }
            // Preserve the complete legacy enumerating admission/preflight and
            // held reservation. The proof below reuses this exact Candidate;
            // no held skeleton units are refunded or lent to canonical work.
            let upper =
                lexical_census::validate_size_budget_and_skeleton(program, function, || {
                    Ok(expression_count)
                })?;
            reserve_enumerated(function, budget, upper)?;
        }
        Strategy::LexicalFactored => {}
        Strategy::RefusedArithmeticOverflow => unreachable!("overflow chose the weighted proof"),
    }
    // No ActiveBuilder-only paired proof here: its work differed from the
    // canonical proof below (see factored::compare_with_index_storage).
    // Both admission classes now consume the independently built exact language.
    // Counts never authenticate equality. This tail is the complete existing
    // weighted proof, with all original root/invocation/receiver payments.
    let BuiltComparison {
        automaton,
        sink,
        hir_root,
        plan_root,
    } = &candidate.built;
    let mut canonical = canonical_shared::inline_singleton::Canonicalizer::new(automaton, *sink);
    if budget.pays_allocations() {
        budget.reserve_bytes(
            function,
            canonical_shared::inline_singleton::Canonicalizer::COLD_NODE_CONTROLS,
            "factored cold terminal node predicate",
        )?;
    }
    if canonical.cold_dead_node(*hir_root) {
        budget.reserve_array::<(usize, u64)>(function, 1, "lexical HIR weighted root")?;
        let hir = canonical.id_for_comparison(function, vec![(*hir_root, 1)], budget);
        #[cfg(test)]
        instrumentation::phase(function, budget, "HIR canonicalization", None);
        let hir = hir?;
        budget.reserve_array::<(usize, u64)>(function, 1, "lexical plan weighted root")?;
        let plan = canonical.id_for_comparison(function, vec![(*plan_root, 1)], budget);
        #[cfg(test)]
        instrumentation::phase(function, budget, "plan canonicalization", None);
        return match (hir, plan?) {
            (Some(hir), Some(plan)) if hir == plan => Ok(()),
            (Some(_), Some(_)) => Err(skeleton_mismatch(function)),
            _ => Err(replay_error(
                function,
                "cleanup replay factored trace multiplicity overflowed",
            )),
        };
    }
    if budget.pays_allocations() {
        budget.reserve_bytes(
            function,
            canonical_shared::closure_receiving::ClosureReceiving::DIRECT_CONTROLS,
            "factored held closure invocation controls",
        )?;
    }
    let mut receiving =
        canonical_shared::closure_receiving::ClosureReceiving::from_prepaid(function, budget);
    budget.reserve_array::<(usize, u64)>(function, 1, "lexical HIR weighted root")?;
    let hir =
        canonical.id_with_compact_receiving(function, vec![(*hir_root, 1)], budget, &mut receiving);
    #[cfg(test)]
    instrumentation::phase(function, budget, "HIR canonicalization", None);
    let hir = hir?;
    budget.reserve_array::<(usize, u64)>(function, 1, "lexical plan weighted root")?;
    let plan = canonical.id_with_compact_receiving(
        function,
        vec![(*plan_root, 1)],
        budget,
        &mut receiving,
    );
    #[cfg(test)]
    instrumentation::phase(function, budget, "plan canonicalization", None);
    let plan = plan?;
    match (hir, plan) {
        (Some(hir), Some(plan)) if hir == plan => Ok(()),
        (Some(_), Some(_)) => Err(skeleton_mismatch(function)),
        _ => Err(replay_error(
            function,
            "cleanup replay factored trace multiplicity overflowed",
        )),
    }
}

/// Add this function's enumerating reservation to the held program pool; never
/// overwrite a reservation belonging to another function and never refund.
pub(in crate::cleanup_plan::replay) fn reserve_enumerated(
    function: &ResolvedFunction,
    budget: &mut ReplayBudget,
    upper: usize,
) -> Result<(), Diagnostic> {
    let held = budget
        .skeleton_remaining
        .checked_add(upper)
        .ok_or_else(|| replay_error(function, "cleanup replay skeleton reservation overflowed"))?;
    let remaining = budget.remaining.checked_sub(upper).ok_or_else(|| {
        replay_error(
            function,
            "cleanup replay skeleton-work preflight exceeds the global budget",
        )
    })?;
    budget.skeleton_remaining = held;
    budget.remaining = remaining;
    Ok(())
}

#[cfg(test)]
thread_local! {
    static FORCED_STRATEGY: std::cell::Cell<Option<Strategy>> = const { std::cell::Cell::new(None) };
}
#[cfg(test)]
fn forced_strategy() -> Option<Strategy> {
    FORCED_STRATEGY.with(std::cell::Cell::get)
}
#[cfg(test)]
pub(in crate::cleanup_plan::replay) fn with_strategy<T>(
    strategy: Strategy,
    operation: impl FnOnce() -> T,
) -> T {
    struct Restore(Option<Strategy>);
    impl Drop for Restore {
        fn drop(&mut self) {
            FORCED_STRATEGY.with(|cell| cell.set(self.0));
        }
    }
    let restore = Restore(FORCED_STRATEGY.with(|cell| cell.replace(Some(strategy))));
    let result = operation();
    drop(restore);
    result
}
