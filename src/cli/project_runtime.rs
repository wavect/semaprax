//! Project execution and profile-selected build reporting for the CLI.

use std::path::Path;

use semaprax::diagnostic::Diagnostic;
use semaprax::project;

use super::super::declared_tests;
use super::super::source_execution::project_program;

/// Only the opt-in projection needs verdicts for failed laws. Their full
/// v1 report contains a human reason, which must never be parsed as a verdict.
#[derive(Default)]
pub(crate) struct Decisions(std::collections::BTreeMap<String, &'static str>);

impl Decisions {
    pub(crate) fn record(&mut self, laws: &[semaprax::properties::LawSample]) {
        self.0.extend(
            laws.iter()
                .map(|law| (law.stable_id().to_owned(), law.decision())),
        );
    }
}

pub(crate) fn execute_held(
    command: &str,
    manifest_path: &Path,
    options: &super::execution::ExecutionOptions,
) -> Result<(), u8> {
    let defaults = project::ProjectExecutionOptions::default();
    // With `--coverage`, `--max-bytes` bounds the printed coverage report.
    let envelope_bytes = options.max_bytes.filter(|_| !options.coverage);
    let execution_options = project::ProjectExecutionOptions::new(
        envelope_bytes.unwrap_or(defaults.max_bytes),
        options.max_steps.unwrap_or(if command == "run" {
            semaprax::interpreter::MAX_STEPS_LIMIT
        } else {
            semaprax::interpreter::RUN_MAX_STEPS
        }),
    )
    .map_err(|error| report(&[error], options.json))?;
    if let Some(selection) = &options.test_selection {
        if !selection.affected_by.is_empty() {
            return execute_affected(manifest_path, selection, options, &execution_options);
        }
        let selected = project::with_authenticated_project(manifest_path, |snapshot| {
            let mut decisions = selection.decisions.then(Decisions::default);
            let (mut output, passed) = snapshot.select_test_cases_with_laws(
                &selection.cases,
                selection.revision.as_deref(),
                &execution_options,
                |revision, laws| {
                    super::super::lint::prove_project_laws(revision, laws);
                    if let Some(decisions) = &mut decisions {
                        decisions.record(laws);
                    }
                },
            )?;
            if selection.brief || selection.lines || options.summary {
                output = project_selection(
                    &output,
                    execution_options.max_bytes,
                    selection.lines,
                    options.summary,
                    decisions.as_ref(),
                )?;
            }
            Ok((output, passed))
        })
        .map_err(|errors| {
            let errors = super::manifest_hint::hint_missing_manifest(errors, manifest_path);
            test_program_or_report(manifest_path, errors, options)
        });
        let (output, passed) = match selected {
            Ok(selected) => selected,
            Err(ended) => return ended,
        };
        if !output.is_empty() {
            println!("{output}");
        }
        return if passed == Some(false) {
            Err(1)
        } else {
            Ok(())
        };
    }
    let mut needed_steps = None;
    let mut declared = Vec::new();
    let mut laws = Vec::new();
    let completed = project::with_authenticated_project(manifest_path, |snapshot| {
        if command == "test" && !options.coverage {
            laws = snapshot.sample_laws()?;
            super::super::lint::prove_project_laws(&snapshot.retain_revision(), &mut laws);
            declared_tests::require_decisions(&mut laws, options);
            if let Some(tests) = snapshot.declared_tests()? {
                declared = declared_tests::run(
                    snapshot.test_program(),
                    None,
                    tests,
                    options.max_steps,
                    None,
                    snapshot.root(),
                    |detail| {
                        let (failure, fault) = snapshot.declared_test_detail(detail);
                        failure_text(failure.as_ref(), fault.as_ref())
                    },
                )?;
                return Ok(None);
            }
        }
        let command_note = if command == "run"
            && matches!(
                snapshot.manifest().project_profile(),
                project::ProjectProfile::UsefulDataCommandV2
                    | project::ProjectProfile::LanguageCommandIoV1
                    | project::ProjectProfile::StdinStreamCommandIoV1
                    | project::ProjectProfile::StdinStreamCommandIoV2
                    | project::ProjectProfile::StdinStreamTextCommandIoV1
                    | project::ProjectProfile::StdinStreamDataCommandIoV1
                    | project::ProjectProfile::StdinStreamDataCommandIoV2
                    | project::ProjectProfile::StdinStreamOwnedDataCommandIoV1
                    | project::ProjectProfile::StdinStreamCollectionRecordCommandIoV1
                    | project::ProjectProfile::StdinStreamNestedOutcomeCommandIoV1
                    | project::ProjectProfile::LineCommandIoV1
                    | project::ProjectProfile::NetworkCommandIoV1
                    | project::ProjectProfile::HttpsCommandIoV1
            ) {
            snapshot.manifest().command().map(|command_id| {
                (
                    snapshot.entry_program().entrypoint.as_str().to_owned(),
                    command_id.to_owned(),
                    snapshot.manifest().project_profile().is_stdin_stream(),
                )
            })
        } else {
            None
        };
        if options.coverage {
            let (execution, coverage) = snapshot.retain_revision().execute_test_with_coverage(
                &execution_options,
                options.max_bytes.unwrap_or(project::DEFAULT_COVERAGE_BYTES),
            )?;
            return Ok(Some((execution, command_note, Some(coverage))));
        }
        let execution = match command {
            "run" => snapshot.execute_entry(&execution_options),
            "test" => snapshot.execute_test(&execution_options),
            _ => unreachable!("validated project execution command"),
        }?;
        // An entry run is effect-free and deterministic: measure what it needs.
        if command == "run"
            && !options.json
            && matches!(
                execution.outcome(),
                project::ProjectExecutionOutcome::FuelExhausted
            )
        {
            if let Some(steps) = super::step_budget::measurement(execution_options.max_steps) {
                let limits =
                    project::ProjectExecutionOptions::new(execution_options.max_bytes, steps)
                        .map_err(|error| vec![error])?;
                let measured = semaprax::interpreter::observation::unobserved(|| {
                    snapshot.execute_entry(&limits)
                })?;
                needed_steps = Some(match measured.outcome() {
                    project::ProjectExecutionOutcome::FuelExhausted => Err(steps),
                    _ => Ok(measured.steps_used()),
                });
            }
        }
        Ok(Some((execution, command_note, None)))
    });
    let completed = match completed {
        Ok(completed) => completed,
        Err(errors) => {
            let errors = super::manifest_hint::hint_missing_manifest(errors, manifest_path);
            if command == "run" && project::ProjectProgram::may_follow(&errors) {
                return project_program::run_after_refusal(manifest_path, errors, options);
            }
            return test_program_or_report(manifest_path, errors, options);
        }
    };
    let Some((execution, command_note, coverage)) = completed else {
        return declared_tests::publish(&declared, &laws, options);
    };

    if !options.json {
        if let Some((entry_id, command_id, streaming)) = command_note {
            let adapters = if streaming {
                "the built native adapter"
            } else {
                "built native and web/npm adapters"
            };
            eprintln!("note: project run executes entry `{entry_id}`; command function `{command_id}` is exercised by {adapters}");
        }
    }

    if options.json {
        println!("{}", execution.envelope());
    }

    match (command, execution.outcome()) {
        ("run", project::ProjectExecutionOutcome::Returned(value)) => {
            if !options.json {
                println!("{value}");
            }
            Ok(())
        }
        ("run", outcome) => {
            if !options.json {
                let detail = failure_text(execution.failure(), execution.fault());
                let line = match outcome {
                    // One plain sentence first, as a single file with effects
                    // has it; the status and the detail lines follow.
                    project::ProjectExecutionOutcome::LanguageFailure(status) => format!(
                        "{}project execution failed with language status {}",
                        super::super::source_execution::failure_sentence(
                            status.domain_id(),
                            u64::from(status.code()),
                            &detail
                        ),
                        project_status_text(status)
                    ),
                    project::ProjectExecutionOutcome::FuelExhausted => super::step_budget::refusal(
                        "project",
                        execution_options.max_steps,
                        needed_steps,
                    ),
                    _ => semaprax::interpreter::call_depth_refusal("project execution"),
                };
                eprint!("{line}\n{detail}");
            }
            Err(1)
        }
        ("test", _) => {
            let result = report_test(&execution, options.json, options.summary);
            if let Some(coverage) = coverage {
                print!("{coverage}");
            }
            declared_tests::publish_laws(&laws, options).and(result)
        }
        _ => unreachable!("validated project execution command"),
    }
}

/// End a command that the ordinary link refused with `errors`: `test` goes on
/// where the Project runs as one program.
fn test_program_or_report(
    manifest_path: &Path,
    errors: Vec<Diagnostic>,
    options: &super::execution::ExecutionOptions,
) -> Result<(), u8> {
    if project::ProjectProgram::may_follow(&errors) {
        project_program::test_after_refusal(manifest_path, errors, options)
    } else {
        Err(report(&errors, options.json))
    }
}

/// `test --affected-by`: run the named cases that can reach a target, or the
/// whole suite when cases cannot stand for it. Stderr counts what was left out.
fn execute_affected(
    manifest_path: &Path,
    selection: &super::execution::TestSelection,
    options: &super::execution::ExecutionOptions,
    execution_options: &project::ProjectExecutionOptions,
) -> Result<(), u8> {
    let outcome = project::with_authenticated_project(manifest_path, |snapshot| {
        let revision = snapshot.retain_revision();
        if let Some(expected) = &selection.revision {
            // Refuses a stale revision before anything is evaluated.
            revision.select_test_cases(&[], Some(expected), execution_options)?;
        }
        let affected = revision.affected_test_cases(&selection.affected_by)?;
        if let Some(reason) = affected.whole_suite {
            eprintln!("affected: the whole suite runs and 0 test cases are left out: {reason}");
            let mut laws = snapshot.sample_laws()?;
            super::super::lint::prove_project_laws(&revision, &mut laws);
            declared_tests::require_decisions(&mut laws, options);
            let execution = snapshot.execute_test(execution_options)?;
            return Ok(Err((execution, laws)));
        }
        eprintln!(
            "affected: {} of {} test cases selected, {} left out",
            affected.cases.len(),
            affected.available,
            affected.available - affected.cases.len()
        );
        let mut decisions = selection.decisions.then(Decisions::default);
        let (mut output, passed) = revision.run_affected_test_cases_with_laws(
            &affected.cases,
            execution_options,
            |revision, laws| {
                super::super::lint::prove_project_laws(revision, laws);
                if let Some(decisions) = &mut decisions {
                    decisions.record(laws);
                }
            },
        )?;
        if selection.lines || options.summary {
            output = project_selection(
                &output,
                execution_options.max_bytes,
                selection.lines,
                options.summary,
                decisions.as_ref(),
            )?;
        }
        Ok(Ok((output, passed)))
    })
    .map_err(|errors| {
        let errors = super::manifest_hint::hint_missing_manifest(errors, manifest_path);
        test_program_or_report(manifest_path, errors, options)
    });
    let outcome = match outcome {
        Ok(outcome) => outcome,
        Err(ended) => return ended,
    };
    match outcome {
        Ok((output, passed)) => {
            if !output.is_empty() {
                println!("{output}");
            }
            if passed == Some(false) {
                Err(1)
            } else {
                Ok(())
            }
        }
        Err((execution, laws)) => {
            if options.json {
                println!("{}", execution.envelope());
            }
            let result = report_test(&execution, options.json, options.summary);
            declared_tests::publish_laws(&laws, options).and(result)
        }
    }
}

/// Project an already bounded, freshly evaluated selection while its inputs
/// remain held. Never use a caller-supplied result as an execution decision.
pub(crate) fn project_selection(
    full: &str,
    max_bytes: usize,
    lines: bool,
    summary: bool,
    decisions: Option<&Decisions>,
) -> Result<String, Vec<Diagnostic>> {
    use serde_json::{json, Value};
    let invalid = || {
        vec![Diagnostic::io(
            "SPX-F105",
            "invalid internal test selection",
        )]
    };
    let row: Value = serde_json::from_str(full).map_err(|_| invalid())?;
    let cases = row["cases"].as_array().ok_or_else(invalid)?;
    let mut failures = Vec::new();
    if row["mode"] == "selected" {
        for (index, case) in cases.iter().enumerate() {
            let outcome = &case["outcome"];
            let mut item = json!({"index":index, "kind":outcome["kind"]});
            match outcome["kind"].as_str() {
                Some("returned") if outcome["value"] == "0" => continue,
                Some("returned") => item["value"] = outcome["value"].clone(),
                Some("language_failure") => {
                    item["domain_id"] = outcome["status"]["domain_id"].clone();
                    item["code"] = outcome["status"]["code"].clone();
                    if let Some(detail) = outcome.get("failure") {
                        item["phase"] = detail["phase"].clone();
                    }
                }
                Some("fuel_exhausted" | "call_depth_exceeded") => {}
                Some("law_held") => continue,
                Some("law_failed" | "test_failed") => item["reason"] = outcome["reason"].clone(),
                _ => return Err(invalid()),
            }
            failures.push(item);
        }
    }
    if summary {
        return Ok(format!(
            "selected {} passed {} failed",
            cases.len() - failures.len(),
            failures.len()
        ));
    }
    if lines {
        let mut output = String::new();
        let mut failures = failures.iter().peekable();
        for (index, case) in cases.iter().enumerate() {
            let id = case["stable_id"].as_str().ok_or_else(invalid)?;
            if id.is_empty() || id.chars().any(|c| c.is_control() || c.is_whitespace()) {
                return Err(invalid());
            }
            if index != 0 {
                output.push('\n');
            }
            let decision = decisions.and_then(|table| table.0.get(id)).copied();
            if row["mode"] == "list" {
                output.push_str(id);
            } else if failures.peek().is_some_and(|item| item["index"] == index) {
                let item = failures.next().ok_or_else(invalid)?;
                let kind = item["kind"].as_str().ok_or_else(invalid)?;
                let reason = match kind {
                    "returned" => {
                        format!("returned {}", item["value"].as_str().ok_or_else(invalid)?)
                    }
                    "language_failure" => match item["phase"].as_str() {
                        Some(phase) => phase.to_owned(),
                        None => format!("language_failure {}", item["code"]),
                    },
                    // One line per case, also for a reason of several.
                    "law_failed" | "test_failed" => item["reason"]
                        .as_str()
                        .ok_or_else(invalid)?
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" "),
                    _ => kind.to_owned(),
                };
                let label = match decision {
                    Some("refuted") => "REFUTED",
                    Some("not_evaluated") => "NOT_EVALUATED",
                    None => "FAIL",
                    _ => return Err(invalid()),
                };
                output.push_str(&format!("{label} {id} {reason}"));
            } else {
                output.push_str(match decision {
                    Some("proved") => "PROVED ",
                    Some("undecided") => "UNDECIDED ",
                    None => "PASS ",
                    _ => return Err(invalid()),
                });
                output.push_str(id);
            }
        }
        if output.len() >= max_bytes {
            return Err(vec![Diagnostic::io(
                "SPX-F104",
                "test lines exceed the max-bytes budget",
            )]);
        }
        return Ok(output);
    }
    let mut brief = json!({
        "schema":"semaprax.project-test-selection-brief.v1",
        "project_revision":row["project_revision"],
        "mode":row["mode"],"suite_executed":false,"passed":row["passed"],
        "available":row["available"],"selected":row["selected"],
        "cases":cases.iter().map(|case|&case["stable_id"]).collect::<Vec<_>>(),
        "evidence":semaprax::audit_capsule::sha256_digest(format!("{full}\n").as_bytes()),
    });
    if let Some(skipped) = row["skipped"].as_array() {
        brief["skipped"] = json!(skipped.len());
    } else {
        brief["failures"] = Value::Array(failures);
    }
    let output = brief.to_string();
    if output.len() >= max_bytes {
        return Err(vec![Diagnostic::io(
            "SPX-F104",
            "brief test selection exceeds the max-bytes budget",
        )]);
    }
    Ok(output)
}

