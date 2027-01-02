//! Laws sampled as tests (`docs/FILE-LAWS-V1.md`).

use super::*;
use crate::declared_inputs::{CaseBudget, CaseRun};
use crate::hir::ResolvedProgram;
use crate::interpreter::property_case::Cases;

const REASON_TIMED_OUT: &str = "wall_time_exceeded";
const REASON_NOT_RUN: &str = "not_run";

/// What the samples of one law showed. They never prove it: [`Self::prove`]
/// records a proof that the caller holds.
#[derive(Clone, Debug)]
pub struct LawSample {
    /// The reasoning of a static proof, which only the caller can have.
    proof: Option<&'static str>,
    /// Whether the law fails while it is undecided.
    decided_only: bool,
    stable_id: String,
    name: String,
    proposition: String,
    /// The entry that `properties` reports, or the reason of a deferral.
    entry: Result<serde_json::Value, String>,
}

/// Sample every law of `program` with the inputs that `properties` uses by
/// default. `linked` are the programs of a Project that resolve its imports;
/// the first one that holds a law evaluates its calls into other modules.
pub fn sample_laws(program: &Program, linked: &[&ResolvedProgram]) -> Vec<LawSample> {
    sample_selected_laws(program, linked, &[], &|_| true, None)
}

/// The `selected` laws of one file, each as one case of `budget`: all of its
/// samples and the reduction of a counterexample share one limit.
pub fn sample_laws_within(
    program: &Program,
    selected: &dyn Fn(&str) -> bool,
    budget: &CaseBudget,
) -> Vec<LawSample> {
    sample_selected_laws(program, &[], &[], selected, Some(budget))
}

impl Analyzer<'_> {
    /// Whether the steps or the wall time of this analysis are used up.
    pub(super) fn spent(&self) -> bool {
        self.steps >= self.limit || crate::interpreter::private_deadline::expired()
    }
}

/// `sample_laws` for the laws whose stable identity `selected` accepts.
/// `measured` are the sources of the Project that may declare `decreases`.
pub(crate) fn sample_selected_laws(
    program: &Program,
    linked: &[&ResolvedProgram],
    measured: &[Program],
    selected: &dyn Fn(&str) -> bool,
    budget: Option<&CaseBudget>,
) -> Vec<LawSample> {
    let options = PropertyTestOptions::default();
    let mut analyzer = Analyzer::new(program);
    let mut held = None;
    let mut samples = Vec::new();
    for (index, law) in program.functions.iter().enumerate() {
        if !law.is_law() || !selected(&law.stable_id) {
            continue;
        }
        let holder = linked.iter().position(|linked| {
            linked
                .functions
                .iter()
                .any(|function| function.id.as_str() == law.stable_id)
        });
        if holder != held {
            analyzer.cases = holder.map(|holder| Some(Cases::linked(linked[holder], measured)));
            held = holder;
        }
        // One law cannot spend the steps of the next.
        analyzer.steps = 0;
        let mut analyze = || analyzer.analyze_function(index, law, &options);
        let outcome = match budget {
            Some(budget) => budget.run(analyze),
            None => CaseRun::Finished(analyze()),
        };
        let entry = match outcome {
            CaseRun::Finished(FunctionOutcome::Analyzed(entry)) => {
                serde_json::from_str(&entry.json).map_err(|error| error.to_string())
            }
            CaseRun::Finished(FunctionOutcome::Deferred(reason)) => Err(reason.to_owned()),
            CaseRun::Finished(FunctionOutcome::Exhausted) => {
                Err(REASON_EVALUATION_STEP_BUDGET_EXHAUSTED.to_owned())
            }
            CaseRun::TimedOut => Err(REASON_TIMED_OUT.to_owned()),
            CaseRun::NotRun => Err(REASON_NOT_RUN.to_owned()),
        };
        samples.push(LawSample {
            proof: None,
            decided_only: false,
            stable_id: law.stable_id.clone(),
            name: law.name.clone(),
            proposition: law.ensures_text(0),
            entry,
        });
    }
    samples
}

