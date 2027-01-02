//! Function result staging and the single postcondition/publication epilogue.
use super::provided_text::{Compared, ProvidedText};
use super::scalar_form::{ScalarForm, ScalarRuns};
use super::*;

mod byte_parameters;
use byte_parameters::Exit as ParameterExit;

/// Addresses of the running function's self tail calls, when it has any.
pub(super) type SelfTailSites = Option<Arc<[usize]>>;
/// How many frames one activation takes, its self tail calls, the operation of a
/// function that the compiler provides, with whether it was compared with the
/// source, and the form of a function of scalars.
type FrameFacts = (
    u32,
    SelfTailSites,
    Option<(ProvidedText, Compared)>,
    ScalarForm,
);

#[derive(Default)]
pub(super) struct FrameFactCache {
    /// By function address: every function outlives its evaluator.
    known: HashMap<usize, FrameFacts>,
    /// Frames the active calls take beyond one each.
    pub(super) extra: usize,
    pub(super) scalar: ScalarRuns,
    /// By the address of the field that a vector read names.
    pub(super) field_reads: HashMap<usize, Arc<vec_field::FieldRead>>,
    /// The rows that a push admits, by the address of its element type.
    pub(super) row_shapes: HashMap<usize, vec_field::RowShape>,
    /// The last owned reads of texts in the functions above, by address.
    pub(super) last_text_reads: std::collections::HashSet<usize>,
    /// Vector operations that the declarations admit for an element, by the
    /// address of the element.
    pub(super) vec_operations: HashMap<usize, (crate::vec_ops::VecOp, ResolvedType)>,
}