fn skipped_note(skipped: &project::SkippedTestCase) -> String {
    format!(
        "note: `{}` is not a test case: {}; a case is `fn test_<name>()` without parameters",
        skipped.name, skipped.reason
    )
}

/// The human test report. `main` and every named case must return zero; each
/// failing closure is listed by stable identity with its outcome, and a
/// contract failure adds the violated clause and the call's arguments. Any
/// other language failure adds the expression, its operands and its position.
fn report_test(execution: &project::ProjectExecution, json: bool, summary: bool) -> Result<(), u8> {
    let main_failed = !matches!(
        execution.outcome(),
        project::ProjectExecutionOutcome::Returned(0)
    );
    let cases = execution.cases();
    if !json && !summary {
        for skipped in execution.skipped_cases() {
            eprintln!("{}", skipped_note(skipped));
        }
    }
    let failed_cases = cases.iter().filter(|case| !case.passed()).count();
    if summary {
        let failed = failed_cases + usize::from(main_failed);
        let passed = cases.len() + 1 - failed;
        println!(
            "suite {passed} passed {failed} failed {} skipped",
            execution.skipped_cases().len()
        );
        return if failed == 0 { Ok(()) } else { Err(1) };
    }
    if !main_failed && failed_cases == 0 {
        if !json {
            if cases.is_empty() {
                println!("project tests passed");
            } else {
                println!("project tests passed ({} named cases)", cases.len());
            }
        }
        return Ok(());
    }
    if json {
        return Err(1);
    }
    eprint!("{}", failure_report(execution, main_failed, failed_cases));
    Err(1)
}

