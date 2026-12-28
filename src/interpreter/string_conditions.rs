//! `while` evaluation with per-iteration condition temporaries.

use super::scalar_form::LoopRun;
use super::*;

impl Evaluator<'_> {
    pub(super) fn evaluate_while(
        &mut self,
        condition: &ResolvedExpr,
        body: &ResolvedExpr,
        latch: Option<&hir::LoopLatchKind>,
        environment: &mut Environment,
        depth: usize,
    ) -> Result<(), Flow> {
        let measured = measures::enter_loop();
        let outcome = self.evaluate_iterations(condition, body, latch, environment, depth);
        measures::restore(measured);
        outcome
    }

    fn evaluate_iterations(
        &mut self,
        condition: &ResolvedExpr,
        body: &ResolvedExpr,
        latch: Option<&hir::LoopLatchKind>,
        environment: &mut Environment,
        depth: usize,
    ) -> Result<(), Flow> {
        let mut may_have_form = true;
        loop {
            if may_have_form {
                match self.scalar_loop(condition, body, latch, environment, depth) {
                    LoopRun::Later => {}
                    LoopRun::Source => may_have_form = false,
                    LoopRun::Ended(outcome) => return outcome,
                }
            }
            self.charge()?;
            let temporary_base = super::lexical_temporary::checkpoint(environment);
            let condition_value = self.evaluate(condition, environment, depth);
            if condition_value.is_ok() {
                self.settle_completed_string_scope(environment, temporary_base)?;
                super::lexical_temporary::truncate(environment, temporary_base);
            }
            let flag = match condition_value? {
                Value::Bool(flag) => flag,
                _ => return Err(Flow::Guard("non-boolean while condition")),
            };
            if !flag {
                return Ok(());
            }
            if let Err(failure) = self.semantic_charge() {
                if environment.control.is_some() {
                    let function = self.lexical_function(environment)?;
                    self.settle_execution_boundary(
                        function,
                        environment,
                        crate::cleanup_plan::ExecutionBoundaryKind::LoopIteration,
                        &condition.id,
                    )?;
                }
                return Err(failure);
            }
            match self.evaluate(body, environment, depth) {
                Ok(_) => {}
                Err(Flow::Lexical(lexical_control::ExitFlow::Break(target)))
                    if matches!(&target, hir::ControlTarget::Loop { site, .. } if site == &condition.id)
                        && environment.control.as_deref().is_some_and(|control| {
                            lexical_control::target_owner(&target) == &control.owner
                        }) =>
                {
                    return Ok(())
                }
                Err(Flow::Lexical(lexical_control::ExitFlow::Continue(target)))
                    if matches!(&target, hir::ControlTarget::Loop { site, .. } if site == &condition.id)
                        && environment.control.as_deref().is_some_and(|control| {
                            lexical_control::target_owner(&target) == &control.owner
                        }) => {}
                Err(flow) => return Err(flow),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn named_length_condition_preserves_fuel_without_utf8_materialization() {
        let source = "module test.condition; @id(\"condition.main\") fn main() -> i64 { let text = \"abc\"; let mut i = 0; while i < 1000 && string_len(text) == 3 { i = i + 1; 0 } i }";
        let program = parse(source, Path::new("condition.spx")).unwrap();
        assert!(verify::verify(&program).is_empty());
        let resolved = hir::resolve(&program).unwrap();
        hir::validate(&resolved).unwrap();
        let admitted = resolved
            .functions
            .iter()
            .map(|function| (function.id.as_str(), function))
            .collect();
        let entry = &resolved.functions[0];
        let (outcome, steps, _, usage) = evaluate_resolved_entry_with_utf8_budget(
            entry,
            &[],
            &admitted,
            &resolved,
            100_000,
            false,
            Utf8MaterializationBudget::fixed(),
        );
        assert!(matches!(outcome, Ok(Value::Int(1000))));
        assert_eq!(usage, (1, 3), "only the initial literal materializes UTF-8");
        let (outcome, exhausted_steps, _, _) = evaluate_resolved_entry_with_utf8_budget(
            entry,
            &[],
            &admitted,
            &resolved,
            steps - 1,
            false,
            Utf8MaterializationBudget::fixed(),
        );
        assert!(matches!(outcome, Err(Flow::Exhausted)));
        assert_eq!(exhausted_steps, steps - 1);
    }

    #[test]
    fn named_predicate_conditions_preserve_fuel_without_utf8_materialization() {
        let source = "module test.condition; @id(\"condition.main\") fn main() -> i64 { let text = \"abc\"; let prefix = \"a\"; let needle = \"b\"; let mut i = 0; while i < 1000 && string_starts_with(text, prefix) && string_contains(text, needle) { i = i + 1; 0 } i }";
        let program = parse(source, Path::new("condition.spx")).unwrap();
        assert!(verify::verify(&program).is_empty());
        let resolved = hir::resolve(&program).unwrap();
        hir::validate(&resolved).unwrap();
        let admitted = resolved
            .functions
            .iter()
            .map(|function| (function.id.as_str(), function))
            .collect();
        let entry = &resolved.functions[0];
        let (outcome, steps, _, usage) = evaluate_resolved_entry_with_utf8_budget(
            entry,
            &[],
            &admitted,
            &resolved,
            100_000,
            false,
            Utf8MaterializationBudget::fixed(),
        );
        assert!(matches!(outcome, Ok(Value::Int(1000))));
        assert_eq!(
            usage,
            (3, 5),
            "only the three initial literals materialize UTF-8"
        );
        let (outcome, exhausted_steps, _, _) = evaluate_resolved_entry_with_utf8_budget(
            entry,
            &[],
            &admitted,
            &resolved,
            steps - 1,
            false,
            Utf8MaterializationBudget::fixed(),
        );
        assert!(matches!(outcome, Err(Flow::Exhausted)));
        assert_eq!(exhausted_steps, steps - 1);
    }
}
