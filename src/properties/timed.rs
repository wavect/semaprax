//! `properties` with a wall-time limit for each function or instance
//! (`docs/TEST-CASE-TIMEOUT-V1.md`). A run in which none exceeds the limit
//! has the report of a run without one.
use super::*;
use crate::declared_inputs::{CaseBudget, CaseRun};
use serde_json::Value as Json;

/// The outcome and the reason of a case without a result.
pub(super) type Stopped = (&'static str, &'static str);

const TIMED_OUT: Stopped = ("timed_out", "wall_time_exceeded");
const NOT_RUN: Stopped = ("not_run", "earlier_case_timed_out");

/// Run `case` within `budget`, if there is one.
pub(super) fn bounded<T>(
    budget: Option<&CaseBudget>,
    case: impl FnOnce() -> T,
) -> Result<T, Stopped> {
    let Some(budget) = budget else {
        return Ok(case());
    };
    match budget.run(case) {
        CaseRun::Finished(value) => Ok(value),
        CaseRun::TimedOut => Err(TIMED_OUT),
        CaseRun::NotRun => Err(NOT_RUN),
    }
}

/// The limit of `budget` as reports state it.
pub(super) fn limit_ms(budget: Option<&CaseBudget>) -> Option<u64> {
    budget.map(|budget| u64::try_from(budget.limit().as_millis()).unwrap_or(u64::MAX))
}

/// The budget of one bulk report, and the functions that it stopped.
#[derive(Default)]
pub(super) struct Timed<'b> {
    budget: Option<&'b CaseBudget>,
    timed_out: usize,
    not_run: usize,
}

impl<'b> Timed<'b> {
    pub(super) fn new(budget: Option<&'b CaseBudget>) -> Self {
        Self {
            budget,
            ..Self::default()
        }
    }

    /// The result of `analyze`, or `None` with a row for `function` that has
    /// no cases and no counterexample.
    pub(super) fn run<T>(
        &mut self,
        function: &Function,
        entries: &mut Vec<String>,
        analyze: impl FnOnce() -> T,
    ) -> Option<T> {
        let stopped = match bounded(self.budget, analyze) {
            Ok(outcome) => return Some(outcome),
            Err(stopped) => stopped,
        };
        if stopped == TIMED_OUT {
            self.timed_out += 1;
        } else {
            self.not_run += 1;
        }
        entries.push(bformat!(
            "{{\"stable_id\":{},\"name\":{},\"outcome\":\"{}\",\"reason\":\"{}\"}}",
            quote_json(&function.stable_id),
            quote_json(&function.name),
            stopped.0,
            stopped.1,
        ));
        None
    }

    /// The further member of `limits`.
    pub(super) fn limits_json(&self) -> String {
        match limit_ms(self.budget) {
            Some(limit) if self.timed_out > 0 => bformat!(",\"case_timeout_ms\":{}", limit),
            _ => String::new(),
        }
    }

    /// The further members of `summary`.
    pub(super) fn summary_json(&self) -> String {
        if self.timed_out == 0 {
            return String::new();
        }
        bformat!(
            ",\"functions_timed_out\":{},\"functions_not_run\":{}",
            self.timed_out,
            self.not_run
        )
    }
}

pub fn generate(
    source_path: &Path,
    options: &PropertyTestOptions,
) -> Result<String, Vec<Diagnostic>> {
    generate_with_hook(source_path, options, None, &mut |_, _| Ok(()))
}

/// [`generate`], each function with all of its samples and the reduction of
/// its counterexample as one case of `budget`.
pub fn generate_within(
    source_path: &Path,
    options: &PropertyTestOptions,
    budget: &CaseBudget,
) -> Result<String, Vec<Diagnostic>> {
    generate_with_hook(source_path, options, Some(budget), &mut |_, _| Ok(()))
}

/// The functions of a bulk report that its time limit stopped or left out,
/// then the totals. Empty where every function had its time.
pub fn timeout_failures(report: &str) -> Vec<String> {
    match serde_json::from_str(report) {
        Ok(report) => failures(&report),
        Err(_) => vec!["the report is not JSON".to_owned()],
    }
}

pub(super) fn failures(report: &Json) -> Vec<String> {
    let count = |name: &str| report["summary"][name].as_u64().unwrap_or(0);
    let timed_out = count("functions_timed_out");
    if timed_out == 0 {
        return Vec::new();
    }
    let mut lines = Vec::new();
    for function in report["functions"].as_array().into_iter().flatten() {
        let id = function["stable_id"].as_str().unwrap_or_default();
        if function["outcome"] == TIMED_OUT.0 {
            lines.push(format!(
                "timed out {id}: exceeded its wall-time limit of {} ms",
                report["limits"]["case_timeout_ms"]
            ));
        } else if function["outcome"] == NOT_RUN.0 {
            lines.push(format!(
                "not run {id}: an earlier function exceeded its wall-time limit"
            ));
        }
    }
    // Counted before the byte limit of the report drops any row.
    lines.push(format!(
        "{} analyzed, {} deferred, {timed_out} timed out, {} not run of {} functions",
        count("functions_analyzed"),
        count("functions_deferred"),
        count("functions_not_run"),
        count("functions_total")
    ));
    lines
}