/// The human text of one test execution and whether it passed, as `test`
/// prints it, for a caller that owns another output channel.
pub(crate) fn test_text(execution: &project::ProjectExecution) -> (bool, String) {
    let mut text = String::new();
    for skipped in execution.skipped_cases() {
        text.push_str(&skipped_note(skipped));
        text.push('\n');
    }
    let main_failed = !matches!(
        execution.outcome(),
        project::ProjectExecutionOutcome::Returned(0)
    );
    let cases = execution.cases();
    let failed_cases = cases.iter().filter(|case| !case.passed()).count();
    let passed = !main_failed && failed_cases == 0;
    if passed {
        text.push_str(&format!(
            "project tests passed ({} named cases)\n",
            cases.len()
        ));
    } else {
        text.push_str(&failure_report(execution, main_failed, failed_cases));
    }
    (passed, text)
}

fn failure_report(
    execution: &project::ProjectExecution,
    main_failed: bool,
    failed_cases: usize,
) -> String {
    let cases = execution.cases();
    let mut report = String::new();
    if main_failed {
        report.push_str(&format!(
            "failed {}: {}\n{}{}",
            execution.stable_id(),
            outcome_text(execution.outcome()),
            failure_text(execution.failure(), execution.fault()),
            decision_text(execution.decision())
        ));
        if let Some(site) = execution.depth_site() {
            report.push_str(site);
            report.push('\n');
        }
    }
    for case in cases.iter().filter(|case| !case.passed()) {
        report.push_str(&format!(
            "failed {}: {}\n{}{}",
            case.stable_id(),
            outcome_text(case.outcome()),
            failure_text(case.failure(), case.fault()),
            decision_text(case.decision())
        ));
        if let Some(site) = case.depth_site() {
            report.push_str(site);
            report.push('\n');
        }
    }
    let failure_count = if main_failed {
        format!("main plus {failed_cases} of {} named cases", cases.len())
    } else {
        format!("{failed_cases} of {} named cases", cases.len())
    };
    report.push_str(&format!(
        "project tests failed: {failure_count} in {}\n  help: a test passes by returning 0; a nonzero return is the failing check's code or count{}\n",
        execution.module(),
        if cases.is_empty() {
            ", so give each check its own `fn test_<name>() -> i64` in the test module to have it reported by name"
        } else {
            ""
        }
    ));
    report
}

