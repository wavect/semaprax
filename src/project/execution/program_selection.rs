//! The test selection of a Project that runs as one program
//! (`docs/PROJECT-PROGRAM-V1.md`). It has the report of
//! `docs/PROJECT-TEST-SELECTION-V1.md`; a case may stand in any module and has
//! the inputs that it declares.

use super::cases::MAX_CONTRACT_TEXT_BYTES;
use super::{
    guard_error, report, selection, ProjectContractArgument, ProjectContractFailure,
    ProjectExecutionOptions, ProjectExecutionOutcome, ProjectTestCase,
};
use crate::ast::Function;
use crate::bounded_output::{budgeted_format, with_limit};
use crate::declared_inputs::{self, CommandSteps, DeclaredTest, TestOutcome, TestRun};
use crate::diagnostic::{quote_json, Diagnostic};
use crate::interpreter::{ContractFailureDetail, FailureDetail};
use crate::project::{ProjectProgram, TEST_CASE_PREFIX};

/// One case after its runs, of which a report states the first failure.
struct Finished {
    case: ProjectTestCase,
    /// A failure that no outcome of an ordinary case has, such as an output
    /// that differs from the expected one.
    reason: Option<String>,
    given: Vec<String>,
}

impl Finished {
    fn row(&self) -> String {
        let row = match &self.reason {
            None => report::cases_json(std::slice::from_ref(&self.case)),
            Some(reason) => budgeted_format(format_args!(
                "{{\"stable_id\":{},\"name\":{},\"fuel\":{{\"steps_used\":{},\"max_steps\":{}}},\"outcome\":{{\"kind\":\"test_failed\",\"reason\":{}}}}}",
                quote_json(&self.case.stable_id),
                quote_json(&self.case.name),
                self.case.steps_used,
                self.case.max_steps,
                quote_json(reason)
            )),
        };
        if self.given.is_empty() {
            return row;
        }
        let given: Vec<_> = self.given.iter().map(|text| quote_json(text)).collect();
        budgeted_format(format_args!(
            "{},\"given\":[{}]}}",
            row.strip_suffix('}').unwrap_or_default(),
            given.join(",")
        ))
    }
}

impl ProjectProgram {
    /// `ProjectRevision::select_test_cases` for the cases and laws of all
    /// modules. Without `max_steps` a case has the budget that grows with its
    /// input.
    pub fn select_test_cases(
        &self,
        ids: &[String],
        expected_revision: Option<&str>,
        max_bytes: usize,
        max_steps: Option<usize>,
    ) -> Result<(String, Option<bool>), Vec<Diagnostic>> {
        self.select_test_cases_with_laws(ids, expected_revision, max_bytes, max_steps, |_, _| {})
    }

