//! Lexical current preflight; complete old caller/preflight remain independent.
use super::*;
#[cfg(test)]
macro_rules! with_program_backing {
    ($program:ident, $full:ident, $budget:ident, $functions:expr, $owner:ident; $continuation:block) => {{
        let mut total = 0usize;
        let mut first = None;
        for function in $functions {
            first.get_or_insert(function);
            // Actual lexical HIR selects a deferred resource plan before the
            // capped enumerating census. This is no proof or zero-work estimate.
            if factored::strategy::provisional(function)
                == factored::strategy::ResourceStrategy::DeferredLexical
            {
                continue;
            }
            let function_upper = skeleton_work_upper($program, function)?;
            total = total.checked_add(function_upper).ok_or_else(|| {
                replay_error(
                    function,
                    "cleanup replay program-wide skeleton-work preflight overflowed",
                )
            })?;
            if total > MAX_REPLAY_WORK_UNITS {
                return Err(replay_error(
                    function,
                    "cleanup replay program-wide skeleton-work preflight exceeds the global budget",
                ));
            }
        }
        if let Some(function) = first {
            $budget.reserve_skeleton(function, total)?;
            $budget.reserve_bytes(
                function,
                expression_facts::arena::invocation::Backing::ACQUISITION_BYTES,
                "invocation fact backing acquisition and returned receiver",
            )?;
            let mut $owner = expression_facts::arena::invocation::Backing::acquire(
                $full,
                function,
                &mut $budget,
            )?;
            $continuation
        } else {
            // No owner-shaped Option/Result/return packet exists on this path.
            // The caller publishes its same original Result<(),Diagnostic>.
            Ok(())
        }
    }};
}

macro_rules! with_program_status_backing {
    ($program:ident, $full:ident, $budget:ident, $functions:expr, $owner:ident, $first:ident; $continuation:block) => {{
        // The enumerating bounds share one pool, paid by the program.
        let mut total = 0usize;
        let mut largest = (0usize, None);
        let mut first = None;
        for function in $functions {
            first.get_or_insert(function);
            // Actual lexical HIR selects a deferred resource plan before the
            // capped enumerating census. This is no proof or zero-work estimate.
            if factored::strategy::provisional(function)
                == factored::strategy::ResourceStrategy::DeferredLexical
            {
                continue;
            }
            let function_upper =
                skeleton_work_upper_with_selection($program, function, Some(&$budget))?;
            total = total.checked_add(function_upper).ok_or_else(|| {
                replay_error(
                    function,
                    "cleanup replay program-wide skeleton-work preflight overflowed",
                )
            })?;
            if function_upper > largest.0 {
                largest = (function_upper, Some(function));
            }
            if function_upper > MAX_REPLAY_WORK_UNITS {
                return Err(replay_error(
                    function,
                    "cleanup replay skeleton-work preflight exceeds the global budget",
                ));
            }
        }
        if let Some($first) = first {
            if total > $budget.remaining {
                return Err(program_refusal(largest.1.unwrap_or($first)));
            }
            $budget.reserve_skeleton($first, total)?;
            $budget.reserve_bytes(
                $first,
                expression_facts::arena::invocation::Backing::ACQUISITION_BYTES,
                "invocation fact backing acquisition and returned receiver",
            )?;
            let mut $owner =
                expression_facts::arena::invocation::Backing::acquire($full, $first, &mut $budget)?;
            $continuation
        } else {
            // No owner-shaped Option/Result/return packet exists on this path.
            // The caller publishes its same original Result<(),Diagnostic>.
            Ok(())
        }
    }};
}

/// Units every program has in addition to `MAX_REPLAY_WORK_UNITS`, for each byte
/// of its written function bodies. An instance of a generic function adds none.
const WORK_PER_BYTE: usize = 2_048;

fn program_refusal(function: &ResolvedFunction) -> Diagnostic {
    replay_error(function, "program-wide cleanup work budget exhausted")
}

