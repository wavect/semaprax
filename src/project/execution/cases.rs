//! Named Project test cases and the report projection of a contract failure.
//!
//! A test module's `main` remains the closure that decides the command; this
//! module adds the individually executed `fn test_<name>() -> i64` cases of the
//! same manifest-declared module and turns the interpreter's contract-failure
//! frame detail into report text. Neither runs anything the ordinary test
//! closure could not: a case is a function of the already linked test program,
//! selected by name within the declared module, never discovered on disk.

use std::sync::atomic::AtomicBool;

use crate::diagnostic::Diagnostic;
use crate::hir;
use crate::interpreter::{
    self, ContractFailureDetail, FailureDetail, FaultSource, PreparedCancellation,
    PreparedResolvedEvaluationOutcome, RuntimeFaultDetail, TestDecision,
};

use super::{guard_error, ProjectExecutionOptions, ProjectExecutionOutcome};
use crate::project::ProjectRevision;

/// Display-name prefix that selects a function of the test module as a case.
pub const TEST_CASE_PREFIX: &str = "test_";
/// Bound on every contract-failure text field: clause source, argument names,
/// type keys, and rendered values. A longer clause is reported by identity.
pub(super) const MAX_CONTRACT_TEXT_BYTES: usize = 4096;

/// The violated clause of one contract failure, projected for reports.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProjectContractFailure {
    /// Stable identity of the function whose clause failed.
    pub function_id: String,
    /// Exactly `requires` or `ensures`.
    pub phase: &'static str,
    /// The clause's source text in the declaring file, or its expression
    /// identity when the retained sources do not cover the span.
    pub clause: String,
    /// The call's parameters in declaration order.
    pub arguments: Vec<ProjectContractArgument>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProjectContractArgument {
    pub name: String,
    /// Name-independent type key, `i64` or `bool` for the scalar types.
    pub ty: String,
    pub value: String,
}

/// The expression whose checked operation failed, projected for human reports.
/// The execution envelope does not carry it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProjectRuntimeFault {
    /// Stable identity of the function that contains the expression.
    pub function_id: String,
    /// The operand values the failed operation had received.
    pub operands: Option<String>,
    /// The project-relative path of the declaring module and the expression.
    /// Absent when only the function is known.
    pub source: Option<(String, FaultSource)>,
}

/// The condition that ended a failing test, projected for reports.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProjectTestDecision {
    pub path: String,
    pub line: usize,
    pub column: usize,
    /// The condition's source text on one line.
    pub condition: String,
    /// The value of the condition the test branched on.
    pub value: bool,
    pub comparison: Option<ProjectTestComparison>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProjectTestComparison {
    /// The deciding comparison when the condition has several parts.
    pub part: Option<String>,
    pub left: String,
    pub right: String,
}

/// A `test_`-prefixed function of the declared test module that is not a
/// case, with the shape rule it misses, so the report can say so instead of
/// skipping it silently.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SkippedTestCase {
    pub name: String,
    pub reason: &'static str,
}

/// One executed `test_` case of the declared test module.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProjectTestCase {
    pub(super) stable_id: String,
    pub(super) name: String,
    pub(super) outcome: ProjectExecutionOutcome,
    pub(super) steps_used: usize,
    pub(super) max_steps: usize,
    pub(super) failure: Option<ProjectContractFailure>,
    pub(super) fault: Option<ProjectRuntimeFault>,
    pub(super) depth_site: Option<String>,
    pub(super) decision: Option<ProjectTestDecision>,
}

