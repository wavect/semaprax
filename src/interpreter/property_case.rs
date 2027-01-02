//! One property case: a call of one checked function with generated inputs.
//!
//! [`crate::properties`] evaluates functions over text and lists here, so a
//! case means what `run` and `interpret` compute for the same call.

use super::measures::{self, MeasureFailure, Sites};
use super::*;

/// Evaluation steps of one case. A generated count such as `i64::MAX` must not
/// spend the budget of every other case and function.
const CASE_STEPS: usize = 20_000;
/// Bytes of owned text one case may build.
const CASE_TEXT_BYTES: u64 = 1024 * 1024;

/// Generated inputs only. These lists have no public argument or checkpoint spelling.
pub(crate) enum CaseArgument {
    Ordinary(ArgumentValue),
    TextList(Arc<[String]>),
    BoolList(Arc<[bool]>),
    ScalarList {
        element: ResolvedType,
        values: Arc<[ArgumentValue]>,
    },
}

impl Evaluator<'_> {
    fn evaluate_case(
        &mut self,
        entry: &ResolvedFunction,
        arguments: &[(String, CaseArgument)],
    ) -> Result<Value, Flow> {
        if entry.params.len() != arguments.len() {
            return Err(Flow::Guard("incomplete parameter frame"));
        }
        // Pay one step for each list and each element (including empty
        // strings). Check all roots and materializations before copying.
        let mut bytes = 0u64;
        for (param, (_, argument)) in entry.params.iter().zip(arguments) {
            if let CaseArgument::ScalarList { element, values } = argument {
                if !matches!(
                    param.ownership,
                    hir::OwnershipMode::Own | hir::OwnershipMode::Borrow
                ) || !crate::vec_ops::resolved_vec_matches(&param.ty, element)
                    || values.len() > 16
                    || !matches!(
                        element,
                        ResolvedType::I32
                            | ResolvedType::U8
                            | ResolvedType::Usize
                            | ResolvedType::Char
                            | ResolvedType::F32
                            | ResolvedType::F64
                    )
                {
                    return Err(Flow::Guard("property scalar list argument mismatch"));
                }
                self.charge()?;
                for _ in values.iter() {
                    self.charge()?;
                }
                continue;
            }
            if let CaseArgument::BoolList(items) = argument {
                if !matches!(
                    param.ownership,
                    hir::OwnershipMode::Own | hir::OwnershipMode::Borrow
                ) || !crate::vec_ops::resolved_vec_matches(&param.ty, &ResolvedType::Bool)
                {
                    return Err(Flow::Guard("argument/parameter binding mismatch"));
                }
                if items.len() > 16 {
                    return Err(Flow::Guard("property bool list exceeds element limit"));
                }
                self.charge()?;
                for _ in items.iter() {
                    self.charge()?;
                }
                continue;
            }
            let CaseArgument::TextList(items) = argument else {
                continue;
            };
            if param.ownership != hir::OwnershipMode::Borrow
                || !crate::vec_ops::resolved_vec_matches(&param.ty, &ResolvedType::String)
            {
                return Err(Flow::Guard("argument/parameter binding mismatch"));
            }
            if items.len() > 16 {
                return Err(Flow::Guard("property text list exceeds element limit"));
            }
            self.charge()?;
            for item in items.iter() {
                if item.len() > 64 {
                    return Err(Flow::Guard("property text list item exceeds byte limit"));
                }
                self.charge()?;
                self.charge_utf8_materialization(item.len())?;
                bytes += item.len() as u64;
            }
        }
        let ordinary = arguments.iter().filter_map(|(_, argument)| match argument {
            CaseArgument::Ordinary(value) => Some(value),
            CaseArgument::TextList(_)
            | CaseArgument::BoolList(_)
            | CaseArgument::ScalarList { .. } => None,
        });
        Self::check_entry_roots(ordinary, bytes)?;
        let mut values = Vec::with_capacity(arguments.len());
        for (param, (_, argument)) in entry.params.iter().zip(arguments) {
            let value = match argument {
                CaseArgument::Ordinary(value) => Self::entry_value(param, value)?,
                CaseArgument::TextList(items) => Value::Vec(Arc::new(owned_vec::OwnedVecValue {
                    element: ResolvedType::String,
                    values: items
                        .iter()
                        .map(|text| string_operations::joined_text(&[text]).map(Value::String))
                        .collect::<Result<_, _>>()?,
                    capacity: items.len(),
                    generation: items.len() as u64,
                })),
                CaseArgument::ScalarList { element, values } => {
                    let mut items = Vec::with_capacity(values.len());
                    for value in values.iter() {
                        items.push(match (element, value) {
                            (ResolvedType::I32, ArgumentValue::Int32(v)) => Value::Int32(*v),
                            (ResolvedType::U8, ArgumentValue::Uint8(v)) => Value::Uint8(*v),
                            (ResolvedType::Usize, ArgumentValue::Usize(v)) => Value::Usize(*v),
                            (ResolvedType::Char, ArgumentValue::Char(v))
                                if char::from_u32(*v).is_some() =>
                            {
                                Value::Char(*v)
                            }
                            (ResolvedType::F32, ArgumentValue::Float32(v)) if v.is_finite() => {
                                Value::Float32(*v)
                            }
                            (ResolvedType::F64, ArgumentValue::Float64(v)) if v.is_finite() => {
                                Value::Float64(*v)
                            }
                            _ => return Err(Flow::Guard("invalid property scalar list item")),
                        });
                    }
                    Value::Vec(Arc::new(owned_vec::OwnedVecValue {
                        element: element.clone(),
                        values: items,
                        capacity: values.len(),
                        generation: values.len() as u64,
                    }))
                }
                CaseArgument::BoolList(items) => Value::Vec(Arc::new(owned_vec::OwnedVecValue {
                    element: ResolvedType::Bool,
                    values: items.iter().copied().map(Value::Bool).collect(),
                    capacity: items.len(),
                    generation: items.len() as u64,
                })),
            };
            values.push((param.id.clone(), value));
        }
        self.call_frame(entry, values, 0)
    }
}