/// What the program has left. One function takes at most the fixed limit.
struct ProgramWork<'a> {
    left: usize,
    largest: (usize, Option<&'a ResolvedFunction>),
}
impl<'a> ProgramWork<'a> {
    fn check(
        &mut self,
        function: &'a ResolvedFunction,
        budget: &mut ReplayBudget,
        replay: impl FnOnce(&mut ReplayBudget) -> Result<(), Diagnostic>,
    ) -> Result<(), Diagnostic> {
        let given = self.left.min(MAX_REPLAY_WORK_UNITS);
        budget.remaining = given;
        let result = replay(budget);
        let used = given - budget.remaining;
        self.left -= used;
        if used > self.largest.0 {
            self.largest = (used, Some(function));
        }
        result.map_err(|refusal| {
            if given < MAX_REPLAY_WORK_UNITS
                && refusal
                    .message
                    .contains("cleanup replay work budget exhausted")
            {
                return program_refusal(self.largest.1.unwrap_or(function));
            }
            refusal
        })
    }
}

pub(in crate::cleanup_plan) fn validate_program_context(
    program: &dyn crate::cleanup::ReplayContext,
) -> Result<(), Diagnostic> {
    let full = program.full_program().ok_or_else(|| {
        Diagnostic::io(
            "SPX-H006",
            "allocation replay requires the held complete program",
        )
    })?;
    let _scope = crate::program_scope::enter(full);
    let mut budget = ReplayBudget::new();
    budget.remaining =
        crate::cleanup_plan::work_limit::allowance(full, MAX_REPLAY_WORK_UNITS, WORK_PER_BYTE);
    let helpers = ordinary_renewals::index(full, &mut budget)?;
    with_program_status_backing!(program, full, budget,
        program.functions().iter().chain(program.function_instances().iter().map(|instance| &instance.function)),
        fact_backing, first_status_function; {
    budget.reserve_bytes(first_status_function, expression_facts::receiving::StatusBacking::ACQUISITION_BYTES,
        "invocation status backing acquisition and receiving")?;
    let mut status_backing = expression_facts::receiving::StatusBacking::acquire(full, first_status_function, &mut budget)?;
    let mut continuations = continuation_storage::Storage::for_program(full, &mut budget)?;
    let mut work = ProgramWork { left: budget.remaining, largest: (0, None) };
    #[cfg(test)]
    let mut diagnostic_ordinal = 0usize;
    for function in program.functions() {
        #[cfg(test)]
        let _debit_function = {
            let scope = debit_routes::function(diagnostic_ordinal, false, function.id.as_str());
            diagnostic_ordinal = diagnostic_ordinal.saturating_add(1);
            scope
        };
        #[cfg(feature = "unstable-workflow-profiling")]
        let _paid_structure = budget.paid_phase(PaidPhase::ReplayStructure);
        work.check(function, &mut budget, |budget| {
            expression_facts::receiving::validate_structure_with_status_backing(
                program,
                function,
                budget,
                Some(&helpers),
                Some(&mut continuations),
                &mut fact_backing,
                &mut status_backing,
            )?;
            if !status_backing.complete_into(program, function, budget) {
                return Err(status_backing.take_error());
            }
            Ok(())
        })?;
    }
    #[cfg(test)]
    let mut diagnostic_instance = 0usize;
    for instance in program.function_instances() {
        #[cfg(test)]
        let _debit_function = {
            let scope =
                debit_routes::function(diagnostic_instance, true, instance.function.id.as_str());
            diagnostic_instance = diagnostic_instance.saturating_add(1);
            scope
        };
        #[cfg(feature = "unstable-workflow-profiling")]
        let _paid_structure = budget.paid_phase(PaidPhase::ReplayStructure);
        work.check(&instance.function, &mut budget, |budget| {
            expression_facts::receiving::validate_structure_with_status_backing(
                program,
                &instance.function,
                budget,
                Some(&helpers),
                Some(&mut continuations),
                &mut fact_backing,
                &mut status_backing,
            )?;
            if !status_backing.complete_into(program, &instance.function, budget) {
                return Err(status_backing.take_error());
            }
            Ok(())
        })?;
    }
    Ok(())
    })
}