    /// Run the same selection, letting the caller annotate only its sampled
    /// laws with proofs from this checked revision before reporting them.
    pub fn select_test_cases_with_laws(
        &self,
        ids: &[String],
        expected_revision: Option<&str>,
        max_bytes: usize,
        max_steps: Option<usize>,
        decide: impl FnOnce(&Self, &mut [crate::properties::LawSample]),
    ) -> Result<(String, Option<bool>), Vec<Diagnostic>> {
        ProjectExecutionOptions::new(
            max_bytes,
            max_steps.unwrap_or(crate::interpreter::RUN_MAX_STEPS),
        )
        .map_err(|error| vec![error])?;
        self.require_revision(expected_revision)?;
        let requested = selection::requested(ids)?;
        let list = ids.is_empty();
        let chosen = |function: &&Function| requested.contains(function.stable_id.as_str());
        let available = self.case_functions().count() + self.law_functions().count();
        let laws = self.law_functions().filter(chosen).count();
        // Validate the entire selection before evaluating any case.
        if self.case_functions().filter(chosen).count() + laws != requested.len() {
            return Err(selection::refusal(
                "test selection requires exact named case IDs from --list",
            ));
        }
        let tests = self.runs(self.case_functions().filter(chosen))?;
        let steps = CommandSteps::named(max_steps);
        let mut finished = Vec::new();
        // The runs of one case stand together.
        for runs in tests.chunk_by(|left, right| left.stable_id() == right.stable_id()) {
            finished.push(self.finish(runs, steps)?);
        }
        let sampled = if laws == 0 {
            Vec::new()
        } else {
            let mut selected = self.sample_laws_of(&|id| requested.contains(id));
            decide(self, &mut selected);
            selected
        };
        let passed = (!list).then(|| {
            finished
                .iter()
                .all(|item| item.reason.is_none() && item.case.passed())
                && sampled.iter().all(|law| law.failure().is_none())
        });
        let (output, overflowed) = with_limit(max_bytes, || {
            let (rows, skipped) = if list {
                let cases = self.case_functions().map(|function| {
                    let row = budgeted_format(format_args!(
                        "{{\"stable_id\":{},\"name\":{}}}",
                        quote_json(&function.stable_id),
                        quote_json(&self.authored(&function.name))
                    ));
                    (function.stable_id.as_str(), row)
                });
                let laws = self.law_functions().map(|law| {
                    let row = selection::law_row(&law.stable_id, &self.authored(&law.name), None);
                    (law.stable_id.as_str(), row)
                });
                (
                    selection::joined(cases.chain(laws).collect()),
                    Some(self.skipped_rows()),
                )
            } else {
                let cases = finished
                    .iter()
                    .map(|item| (item.case.stable_id(), item.row()));
                let laws = sampled.iter().map(|law| {
                    let row = selection::law_row(law.stable_id(), law.name(), Some(law));
                    (law.stable_id(), row)
                });
                (selection::joined(cases.chain(laws).collect()), None)
            };
            selection::envelope(&selection::Envelope {
                revision: self.revision(),
                module: self.test_module(),
                main: self.test_main().unwrap_or_default(),
                available,
                selected: finished.len() + sampled.len(),
                passed,
                rows: &rows,
                skipped: skipped.as_deref(),
            })
        });
        selection::within(output, overflowed, max_bytes).map(|output| (output, passed))
    }

    /// Check a selection by what a change can reach. No call index exists for
    /// this kind of Project, so the whole suite stands for the answer.
    pub fn require_affected(
        &self,
        ids: &[String],
        expected_revision: Option<&str>,
    ) -> Result<(), Vec<Diagnostic>> {
        self.require_revision(expected_revision)?;
        let known: Vec<&str> = self
            .whole()
            .declarations
            .declarations()
            .map(|declaration| declaration.id.as_str())
            .collect();
        for id in ids {
            // A member is no declaration of its own.
            if known.contains(&id.as_str()) || self.text().contains(&format!("@id(\"{id}\")")) {
                continue;
            }
            let nearest = known.iter().copied().min_by_key(|candidate| {
                crate::source_verify::edit_distance(id.as_bytes(), candidate.as_bytes())
            });
            return Err(selection::refusal(&format!(
                "test --affected-by `{id}` names no declaration; the nearest stable ID is `{}`",
                nearest.unwrap_or_default()
            )));
        }
        Ok(())
    }

    fn require_revision(&self, expected: Option<&str>) -> Result<(), Vec<Diagnostic>> {
        if expected.is_some_and(|expected| expected != self.revision()) {
            return Err(selection::refusal(
                "test selection project revision is stale",
            ));
        }
        Ok(())
    }