fn project_status_text(status: &semaprax::conformance::NormalizedStatus) -> String {
    let mut line = status.to_json();
    if status.domain_id() == semaprax::conformance::ARITHMETIC_STATUS_DOMAIN_V1 {
        line.push_str(super::super::source_execution::status_meaning(
            status.domain_id(),
            u64::from(status.code()),
        ));
    }
    line
}

fn outcome_text(outcome: &project::ProjectExecutionOutcome) -> String {
    match outcome {
        project::ProjectExecutionOutcome::Returned(value) => format!("returned {value}"),
        project::ProjectExecutionOutcome::LanguageFailure(status) => {
            format!("language status {}", project_status_text(status))
        }
        project::ProjectExecutionOutcome::FuelExhausted => "step budget exhausted".to_owned(),
        project::ProjectExecutionOutcome::CallDepthExceeded => {
            "call-depth bound exceeded".to_owned()
        }
    }
}

/// The condition that ended a failing test and both sides of its comparison,
/// or nothing when no single condition decided the result.
fn decision_text(decision: Option<&project::ProjectTestDecision>) -> String {
    use super::super::source_execution::contract_detail::{bounded, MAX_TEXT_BYTES};
    use semaprax::diagnostic::terminal_field;
    let Some(decision) = decision else {
        return String::new();
    };
    let condition = bounded(&decision.condition, MAX_TEXT_BYTES);
    let mut report = format!(
        "  condition: {} was {} at {}:{}:{}\n",
        terminal_field(&condition),
        decision.value,
        terminal_field(&decision.path),
        decision.line,
        decision.column
    );
    if let Some(comparison) = &decision.comparison {
        report.push_str(&format!(
            "  values: left = {}, right = {}",
            terminal_field(&comparison.left),
            terminal_field(&comparison.right)
        ));
        if let Some(part) = &comparison.part {
            let part = bounded(part, MAX_TEXT_BYTES);
            report.push_str(&format!(" in {}", terminal_field(&part)));
        }
        report.push('\n');
    }
    report
}