impl Evaluator<'_> {
    pub(super) fn call_frame_inner(
        &mut self,
        function: &ResolvedFunction,
        mut values: Vec<(ValueId, Value)>,
        depth: usize,
    ) -> Result<Value, Flow> {
        let (_, sites, provided, form) = self.frame_facts(function);
        if let Some(provided) = provided {
            if let Some(outcome) = self.charged_text(provided, function, &mut values, depth) {
                return outcome;
            }
            if let Some(value) = self.provided_text(provided, function, &values, depth) {
                return Ok(value);
            }
        }
        if let Some(value) = self.scalar_form(form, function, &values, depth) {
            return Ok(value);
        }
        self.source_frames(function, values, depth, &sites)
    }

    /// Runs one frame. A self tail call restarts it with new parameters, so it
    /// takes no further call depth but repeats every charge and precondition.
    pub(super) fn source_frames(
        &mut self,
        function: &ResolvedFunction,
        mut values: Vec<(ValueId, Value)>,
        depth: usize,
        sites: &SelfTailSites,
    ) -> Result<Value, Flow> {
        let mut entry = depth == 0;
        loop {
            match self.call_frame_iteration(function, values, depth, entry, sites) {
                Err(Flow::Lexical(lexical_control::ExitFlow::SelfTail(next))) => {
                    self.observe_tail_call(function.id.as_str());
                    values = next;
                    entry = false;
                }
                outcome => return outcome,
            }
        }
    }

    pub(super) fn frame_facts(&mut self, function: &ResolvedFunction) -> FrameFacts {
        let declarations = self.declarations;
        let last_text_reads = &mut self.frame_facts.last_text_reads;
        self.frame_facts
            .known
            .entry(function as *const ResolvedFunction as usize)
            .or_insert_with(|| {
                last_text_reads.extend(
                    hir::last_text_read::sites(function)
                        .into_iter()
                        .map(|site| site as *const ResolvedExpr as usize),
                );
                let sites = hir::self_tail::sites(function);
                let sites = (!sites.is_empty()).then(|| {
                    sites
                        .into_iter()
                        .map(|site| site as *const ResolvedExpr as usize)
                        .collect()
                });
                (
                    hir::call_units::call_units(declarations, function),
                    sites,
                    ProvidedText::of(function).map(|operation| (operation, Compared::NotYet)),
                    ScalarForm::of(function),
                )
            })
            .clone()
    }

    /// Keep whether the operation of `function` agrees with the source.
    pub(super) fn settle_provided_text(&mut self, function: &ResolvedFunction, agrees: bool) {
        let address = function as *const ResolvedFunction as usize;
        if let Some((_, _, Some((_, compared)), _)) = self.frame_facts.known.get_mut(&address) {
            *compared = if agrees {
                Compared::Agrees
            } else {
                Compared::Differs
            };
        }
    }

    pub(super) fn settle_scalar_form(&mut self, function: &ResolvedFunction, form: ScalarForm) {
        let address = function as *const ResolvedFunction as usize;
        if let Some(facts) = self.frame_facts.known.get_mut(&address) {
            facts.3 = form;
        }
    }

    fn call_frame_iteration(
        &mut self,
        function: &ResolvedFunction,
        values: Vec<(ValueId, Value)>,
        depth: usize,
        entry: bool,
        sites: &SelfTailSites,
    ) -> Result<Value, Flow> {
        if let Some(receiving) = &self.checked_allocation {
            if !receiving
                .program
                .functions
                .iter()
                .any(|current| std::ptr::eq(current, function))
            {
                return Err(Flow::Guard(
                    "checked UTF8 frame is not in its exact source owner",
                ));
            }
        }
        // Stage semantic work v1: one unit per admitted source frame.
        let mut frame = Environment::from(values);
        frame.slot_function = Some(function as *const ResolvedFunction as usize);
        frame.control = lexical_control::frame_control(function)?;
        if byte_parameters::eligible(function) {
            frame.byte_cleanup_owner = Some(function.id.clone());
        }
        frame.self_tail.clone_from(sites);
        if let Err(failure) = self.semantic_charge() {
            self.settle_execution_boundary(
                function,
                &mut frame,
                crate::cleanup_plan::ExecutionBoundaryKind::FunctionEntry,
                &function.body.id,
            )?;
            return Err(failure);
        }
        self.set_trace_phase(ResolvedTracePhase::Requires);
        for (index, clause) in function.requires.iter().enumerate() {
            self.charge()?;
            let outer = std::mem::replace(&mut self.in_contract, true);
            let checked = self.evaluate(clause, &mut frame, depth);
            self.in_contract = outer;
            super::contract_trace::record(
                function.id.as_str(),
                "requires",
                clause.id.as_str(),
                match &checked {
                    Ok(Value::Bool(true)) => "passed",
                    Ok(Value::Bool(false)) => "failed",
                    _ => "aborted",
                },
            );
            if matches!(&checked, Err(Flow::Failure(_))) {
                let _ = byte_parameters::settle(function, &mut frame, ParameterExit::Operation);
            }
            match checked? {
                Value::Bool(true) => {}
                Value::Bool(false) => {
                    let failure =
                        self.contract_failure(function, &frame, ContractPhase::Requires, index);
                    if entry {
                        self.entry_failure(None);
                    }
                    let _ = byte_parameters::settle(
                        function,
                        &mut frame,
                        ParameterExit::Contract(&clause.id),
                    );
                    return Err(failure);
                }
                _ => return Err(Flow::Guard("non-boolean requires clause")),
            }
        }
        self.set_trace_phase(ResolvedTracePhase::Body);
        let outer = std::mem::replace(&mut self.in_contract, false);
        let evaluated = self.evaluate(&function.body, &mut frame, depth);
        self.in_contract = outer;
        let mut value = match evaluated {
            Ok(value) | Err(Flow::Residual(value)) => value,
            Err(Flow::Lexical(lexical_control::ExitFlow::Return {
                target,
                value,
                resume,
            })) if frame.control.as_deref().is_some_and(|control| {
                target == hir::ControlTarget::Function(control.owner.clone())
            }) =>
            {
                frame.control.as_deref_mut().unwrap().resume = resume;
                value
            }
            Err(flow @ Flow::Lexical(lexical_control::ExitFlow::SelfTail(_))) => return Err(flow),
            Err(Flow::Lexical(_)) => {
                return Err(Flow::Guard(
                    "lexical control escaped its exact runtime target",
                ));
            }
            Err(flow) => {
                if matches!(&flow, Flow::Failure(_)) {
                    // Cleanup must never replace a selected language failure.
                    let _ = byte_parameters::settle(function, &mut frame, ParameterExit::Operation);
                }
                return Err(flow);
            }
        };
        let retained_result = !function.ensures.is_empty()
            && (matches!(value, Value::OnceClosure(_))
                || matches!(&value, Value::Closure(closure) if closure.mutable.is_some()));
        if !function.ensures.is_empty() {
            let result_value = if let Value::CheckedString(text) = &value {
                // A provisional contract root is a borrowed alias of the same
                // result epoch, never an unpriced second String materialization.
                Value::CheckedString(
                    self.checked_allocation
                        .as_ref()
                        .ok_or(Flow::Guard(
                            "checked contract result has no source invocation",
                        ))?
                        .contract_result(function, text)?,
                )
            } else if retained_result {
                std::mem::replace(&mut value, Value::Moved)
            } else {
                self.clone_value(&value)?
            };
            frame.push((function.result_id.clone(), result_value));
        }
        self.set_trace_phase(ResolvedTracePhase::Ensures);
        for (index, clause) in function.ensures.iter().enumerate() {
            self.charge()?;
            let outer = std::mem::replace(&mut self.in_contract, true);
            let checked = self.evaluate(clause, &mut frame, depth);
            self.in_contract = outer;
            super::contract_trace::record(
                function.id.as_str(),
                "ensures",
                clause.id.as_str(),
                match &checked {
                    Ok(Value::Bool(true)) => "passed",
                    Ok(Value::Bool(false)) => "failed",
                    _ => "aborted",
                },
            );
            if matches!(&checked, Err(Flow::Failure(_))) {
                let _ = byte_parameters::settle(function, &mut frame, ParameterExit::Operation);
            }
            match checked? {
                Value::Bool(true) => {}
                Value::Bool(false) => {
                    let failure =
                        self.contract_failure(function, &frame, ContractPhase::Ensures, index);
                    self.ensures_result(&value, entry);
                    if frame.control.is_some() {
                        // Remove the contract-only alias before settling the canonical
                        // provisional result; it is never a second owning epoch.
                        if let Some(result) = frame.get_mut(&function.result_id) {
                            let result = std::mem::replace(result, Value::Moved);
                            if retained_result {
                                value = result;
                            } else {
                                drop(result);
                            }
                        }
                        self.settle_lexical_epilogue(
                            function,
                            &mut frame,
                            Some(&clause.id),
                            Some(&mut value),
                        )?;
                    }
                    let _ = byte_parameters::settle(
                        function,
                        &mut frame,
                        ParameterExit::Contract(&clause.id),
                    );
                    return Err(failure);
                }
                _ => return Err(Flow::Guard("non-boolean ensures clause")),
            }
        }
        self.settle_lexical_epilogue(function, &mut frame, None, None)?;
        byte_parameters::settle(function, &mut frame, ParameterExit::Commit)?;
        if retained_result {
            take_owned_place(
                &mut frame,
                &crate::hir::Place {
                    root: function.result_id.clone(),
                    projections: Vec::new(),
                },
            )
            .ok_or(Flow::Guard(
                "affine provisional result was consumed by a contract",
            ))
        } else {
            Ok(value)
        }
    }
}