    /// The `test_` functions that are no case, each with the first rule that it
    /// misses.
    fn skipped_rows(&self) -> String {
        let rows: Vec<_> = self
            .own_functions()
            .filter(|function| {
                function.name.starts_with(TEST_CASE_PREFIX)
                    && !function.is_law()
                    && !declared_inputs::is_case(function)
            })
            .map(|function| {
                let reason = if !function.params.is_empty() {
                    "it takes parameters"
                } else if !function.type_parameters.is_empty() {
                    "it takes type parameters"
                } else {
                    "it does not return `i64`"
                };
                budgeted_format(format_args!(
                    "{{\"name\":{},\"reason\":{}}}",
                    quote_json(&self.authored(&function.name)),
                    quote_json(reason)
                ))
            })
            .collect();
        rows.join(",")
    }

    /// Evaluate the runs of one case up to its first failure.
    fn finish(
        &self,
        runs: &[DeclaredTest],
        steps: CommandSteps,
    ) -> Result<Finished, Vec<Diagnostic>> {
        let mut last = None;
        for test in runs {
            let (run, measured) = declared_inputs::interpret_measured(self.whole(), test, steps)
                .map_err(|errors| self.locate(errors))?;
            let failure = test.failure(&run);
            let failed = failure.is_some();
            let (outcome, reason) = match (&run.outcome, measured.status) {
                (TestOutcome::Returned(0), _) => (ProjectExecutionOutcome::Returned(0), failure),
                (TestOutcome::Returned(value), _) => {
                    (ProjectExecutionOutcome::Returned(*value), None)
                }
                (TestOutcome::FuelExhausted, _) => (ProjectExecutionOutcome::FuelExhausted, None),
                (TestOutcome::CallDepthExceeded, _) => {
                    (ProjectExecutionOutcome::CallDepthExceeded, None)
                }
                (TestOutcome::LanguageFailure { .. }, Some(status)) => {
                    (ProjectExecutionOutcome::LanguageFailure(status), None)
                }
                // The status of an undeclared read is that of the read.
                (TestOutcome::Undeclared(_), Some(status)) => {
                    (ProjectExecutionOutcome::LanguageFailure(status), failure)
                }
                _ => {
                    return Err(vec![guard_error(format!(
                        "test case `{}` ended without a status",
                        test.stable_id()
                    ))])
                }
            };
            last = Some(Finished {
                case: ProjectTestCase {
                    stable_id: test.stable_id().to_owned(),
                    name: test.name().to_owned(),
                    outcome,
                    steps_used: measured.steps_used,
                    max_steps: measured.max_steps,
                    failure: self.contract_failure(&run),
                    depth_site: None,
                    fault: None,
                    decision: None,
                },
                reason,
                given: if failed {
                    test.given().to_vec()
                } else {
                    Vec::new()
                },
            });
            if failed {
                break;
            }
        }
        let Some(mut finished) = last else {
            return Err(vec![guard_error(
                "a selected test case has no run".to_owned(),
            )]);
        };
        let combinations = runs[0].combinations();
        if combinations > declared_inputs::MAX_RUNS
            && finished.reason.is_none()
            && finished.case.passed()
        {
            finished.reason = Some(format!(
                "ran {} of {combinations} combinations of its answers",
                declared_inputs::MAX_RUNS
            ));
        }
        Ok(finished)
    }

    fn contract_failure(&self, run: &TestRun) -> Option<ProjectContractFailure> {
        let detail: &ContractFailureDetail =
            run.detail.as_ref().and_then(FailureDetail::contract)?;
        let span = detail.clause_span;
        let clause = self
            .text()
            .get(span.start..span.end)
            .map(str::trim)
            .filter(|text| {
                !text.is_empty() && !text.contains('\n') && text.len() <= MAX_CONTRACT_TEXT_BYTES
            })
            .unwrap_or(&detail.clause_id)
            .to_owned();
        Some(ProjectContractFailure {
            function_id: detail.function_id.clone(),
            phase: detail.phase_text(),
            clause,
            arguments: detail
                .arguments
                .iter()
                .map(|argument| ProjectContractArgument {
                    name: self.authored(&argument.name),
                    ty: argument.ty.clone(),
                    value: argument.value.clone(),
                })
                .collect(),
        })
    }
}