/// How one call ended, seen from the selected function.
pub(crate) enum CaseOutcome {
    Returned,
    /// The selected function's own `requires` rejected the inputs.
    Filtered,
    /// Its own `ensures` clause was false for the rendered result.
    Failed {
        clause: usize,
        result: String,
    },
    /// The `requires` of this callee was false.
    CalleeRequires(String),
    CalleeEnsures {
        function: String,
        clause: usize,
        /// The rendered result of that function.
        result: String,
    },
    Status(NormalizedStatus),
    DepthExceeded,
    /// The case needed more steps or text than one case may use.
    Limit,
    /// A `decreases` measure did not decrease.
    Measure(MeasureFailure),
    Refused,
}

/// A checked program whose functions can be called with generated inputs.
pub(crate) struct Cases {
    program: hir::ResolvedProgram,
    measures: Sites,
}

impl Cases {
    pub(crate) fn new(program: &Program) -> Option<Self> {
        let desugared = hir::closure::desugar_owning_closures(program);
        hir::resolve(desugared.as_ref().unwrap_or(program))
            .ok()
            .map(|resolved| Self {
                program: resolved,
                measures: measures::sites(program),
            })
    }

    /// The functions of a Project program, where imports are resolved. The
    /// `decreases` measures are those that `sources` declare.
    pub(crate) fn linked(program: &hir::ResolvedProgram, sources: &[Program]) -> Self {
        Self {
            program: program.clone(),
            measures: measures::linked_sites(sources, program),
        }
    }

    /// The functions that either source profile of `run` admits.
    fn admitted(&self) -> BTreeMap<&str, &ResolvedFunction> {
        let mut admitted = BTreeMap::new();
        for profile in [SourceProfile::InternalStrings, SourceProfile::Legacy] {
            admitted.extend(admitted_resolved_functions_with_profile(
                &self.program,
                profile,
            ));
            source_entry::include_automatic_callees(&mut admitted, &self.program, profile);
        }
        admitted
    }

    pub(crate) fn admits(&self, function: &str) -> bool {
        let admitted = self.admitted();
        admitted.contains_key(function) && scan_closure(function, &admitted, &self.program).is_ok()
    }

