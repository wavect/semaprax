//! Inert discovery and exact named-case execution on one retained revision.
//! Neither mode invokes the suite entry as an independent test.
use super::{
    cases, guard_error, report, ProjectExecutionOptions, ProjectRevision, ProjectTestCase,
};
use crate::bounded_output::{budgeted_format, with_limit};
use crate::diagnostic::{quote_json, Diagnostic};
use crate::project::{source_command, MAX_STABLE_ID_BYTES};
use std::collections::BTreeSet;

const DOMAIN: &[u8] = b"semaprax.project-test-selection.payload.v1\0";

fn refusal(text: &str) -> Vec<Diagnostic> {
    vec![Diagnostic::io("SPX-F117", text.to_owned())]
}

impl ProjectRevision {
    /// Maximum number of independent named roots in one selected run.
    pub const MAX_SELECTED_TESTS: usize = 64;

    /// An empty selector list requests discovery only. Otherwise execute
    /// exactly the selected named roots in stable order. The second result
    /// describes only those roots and is absent on discovery.
    pub fn select_test_cases(
        &self,
        ids: &[String],
        expected_revision: Option<&str>,
        options: &ProjectExecutionOptions,
    ) -> Result<(String, Option<bool>), Vec<Diagnostic>> {
        ProjectExecutionOptions::new(options.max_bytes, options.max_steps)
            .map_err(|error| vec![error])?;
        if expected_revision.is_some_and(|expected| expected != self.project_revision()) {
            return Err(refusal("test selection project revision is stale"));
        }
        if ids.len() > Self::MAX_SELECTED_TESTS
            || ids
                .iter()
                .any(|id| id.is_empty() || id.len() > MAX_STABLE_ID_BYTES)
        {
            return Err(refusal("test selection exceeds stable ID or case limits"));
        }
        let requested: BTreeSet<_> = ids.iter().map(String::as_str).collect();
        if requested.len() != ids.len() {
            return Err(refusal("test selection repeats a stable ID"));
        }
        self.evaluate_selection(&requested, ids.is_empty(), options)
    }

    /// Run the cases `affected_test_cases` chose. None is an empty run, not
    /// discovery, and the explicit selection limit does not apply.
    pub fn run_affected_test_cases(
        &self,
        ids: &[String],
        options: &ProjectExecutionOptions,
    ) -> Result<(String, Option<bool>), Vec<Diagnostic>> {
        ProjectExecutionOptions::new(options.max_bytes, options.max_steps)
            .map_err(|error| vec![error])?;
        let requested = ids.iter().map(String::as_str).collect();
        self.evaluate_selection(&requested, false, options)
    }

    fn evaluate_selection(
        &self,
        requested: &BTreeSet<&str>,
        list: bool,
        options: &ProjectExecutionOptions,
    ) -> Result<(String, Option<bool>), Vec<Diagnostic>> {
        let program = self.test_program();
        let module = self.manifest().test_module();
        if program.module != module {
            return Err(vec![guard_error(
                "test selection module mismatch".to_owned(),
            )]);
        }
        let available: Vec<_> = cases::case_selection(self, program, module).collect();
        let executed = if list {
            Vec::new()
        } else {
            // Validate the entire selection before evaluating any case.
            let selected: Vec<_> = available
                .iter()
                .copied()
                .filter(|f| requested.contains(f.id.as_str()))
                .collect();
            if selected.len() != requested.len() {
                return Err(refusal(
                    "test selection requires exact named case IDs from --list",
                ));
            }
            self.refuse_declared_tests()?;
            source_command::require_interpreter(self.manifest().project_profile())
                .map_err(|error| vec![error])?;
            match cases::run_selected(self, program, selected.into_iter(), options, None)? {
                cases::CaseRun::Completed(rows) => rows,
                cases::CaseRun::Cancelled { .. } => {
                    return Err(vec![guard_error(
                        "unexpected test selection cancellation".to_owned(),
                    )])
                }
            }
        };
        let passed = (!list).then(|| executed.iter().all(ProjectTestCase::passed));
        let (output, overflowed) = with_limit(options.max_bytes, || {
            let (rows, skipped) = if list {
                let rows = available
                    .iter()
                    .map(|f| {
                        budgeted_format(format_args!(
                            "{{\"stable_id\":{},\"name\":{}}}",
                            quote_json(f.id.as_str()),
                            quote_json(&f.name)
                        ))
                    })
                    .collect::<Vec<_>>()
                    .join(",");
                let skipped = cases::skipped_selection(self, program, module)
                    .iter()
                    .map(|f| {
                        budgeted_format(format_args!(
                            "{{\"name\":{},\"reason\":{}}}",
                            quote_json(&f.name),
                            quote_json(f.reason)
                        ))
                    })
                    .collect::<Vec<_>>()
                    .join(",");
                (
                    rows,
                    budgeted_format(format_args!(",\"skipped\":[{skipped}]")),
                )
            } else {
                (report::cases_json(&executed), String::new())
            };
            let payload = budgeted_format(format_args!(
                concat!(
                    "{{\"schema\":\"semaprax.project-test-selection.v1\",\"mode\":\"{}\",",
                    "\"project_revision\":{},\"module\":{},\"main\":{},\"available\":{},",
                    "\"selected\":{},\"suite_executed\":false,\"passed\":{},\"cases\":[{}]{}}}"
                ),
                if list { "list" } else { "selected" },
                quote_json(self.project_revision()),
                quote_json(module),
                quote_json(program.entrypoint.as_str()),
                available.len(),
                executed.len(),
                match passed {
                    Some(true) => "true",
                    Some(false) => "false",
                    None => "null",
                },
                rows,
                skipped
            ));
            let digest = report::domain_digest(DOMAIN, payload.as_bytes());
            budgeted_format(format_args!(
                "{},\"payload_digest\":{}}}",
                payload.strip_suffix('}').unwrap_or_default(),
                quote_json(&digest)
            ))
        });
        if overflowed || output.len() >= options.max_bytes {
            return Err(vec![Diagnostic::io(
                "SPX-F104",
                "project test selection exceeds the max-bytes budget; refusing to truncate"
                    .to_owned(),
            )]);
        }
        Ok((output, passed))
    }
}
