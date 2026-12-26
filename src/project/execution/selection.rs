//! Inert discovery and exact named-case execution on one retained revision.
//! Neither mode invokes the suite entry as an independent test. A law of the
//! Project (`docs/FILE-LAWS-V1.md`) is a case with its own stable identity.
use super::{
    cases, guard_error, report, ProjectExecutionOptions, ProjectRevision, ProjectTestCase,
};
use crate::bounded_output::{budgeted_format, with_limit};
use crate::diagnostic::{quote_json, Diagnostic};
use crate::project::{source_command, MAX_STABLE_ID_BYTES};
use crate::properties::LawSample;
use std::collections::BTreeSet;

const DOMAIN: &[u8] = b"semaprax.project-test-selection.payload.v1\0";

pub(super) fn refusal(text: &str) -> Vec<Diagnostic> {
    vec![Diagnostic::io("SPX-F117", text.to_owned())]
}

/// The row of one law, with what its samples showed when it ran. No fuel is
/// reported: samples have the bounds of `semaprax properties`.
pub(super) fn law_row(stable_id: &str, name: &str, sample: Option<&LawSample>) -> String {
    let outcome = match sample.map(|sample| (sample.failure(), sample)) {
        None => String::new(),
        Some((None, sample)) => budgeted_format(format_args!(
            ",\"outcome\":{{\"kind\":\"law_held\",\"held\":{},\"held_at_constants\":{},\"decision\":\"{}\"}}",
            sample.held(),
            sample.held_at_constants(),
            sample.decision()
        )),
        Some((Some(reason), _)) => budgeted_format(format_args!(
            ",\"outcome\":{{\"kind\":\"law_failed\",\"reason\":{}}}",
            quote_json(&reason)
        )),
    };
    budgeted_format(format_args!(
        "{{\"stable_id\":{},\"name\":{},\"kind\":\"law\"{outcome}}}",
        quote_json(stable_id),
        quote_json(name)
    ))
}

/// The rows in stable identity order.
pub(super) fn joined(mut rows: Vec<(&str, String)>) -> String {
    rows.sort_by(|left, right| left.0.cmp(right.0));
    let rows: Vec<_> = rows.into_iter().map(|(_, row)| row).collect();
    rows.join(",")
}

/// The distinct identities of `ids`, within the limits of one selection.
pub(super) fn requested(ids: &[String]) -> Result<BTreeSet<&str>, Vec<Diagnostic>> {
    if ids.len() > ProjectRevision::MAX_SELECTED_TESTS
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
    Ok(requested)
}

/// The facts of one selection report.
pub(super) struct Envelope<'a> {
    pub(super) revision: &'a str,
    pub(super) module: &'a str,
    pub(super) main: &'a str,
    pub(super) available: usize,
    pub(super) selected: usize,
    /// Absent for a list, which runs nothing.
    pub(super) passed: Option<bool>,
    pub(super) rows: &'a str,
    /// Present for a list only.
    pub(super) skipped: Option<&'a str>,
}

pub(super) fn envelope(facts: &Envelope<'_>) -> String {
    let skipped = facts.skipped.map_or_else(String::new, |skipped| {
        budgeted_format(format_args!(",\"skipped\":[{skipped}]"))
    });
    let payload = budgeted_format(format_args!(
        concat!(
            "{{\"schema\":\"semaprax.project-test-selection.v1\",\"mode\":\"{}\",",
            "\"project_revision\":{},\"module\":{},\"main\":{},\"available\":{},",
            "\"selected\":{},\"suite_executed\":false,\"passed\":{},\"cases\":[{}]{}}}"
        ),
        if facts.passed.is_none() {
            "list"
        } else {
            "selected"
        },
        quote_json(facts.revision),
        quote_json(facts.module),
        quote_json(facts.main),
        facts.available,
        facts.selected,
        match facts.passed {
            Some(true) => "true",
            Some(false) => "false",
            None => "null",
        },
        facts.rows,
        skipped
    ));
    let digest = report::domain_digest(DOMAIN, payload.as_bytes());
    budgeted_format(format_args!(
        "{},\"payload_digest\":{}}}",
        payload.strip_suffix('}').unwrap_or_default(),
        quote_json(&digest)
    ))
}