impl ProjectTestCase {
    pub fn stable_id(&self) -> &str {
        &self.stable_id
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub const fn outcome(&self) -> &ProjectExecutionOutcome {
        &self.outcome
    }

    pub const fn steps_used(&self) -> usize {
        self.steps_used
    }

    pub const fn max_steps(&self) -> usize {
        self.max_steps
    }

    pub const fn failure(&self) -> Option<&ProjectContractFailure> {
        self.failure.as_ref()
    }

    /// The failing expression when the outcome is another language failure.
    pub const fn fault(&self) -> Option<&ProjectRuntimeFault> {
        self.fault.as_ref()
    }

    /// Human-only detail captured before the next test. Absent on wire replay.
    pub fn depth_site(&self) -> Option<&str> {
        self.depth_site.as_deref()
    }

    pub const fn decision(&self) -> Option<&ProjectTestDecision> {
        self.decision.as_ref()
    }

    /// A case passes only by returning zero.
    pub const fn passed(&self) -> bool {
        matches!(self.outcome, ProjectExecutionOutcome::Returned(0))
    }
}

pub(super) enum CaseRun {
    Completed(Vec<ProjectTestCase>),
    Cancelled { before_step: usize },
}

/// The interpreter records the denied declaration, which may be in a
/// different module from the test. Do not infer a location from the caller.
pub(in crate::project) fn depth_site(snapshot: &ProjectRevision) -> Option<String> {
    interpreter::take_depth_site(|id, span| {
        let function = snapshot.semantic.rename_function(id)?;
        let source = snapshot
            .sources
            .iter()
            .find(|source| source.path() == function.path)?;
        let declaration = source.source().get(span.start..span.end)?;
        (!declaration.is_empty()).then_some(source.path())
    })
}

/// Project the interpreter's frame detail onto the retained sources.
pub(in crate::project) fn contract_failure(
    snapshot: &ProjectRevision,
    detail: &ContractFailureDetail,
) -> ProjectContractFailure {
    let span = detail.clause_span;
    let clause = snapshot
        .semantic
        .rename_function(&detail.function_id)
        .and_then(|function| {
            snapshot
                .sources
                .iter()
                .find(|source| source.path() == function.path)
        })
        .or_else(|| {
            // A record clause fails in the synthesized `#invariant` function.
            // No other module can import that record, so one source names it.
            let record = detail.function_id.strip_suffix("#invariant")?;
            let attribute = format!("@id(\"{record}\")");
            let mut declaring = snapshot
                .sources
                .iter()
                .filter(|source| source.source().contains(&attribute));
            declaring.next().filter(|_| declaring.next().is_none())
        })
        .and_then(|source| source.source().get(span.start..span.end))
        .map(|text| text.trim().to_owned())
        .filter(|text| {
            !text.is_empty() && !text.contains('\n') && text.len() <= MAX_CONTRACT_TEXT_BYTES
        })
        .unwrap_or_else(|| detail.clause_id.clone());
    ProjectContractFailure {
        function_id: detail.function_id.clone(),
        phase: detail.phase_text(),
        clause,
        arguments: detail
            .arguments
            .iter()
            .map(|argument| ProjectContractArgument {
                name: argument.name.clone(),
                ty: argument.ty.clone(),
                value: argument.value.clone(),
            })
            .collect(),
    }
}

/// Project the interpreter's fault detail onto the retained sources.
pub(in crate::project) fn runtime_fault(
    snapshot: &ProjectRevision,
    detail: &RuntimeFaultDetail,
) -> ProjectRuntimeFault {
    let source = snapshot
        .semantic
        .rename_function(&detail.function_id)
        .and_then(|function| {
            snapshot
                .sources
                .iter()
                .find(|source| source.path() == function.path)
        })
        .and_then(|source| Some((source.path().to_owned(), detail.locate(source.source())?)));
    ProjectRuntimeFault {
        function_id: detail.function_id.clone(),
        operands: detail.operands.clone(),
        source,
    }
}

/// Project the condition that ended a failing test onto the retained sources.
pub(super) fn test_decision(
    snapshot: &ProjectRevision,
    function_id: &str,
    decision: &TestDecision,
) -> Option<ProjectTestDecision> {
    let function = snapshot.semantic.rename_function(function_id)?;
    let source = snapshot
        .sources
        .iter()
        .find(|source| source.path() == function.path)?;
    let text = |span: crate::ast::Span| {
        source
            .source()
            .get(span.start..span.end)
            .map(|text| text.split_whitespace().collect::<Vec<_>>().join(" "))
            .filter(|text| !text.is_empty())
    };
    Some(ProjectTestDecision {
        path: function.path.to_string(),
        line: decision.header.line,
        column: decision.header.column,
        condition: {
            let header = text(decision.header)?;
            header.strip_prefix("if ").unwrap_or(&header).to_owned()
        },
        value: decision.value,
        comparison: decision.comparison.as_ref().and_then(|comparison| {
            Some(ProjectTestComparison {
                part: match comparison.whole {
                    true => None,
                    false => Some(text(comparison.span)?),
                },
                left: comparison.left.clone(),
                right: comparison.right.clone(),
            })
        }),
    })
}

/// The `test_` cases of `module` in the linked program, in the program's
/// stable-identity order: zero-parameter `i64` functions, also those
/// with an automatic identity. A `test_` function of another shape is no case.
pub(in crate::project) fn case_selection<'a>(
    snapshot: &'a ProjectRevision,
    program: &'a hir::ResolvedProgram,
    module: &'a str,
) -> impl Iterator<Item = &'a hir::ResolvedFunction> + 'a {
    program.functions.iter().filter(move |function| {
        let declared_here = snapshot
            .semantic
            .rename_function(function.id.as_str())
            .is_some_and(|declared| declared.module == module);
        function.name.starts_with(TEST_CASE_PREFIX)
            && function.params.is_empty()
            && function.return_type == hir::ResolvedType::I64
            && declared_here
    })
}