impl LawSample {
    /// The same samples, with `spelled` applied to every name they report.
    pub(crate) fn respelled(mut self, spelled: &dyn Fn(&str) -> String) -> Self {
        self.name = spelled(&self.name);
        self.proposition = spelled(&self.proposition);
        self.entry = self.entry.map(|entry| {
            let text = spelled(&entry.to_string());
            serde_json::from_str(&text).unwrap_or(entry)
        });
        self
    }

    pub fn stable_id(&self) -> &str {
        &self.stable_id
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    /// The number of samples for which it held.
    pub fn held(&self) -> u64 {
        self.count("discharged_cases")
    }

    /// The seeded samples, and those of them that `requires` left out.
    pub(crate) fn guarded(&self) -> (u64, u64) {
        (self.count("cases_attempted"), self.count("filtered_cases"))
    }

    /// The number of inputs at its constants for which it held (#3072).
    pub fn held_at_constants(&self) -> u64 {
        self.count("boundary_held")
    }

    /// The number of inputs at its constants that stopped at run time (#4241).
    /// The seeded samples that did are counted apart, in `runtime_failures`.
    pub fn stopped_at_constants(&self) -> u64 {
        self.count("boundary_runtime_failures")
    }

    /// `3 samples and 1 input at its constants`: what stopped at run time.
    fn stopped(&self) -> Option<String> {
        let near = near(self.stopped_at_constants());
        match (self.count("runtime_failures"), near) {
            (0, None) => None,
            (samples, None) => Some(format!("{samples} samples")),
            (0, Some(near)) => Some(near),
            (samples, Some(near)) => Some(format!("{samples} samples and {near}")),
        }
    }

    /// Record that the law is proved for every input that meets `requires`
    /// and for which it returns a value. `reasoning` names the proof.
    /// A law that its [`CaseBudget`] stopped or left out keeps that status.
    pub fn prove(&mut self, reasoning: &'static str) {
        if self.interruption() == CaseRun::Finished(()) {
            self.proof = Some(reasoning);
        }
    }

    /// Whether a [`CaseBudget`] stopped this law or left it out.
    pub fn interruption(&self) -> CaseRun<()> {
        match self.entry.as_ref().err().map(String::as_str) {
            Some(REASON_TIMED_OUT) => CaseRun::TimedOut,
            Some(REASON_NOT_RUN) => CaseRun::NotRun,
            _ => CaseRun::Finished(()),
        }
    }

    /// `refuted` by an input that the interpreter evaluated, `proved`,
    /// `undecided` when the inputs that were tried held, or `not_evaluated`.
    pub fn decision(&self) -> &'static str {
        match (
            self.has_counterexample(),
            self.sampled_failure(),
            self.proof,
        ) {
            (true, _, _) => "refuted",
            (false, Some(_), _) => "not_evaluated",
            (false, None, Some(_)) => "proved",
            (false, None, None) => "undecided",
        }
    }

    /// Make the law fail while it is neither proved nor refuted.
    pub fn require_decision(&mut self) {
        self.decided_only = true;
    }

    /// Why the law counts as a failed test: what [`Self::sampled_failure`]
    /// gives, or that it is undecided where a decision is required.
    pub fn failure(&self) -> Option<String> {
        let undecided = || {
            format!(
                "`{}` is undecided: it held on {}, which proves nothing. A law over calls of \
                 integer functions without loops or recursion can be proved; or run without \
                 --fail-undecided",
                self.proposition,
                self.tried()
            )
        };
        self.sampled_failure()
            .or_else(|| (self.decided_only && self.proof.is_none()).then(undecided))
    }

    /// `64 samples`, and the inputs at its constants when it has some.
    fn tried(&self) -> String {
        match self.held_at_constants() {
            0 => format!("{} samples", self.held()),
            more => format!("{} samples and {more} inputs at its constants", self.held()),
        }
    }

    pub fn has_counterexample(&self) -> bool {
        self.entry
            .as_ref()
            .is_ok_and(|entry| !entry["counterexample"].is_null())
    }

    fn count(&self, name: &str) -> u64 {
        self.entry
            .as_ref()
            .ok()
            .and_then(|entry| entry[name].as_u64())
            .unwrap_or_default()
    }