#[cfg(test)]
pub(in crate::cleanup_plan) fn before_status_backing_validate_program_context(
    program: &dyn crate::cleanup::ReplayContext,
) -> Result<(), Diagnostic> {
    let full = program.full_program().ok_or_else(|| {
        Diagnostic::io(
            "SPX-H006",
            "allocation replay requires the held complete program",
        )
    })?;
    let mut budget = ReplayBudget::new();
    let helpers = ordinary_renewals::index(full, &mut budget)?;
    with_program_backing!(program, full, budget,
        program.functions().iter().chain(program.function_instances().iter().map(|instance| &instance.function)),
        fact_backing; {
    let mut continuations = continuation_storage::Storage::for_program(full, &mut budget)?;
    #[cfg(test)]
    let mut diagnostic_ordinal = 0usize;
    for function in program.functions() {
        #[cfg(test)]
        let _debit_function = {
            let scope = debit_routes::function(diagnostic_ordinal, false, function.id.as_str());
            diagnostic_ordinal = diagnostic_ordinal.saturating_add(1);
            scope
        };
        #[cfg(feature = "unstable-workflow-profiling")]
        let _paid_structure = budget.paid_phase(PaidPhase::ReplayStructure);
        expression_facts::receiving::validate_structure_with_fact_backing(
            program,
            function,
            &mut budget,
            Some(&helpers),
            Some(&mut continuations),
            &mut fact_backing,
        )?;
    }
    #[cfg(test)]
    let mut diagnostic_instance = 0usize;
    for instance in program.function_instances() {
        #[cfg(test)]
        let _debit_function = {
            let scope =
                debit_routes::function(diagnostic_instance, true, instance.function.id.as_str());
            diagnostic_instance = diagnostic_instance.saturating_add(1);
            scope
        };
        #[cfg(feature = "unstable-workflow-profiling")]
        let _paid_structure = budget.paid_phase(PaidPhase::ReplayStructure);
        expression_facts::receiving::validate_structure_with_fact_backing(
            program,
            &instance.function,
            &mut budget,
            Some(&helpers),
            Some(&mut continuations),
            &mut fact_backing,
        )?;
    }
    Ok(())
    })
}

#[cfg(test)]
pub(in crate::cleanup_plan) fn before_invocation_validate_program_context(
    program: &dyn crate::cleanup::ReplayContext,
) -> Result<(), Diagnostic> {
    let full = program.full_program().ok_or_else(|| {
        Diagnostic::io(
            "SPX-H006",
            "allocation replay requires the held complete program",
        )
    })?;
    let mut budget = ReplayBudget::new();
    let helpers = ordinary_renewals::index(full, &mut budget)?;
    reserve_program_skeleton_work(
        program,
        program.functions().iter().chain(
            program
                .function_instances()
                .iter()
                .map(|instance| &instance.function),
        ),
        &mut budget,
    )?;
    let mut continuations = continuation_storage::Storage::for_program(full, &mut budget)?;
    #[cfg(test)]
    let mut diagnostic_ordinal = 0usize;
    for function in program.functions() {
        #[cfg(test)]
        let _debit_function = {
            let scope = debit_routes::function(diagnostic_ordinal, false, function.id.as_str());
            diagnostic_ordinal = diagnostic_ordinal.saturating_add(1);
            scope
        };
        #[cfg(feature = "unstable-workflow-profiling")]
        let _paid_structure = budget.paid_phase(PaidPhase::ReplayStructure);
        validate_structure_with_budget_storage(
            program,
            function,
            &mut budget,
            Some(&helpers),
            Some(&mut continuations),
        )?;
    }
    #[cfg(test)]
    let mut diagnostic_instance = 0usize;
    for instance in program.function_instances() {
        #[cfg(test)]
        let _debit_function = {
            let scope =
                debit_routes::function(diagnostic_instance, true, instance.function.id.as_str());
            diagnostic_instance = diagnostic_instance.saturating_add(1);
            scope
        };
        #[cfg(feature = "unstable-workflow-profiling")]
        let _paid_structure = budget.paid_phase(PaidPhase::ReplayStructure);
        validate_structure_with_budget_storage(
            program,
            &instance.function,
            &mut budget,
            Some(&helpers),
            Some(&mut continuations),
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod before_status_receivers;
#[cfg(test)]
pub(in crate::cleanup_plan) use before_status_receivers::validate_program_context as before_941_validate_program_context;

#[cfg(test)]
pub(super) mod phase_measurement;