/// The tests of a Project on boundary answers; empty when none declares inputs.
pub(crate) fn boundary_answers(
    manifest_path: &Path,
    options: &super::execution::ExecutionOptions,
) -> Result<Vec<(semaprax::declared_inputs::boundary::BoundaryRun, String)>, u8> {
    project::with_authenticated_project(manifest_path, |snapshot| {
        let tests = snapshot.declared_tests()?.unwrap_or_default();
        declared_tests::boundary::located(snapshot.test_program(), &tests, options, |detail| {
            let (failure, fault) = snapshot.declared_test_detail(detail);
            failure_text(failure.as_ref(), fault.as_ref())
        })
    })
    .map_err(|errors| {
        let errors = super::manifest_hint::hint_missing_manifest(errors, manifest_path);
        report(&errors, options.json)
    })
}

/// Indented lines naming the violated clause and the call's arguments, or the
/// failing expression and its operands, or nothing without failure detail.
pub(crate) fn failure_text(
    failure: Option<&project::ProjectContractFailure>,
    fault: Option<&project::ProjectRuntimeFault>,
) -> String {
    use super::super::source_execution::contract_detail;
    let Some(failure) = failure else {
        return fault.map_or_else(String::new, |fault| {
            contract_detail::fault_lines(
                &fault.function_id,
                fault.operands.as_deref(),
                fault
                    .source
                    .as_ref()
                    .map(|(path, located)| (path.as_str(), located)),
            )
        });
    };
    contract_detail::lines(
        failure.phase,
        &failure.clause,
        &failure.function_id,
        failure
            .arguments
            .iter()
            .map(|argument| (argument.name.as_str(), argument.value.as_str())),
    )
}