    fn runtime_reasons(&self) -> Vec<&str> {
        self.entry
            .as_ref()
            .ok()
            .and_then(|entry| entry["runtime_reasons"].as_array())
            .into_iter()
            .flatten()
            .filter_map(serde_json::Value::as_str)
            .collect()
    }

    /// Why the samples fail the law. A law that was not evaluated fails, and
    /// so does a law without a single sample that held.
    fn sampled_failure(&self) -> Option<String> {
        let proposition = &self.proposition;
        let entry = match &self.entry {
            Ok(entry) => entry,
            Err(reason) => return Some(format!("`{proposition}` was not evaluated: {reason}")),
        };
        if let Some(arguments) = entry["counterexample"]["arguments"].as_array() {
            let given: Vec<_> = arguments
                .iter()
                .map(|argument| {
                    format!(
                        "{} = {}",
                        argument["name"].as_str().unwrap_or_default(),
                        argument["value"].as_str().unwrap_or_default()
                    )
                })
                .collect();
            return Some(if given.is_empty() {
                format!("`{proposition}` is false")
            } else {
                format!("`{proposition}` is false for {}", given.join(", "))
            });
        }
        let reasons = self.runtime_reasons();
        if reasons.contains(&"callee_ensures_violated") {
            return Some(format!(
                "a function called by `{proposition}` broke its own `ensures`"
            ));
        }
        if reasons.contains(&"measure_not_decreasing") {
            return Some(format!(
                "a `decreases` measure below `{proposition}` did not decrease"
            ));
        }
        if self.held() + self.held_at_constants() > 0 {
            return None;
        }
        let near = near(self.stopped_at_constants())
            .map(|near| format!(" and {near}"))
            .unwrap_or_default();
        Some(format!(
            "no sample decided `{proposition}`: {} filtered by `requires`, {}{near} failed at run time{}; state both ends of each input in `requires`",
            self.count("filtered_cases"),
            self.count("runtime_failures"),
            listed(&reasons),
        ))
    }

    /// The line of a law that held.
    pub fn held_text(&self) -> String {
        let mut text = match self.proof {
            Some(reasoning) => format!(
                "law {} proved ({reasoning}): it holds wherever it returns a value; held on {}",
                self.stable_id,
                self.tried()
            ),
            None => format!(
                "law {} held on {}, not proved",
                self.stable_id,
                self.tried()
            ),
        };
        if let Some(stopped) = self.stopped() {
            text.push_str(&format!(
                "; {stopped} failed at run time{}",
                listed(&self.runtime_reasons())
            ));
        }
        text
    }

    /// `runtime_failures_at_constants` is present only when it is not zero.
    pub fn json(&self) -> serde_json::Value {
        let failure = self.failure();
        let deferred = self.entry.as_ref().err();
        let mut json = self.members(failure, deferred);
        let near = self.stopped_at_constants();
        if near != 0 {
            json["runtime_failures_at_constants"] = near.into();
        }
        json
    }

    fn members(&self, failure: Option<String>, deferred: Option<&String>) -> serde_json::Value {
        serde_json::json!({
            "stable_id": self.stable_id,
            "text": self.proposition,
            "passed": failure.is_none(),
            "decision": self.decision(),
            "proof": self.proof,
            "deferred": deferred,
            "held": self.held(),
            "held_at_constants": self.held_at_constants(),
            "filtered": self.count("filtered_cases"),
            "runtime_failures": self.count("runtime_failures"),
            "runtime_reasons": self.runtime_reasons(),
            "counterexample": self.entry.as_ref().ok().map(|entry| &entry["counterexample"]),
            "failure": failure,
        })
    }
}

/// `1 input at its constants` or `2 inputs at its constants` that stopped at
/// run time; nothing for none.
fn near(stopped: u64) -> Option<String> {
    match stopped {
        0 => None,
        1 => Some("1 input at its constants".to_owned()),
        more => Some(format!("{more} inputs at its constants")),
    }
}

fn listed(reasons: &[&str]) -> String {
    if reasons.is_empty() {
        String::new()
    } else {
        format!(" ({})", reasons.join(", "))
    }
}