/// `output`, unless it reached the byte budget.
pub(super) fn within(
    output: String,
    overflowed: bool,
    max_bytes: usize,
) -> Result<String, Vec<Diagnostic>> {
    if overflowed || output.len() >= max_bytes {
        return Err(vec![Diagnostic::io(
            "SPX-F104",
            "project test selection exceeds the max-bytes budget; refusing to truncate".to_owned(),
        )]);
    }
    Ok(output)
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
        self.select_test_cases_with_laws(ids, expected_revision, options, |_, _| {})
    }

    /// Run the same selection, letting the caller annotate only its sampled
    /// laws with proofs from this checked revision before reporting them.
    pub fn select_test_cases_with_laws(
        &self,
        ids: &[String],
        expected_revision: Option<&str>,
        options: &ProjectExecutionOptions,
        decide: impl FnOnce(&Self, &mut [LawSample]),
    ) -> Result<(String, Option<bool>), Vec<Diagnostic>> {
        ProjectExecutionOptions::new(options.max_bytes, options.max_steps)
            .map_err(|error| vec![error])?;
        if expected_revision.is_some_and(|expected| expected != self.project_revision()) {
            return Err(refusal("test selection project revision is stale"));
        }
        let requested = requested(ids)?;
        self.evaluate_selection(&requested, ids.is_empty(), options, decide)
    }

    /// Run the cases `affected_test_cases` chose. None is an empty run, not
    /// discovery, and the explicit selection limit does not apply.
    pub fn run_affected_test_cases(
        &self,
        ids: &[String],
        options: &ProjectExecutionOptions,
    ) -> Result<(String, Option<bool>), Vec<Diagnostic>> {
        self.run_affected_test_cases_with_laws(ids, options, |_, _| {})
    }

    /// Run the same selection, letting the caller annotate only its sampled
    /// laws with proofs from this checked revision before reporting them.
    pub fn run_affected_test_cases_with_laws(
        &self,
        ids: &[String],
        options: &ProjectExecutionOptions,
        decide: impl FnOnce(&Self, &mut [LawSample]),
    ) -> Result<(String, Option<bool>), Vec<Diagnostic>> {
        ProjectExecutionOptions::new(options.max_bytes, options.max_steps)
            .map_err(|error| vec![error])?;
        let requested = ids.iter().map(String::as_str).collect();
        self.evaluate_selection(&requested, false, options, decide)
    }

    fn evaluate_selection(
        &self,
        requested: &BTreeSet<&str>,
        list: bool,
        options: &ProjectExecutionOptions,
        decide: impl FnOnce(&Self, &mut [LawSample]),
    ) -> Result<(String, Option<bool>), Vec<Diagnostic>> {
        let program = self.test_program();
        let module = self.manifest().test_module();
        if program.module != module {
            return Err(vec![guard_error(
                "test selection module mismatch".to_owned(),
            )]);
        }
        let available: Vec<_> = cases::case_selection(self, program, module).collect();
        let law_sources = self.law_sources()?;
        let laws: Vec<_> = law_sources
            .iter()
            .flat_map(|source| source.functions.iter().map(move |law| (source, law)))
            .filter(|(_, law)| law.is_law())
            .collect();
        let mut sampled = Vec::new();
        let executed = if list {
            Vec::new()
        } else {
            // Validate the entire selection before evaluating any case.
            let selected: Vec<_> = available
                .iter()
                .copied()
                .filter(|f| requested.contains(f.id.as_str()))
                .collect();
            let selected_laws = laws
                .iter()
                .filter(|(_, law)| requested.contains(law.stable_id.as_str()))
                .count();
            if selected.len() + selected_laws != requested.len() {
                return Err(refusal(
                    "test selection requires exact named case IDs from --list",
                ));
            }
            // A law reads no input, so laws alone need no runner of cases.
            if selected_laws == 0 || !selected.is_empty() {
                self.refuse_declared_tests()?;
                source_command::require_interpreter(self.manifest().project_profile())
                    .map_err(|error| vec![error])?;
            }
            if selected_laws != 0 {
                sampled = self.sample_laws_of(&law_sources, &|id| requested.contains(id));
                decide(self, &mut sampled);
            }
            match cases::run_selected(self, program, selected.into_iter(), options, None)? {
                cases::CaseRun::Completed(rows) => rows,
                cases::CaseRun::Cancelled { .. } => {
                    return Err(vec![guard_error(
                        "unexpected test selection cancellation".to_owned(),
                    )])
                }
            }
        };
        let passed = (!list).then(|| {
            executed.iter().all(ProjectTestCase::passed)
                && sampled.iter().all(|law| law.failure().is_none())
        });
        let (output, overflowed) = with_limit(options.max_bytes, || {
            let (rows, skipped) = if list {
                let rows = available
                    .iter()
                    .map(|f| {
                        let row = budgeted_format(format_args!(
                            "{{\"stable_id\":{},\"name\":{}}}",
                            quote_json(f.id.as_str()),
                            quote_json(&f.name)
                        ));
                        (f.id.as_str(), row)
                    })
                    .chain(laws.iter().map(|(_, law)| {
                        let id = law.stable_id.as_str();
                        (id, law_row(id, &law.name, None))
                    }))
                    .collect();
                let rows = joined(rows);
                let skipped = cases::skipped_selection(self, program, module)
                    .iter()
                    // A law named `test_…` is listed above.
                    .filter(|f| {
                        !laws
                            .iter()
                            .any(|(source, law)| source.module == module && law.name == f.name)
                    })
                    .map(|f| {
                        budgeted_format(format_args!(
                            "{{\"name\":{},\"reason\":{}}}",
                            quote_json(&f.name),
                            quote_json(f.reason)
                        ))
                    })
                    .collect::<Vec<_>>()
                    .join(",");
                (rows, Some(skipped))
            } else {
                let rows = executed
                    .iter()
                    .map(|case| {
                        let row = report::cases_json(std::slice::from_ref(case));
                        (case.stable_id(), row)
                    })
                    .chain(sampled.iter().map(|law| {
                        let row = law_row(law.stable_id(), law.name(), Some(law));
                        (law.stable_id(), row)
                    }))
                    .collect();
                (joined(rows), None)
            };
            envelope(&Envelope {
                revision: self.project_revision(),
                module,
                main: program.entrypoint.as_str(),
                available: available.len() + laws.len(),
                selected: executed.len() + sampled.len(),
                passed,
                rows: &rows,
                skipped: skipped.as_deref(),
            })
        });
        within(output, overflowed, options.max_bytes).map(|output| (output, passed))
    }
}