pub(crate) fn build_success(
    target: &str,
    profile: project::ProjectProfile,
    output: &Path,
) -> String {
    format!(
        "built {} {}",
        build_product(target, profile),
        semaprax::diagnostic::terminal_field(&output.to_string_lossy())
    )
}

fn build_product(target: &str, profile: project::ProjectProfile) -> &'static str {
    match (target, profile) {
        ("native", _) => "project native executable",
        ("rust", project::ProjectProfile::FlatOwnedRecordApiV1) => {
            "Project v9 Native Rust flat owned-record package"
        }
        ("rust", project::ProjectProfile::OwnedUtf8ApiV1) => {
            "Project v10 Native Rust owned-data package"
        }
        ("rust", project::ProjectProfile::NestedOwnedRecordApiV1) => {
            "Project v11 Native Rust nested owned-record package"
        }
        ("rust", project::ProjectProfile::ScalarV1) => "Project v1 Native Rust SDK package",
        ("rust", _) => "Project v8 Native Rust owned-data package",
        ("npm", project::ProjectProfile::FlatOwnedRecordApiV1) => "Project v9 npm package",
        ("npm", project::ProjectProfile::OwnedUtf8ApiV1) => "Project v10 npm package",
        ("npm", project::ProjectProfile::NestedOwnedRecordApiV1) => "Project v11 npm package",
        ("npm", project::ProjectProfile::NetworkCommandIoV1) => "Project v12 network npm package",
        ("npm", project::ProjectProfile::HttpsCommandIoV1) => "Project v13 HTTPS npm package",
        ("npm", _) => "Project v2 npm package",
        ("oci", project::ProjectProfile::UsefulDataV1) => {
            "Project v3 Useful Data OCI deployable artifact"
        }
        ("oci", _) => "Project v1 scalar OCI deployable artifact",
        _ => "project web package",
    }
}