/// The `test_`-prefixed functions of `module` that are not cases, in the
/// program's stable-identity order, each with the first rule it misses.
pub(super) fn skipped_selection(
    snapshot: &ProjectRevision,
    program: &hir::ResolvedProgram,
    module: &str,
) -> Vec<SkippedTestCase> {
    program
        .functions
        .iter()
        .filter(|function| function.name.starts_with(TEST_CASE_PREFIX))
        .filter(|function| {
            snapshot
                .semantic
                .rename_function(function.id.as_str())
                .is_some_and(|declared| declared.module == module)
        })
        .filter_map(|function| {
            let reason = if !function.params.is_empty() {
                "it takes parameters"
            } else if function.return_type != hir::ResolvedType::I64 {
                "it does not return `i64`"
            } else {
                return None;
            };
            Some(SkippedTestCase {
                name: function.name.clone(),
                reason,
            })
        })
        .collect()
}

/// Execute every case with its own full step budget. A cancellation observed
/// inside any case cancels the whole test execution.
pub(super) fn run_cases(
    snapshot: &ProjectRevision,
    program: &hir::ResolvedProgram,
    module: &str,
    options: &ProjectExecutionOptions,
    cancellation: Option<&AtomicBool>,
) -> Result<CaseRun, Vec<Diagnostic>> {
    run_selected(
        snapshot,
        program,
        case_selection(snapshot, program, module),
        options,
        cancellation,
    )
}

/// Both whole-suite and exact-selector calls enter the same checked evaluator.
pub(super) fn run_selected<'a>(
    snapshot: &ProjectRevision,
    program: &hir::ResolvedProgram,
    selected: impl Iterator<Item = &'a hir::ResolvedFunction>,
    options: &ProjectExecutionOptions,
    cancellation: Option<&AtomicBool>,
) -> Result<CaseRun, Vec<Diagnostic>> {
    let mut cases = Vec::new();
    for function in selected {
        let stable_id = function.id.as_str();
        let cancellation = match cancellation {
            Some(flag) => PreparedCancellation::Atomic(flag),
            None => PreparedCancellation::Never,
        };
        let evaluated = interpreter::evaluate_resolved_i64_function_with_profile(
            program,
            stable_id,
            options.max_steps,
            false,
            cancellation,
            interpreter::ResolvedFunctionProfile::for_project(snapshot.manifest.project_profile()),
        )?;
        let outcome = match evaluated.outcome {
            PreparedResolvedEvaluationOutcome::ReturnedI64(value) => {
                ProjectExecutionOutcome::Returned(value)
            }
            PreparedResolvedEvaluationOutcome::LanguageFailure(status) => {
                ProjectExecutionOutcome::LanguageFailure(status)
            }
            PreparedResolvedEvaluationOutcome::FuelExhausted => {
                ProjectExecutionOutcome::FuelExhausted
            }
            PreparedResolvedEvaluationOutcome::CallDepthExceeded => {
                ProjectExecutionOutcome::CallDepthExceeded
            }
            PreparedResolvedEvaluationOutcome::Cancelled { before_step } => {
                return Ok(CaseRun::Cancelled { before_step });
            }
            PreparedResolvedEvaluationOutcome::GuardError(detail) => {
                return Err(vec![guard_error(format!(
                    "test case `{stable_id}` reached an impossible post-validation state: {detail}"
                ))]);
            }
        };
        let depth_site = match outcome {
            ProjectExecutionOutcome::CallDepthExceeded => depth_site(snapshot),
            _ => None,
        };
        let detail = evaluated
            .failure
            .as_ref()
            .filter(|_| matches!(outcome, ProjectExecutionOutcome::LanguageFailure(_)));
        let failure = detail
            .and_then(FailureDetail::contract)
            .map(|detail| contract_failure(snapshot, detail));
        let fault = detail
            .and_then(FailureDetail::fault)
            .map(|detail| runtime_fault(snapshot, detail));
        let decision = evaluated
            .decision
            .as_ref()
            .and_then(|decision| test_decision(snapshot, stable_id, decision));
        cases.push(ProjectTestCase {
            stable_id: stable_id.to_owned(),
            name: function.name.clone(),
            outcome,
            steps_used: evaluated.steps_used,
            max_steps: evaluated.max_steps,
            failure,
            fault,
            depth_site,
            decision,
        });
    }
    Ok(CaseRun::Completed(cases))
}