    /// Call `function`, which [`Self::admits`], and report the steps used.
    pub(crate) fn run(
        &self,
        function: &str,
        arguments: &[(String, CaseArgument)],
        fuel: usize,
    ) -> (usize, CaseOutcome) {
        let admitted = self.admitted();
        let Some(entry) = admitted.get(function).copied() else {
            return (0, CaseOutcome::Refused);
        };
        let deadline = private_deadline::current();
        std::thread::scope(|scope| {
            std::thread::Builder::new()
                .name("semaprax-property-case".to_owned())
                .stack_size(evaluation_stack_bytes())
                .spawn_scoped(scope, || {
                    private_deadline::adopt(deadline);
                    let (evaluated, measure) = measures::watch(&self.measures, || {
                        function_values::evaluate_using(
                            &admitted,
                            &self.program,
                            fuel.min(CASE_STEPS),
                            false,
                            Utf8MaterializationBudget::Bytes(CASE_TEXT_BYTES),
                            |evaluator| evaluator.evaluate_case(entry, arguments),
                        )
                    });
                    let outcome = match (measure, evaluated.outcome) {
                        (Some(failure), _) => CaseOutcome::Measure(failure),
                        (None, Ok(_)) => CaseOutcome::Returned,
                        (None, Err(flow)) => ended(flow, evaluated.failure),
                    };
                    (evaluated.steps, outcome)
                })
                .ok()
                .and_then(|thread| thread.join().ok())
                .unwrap_or((0, CaseOutcome::Refused))
        })
    }
}

fn ended(flow: Flow, failure: Option<FailureDetail>) -> CaseOutcome {
    let status = match flow {
        Flow::Failure(status) => status,
        Flow::Exhausted | Flow::Utf8MaterializationLimitExceeded { .. } => {
            return CaseOutcome::Limit
        }
        Flow::DepthExceeded => return CaseOutcome::DepthExceeded,
        _ => return CaseOutcome::Refused,
    };
    let Some(detail) = failure
        .as_ref()
        .and_then(FailureDetail::contract)
        .filter(|detail| crate::runtime_status::normalize_contract(detail.phase) == status)
    else {
        return CaseOutcome::Status(status);
    };
    match (detail.phase, detail.entry) {
        (ContractPhase::Requires, true) => CaseOutcome::Filtered,
        (ContractPhase::Requires, false) => CaseOutcome::CalleeRequires(detail.function_id.clone()),
        (ContractPhase::Ensures, true) => CaseOutcome::Failed {
            clause: detail.clause_index,
            result: detail.result.clone().unwrap_or_else(|| "<data>".to_owned()),
        },
        (ContractPhase::Ensures, false) => CaseOutcome::CalleeEnsures {
            function: detail.function_id.clone(),
            clause: detail.clause_index,
            result: detail.result.clone().unwrap_or_else(|| "<data>".to_owned()),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_list_roots_charge_empty_elements_and_reject_oversized_inputs() {
        let program = crate::check(
            r#"module test.paths;
@id("t.size")
fn size(paths: borrow Vec<string>) -> usize { vec_len<string>(paths) }
@id("app.main")
fn main() -> i64 { 0 }
"#,
            "paths.spx",
        )
        .unwrap();
        let cases = Cases::new(&program).unwrap();
        let run = |items: Vec<String>, fuel| {
            let args = [("paths".to_owned(), CaseArgument::TextList(items.into()))];
            cases.run("t.size", &args, fuel)
        };
        let (base, outcome) = run(vec![], CASE_STEPS);
        assert!(matches!(outcome, CaseOutcome::Returned));
        let full = vec![String::new(); 16];
        let (exact, outcome) = run(full.clone(), CASE_STEPS);
        assert!(matches!(outcome, CaseOutcome::Returned));
        assert_eq!(exact, base + 16);
        assert!(matches!(run(full.clone(), exact).1, CaseOutcome::Returned));
        assert!(matches!(run(full, exact - 1).1, CaseOutcome::Limit));
        assert!(matches!(run(vec![], 0).1, CaseOutcome::Limit));
        assert!(matches!(
            run(vec![String::new(); 17], CASE_STEPS).1,
            CaseOutcome::Refused
        ));
        assert!(matches!(
            run(vec!["é".repeat(32)], CASE_STEPS).1,
            CaseOutcome::Returned
        ));
        assert!(matches!(
            run(vec!["é".repeat(33)], CASE_STEPS).1,
            CaseOutcome::Refused
        ));
    }
}