pub(crate) fn report_build_success(
    target: &str,
    profile: project::ProjectProfile,
    output: &Path,
    json: bool,
) {
    if json {
        println!(
            "{}",
            serde_json::json!({
                "status": "built",
                "target": target,
                "product": build_product(target, profile),
                "output": output.display().to_string(),
            })
        );
    } else {
        println!("{}", build_success(target, profile, output));
    }
}

fn report(errors: &[Diagnostic], json: bool) -> u8 {
    if json {
        for error in errors {
            println!("{}", error.json());
        }
    } else {
        for error in super::identity_notes::folded(errors).iter() {
            eprintln!("{error}");
        }
    }
    1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_build_status_keeps_the_output_in_one_field() {
        let message = build_success(
            "rust",
            project::ProjectProfile::ScalarV1,
            Path::new("dir\n\t\u{202e}π"),
        );
        assert_eq!(
            message,
            r"built Project v1 Native Rust SDK package dir\n\t\u{202e}π"
        );
    }

    #[test]
    fn profile_selected_success_labels_are_exact() {
        let output = Path::new("dist");
        assert_eq!(
            build_success("rust", project::ProjectProfile::ScalarV1, output),
            "built Project v1 Native Rust SDK package dist"
        );
        assert_eq!(
            build_success(
                "rust",
                project::ProjectProfile::FlatOwnedRecordApiV1,
                output,
            ),
            "built Project v9 Native Rust flat owned-record package dist"
        );
        assert_eq!(
            build_success("npm", project::ProjectProfile::FlatOwnedRecordApiV1, output),
            "built Project v9 npm package dist"
        );
        assert_eq!(
            build_success("rust", project::ProjectProfile::OwnedDataApiV1, output),
            "built Project v8 Native Rust owned-data package dist"
        );
        assert_eq!(
            build_success("npm", project::ProjectProfile::OwnedUtf8ApiV1, output),
            "built Project v10 npm package dist"
        );
        assert_eq!(
            build_success(
                "rust",
                project::ProjectProfile::NestedOwnedRecordApiV1,
                output,
            ),
            "built Project v11 Native Rust nested owned-record package dist"
        );
        assert_eq!(
            build_success(
                "npm",
                project::ProjectProfile::NestedOwnedRecordApiV1,
                output,
            ),
            "built Project v11 npm package dist"
        );
    }
}
