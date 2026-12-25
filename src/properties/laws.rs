//! Laws sampled as tests (`docs/FILE-LAWS-V1.md`).

use super::*;
use crate::hir::ResolvedProgram;
use crate::interpreter::property_case::Cases;

/// What the samples of one law showed. They never prove it.
#[derive(Clone, Debug)]
pub struct LawSample {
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
    sample_selected_laws(program, linked, &[], &|_| true)
}

/// `sample_laws` for the laws whose stable identity `selected` accepts.
/// `measured` are the sources of the Project that may declare `decreases`.
pub(crate) fn sample_selected_laws(
    program: &Program,
    linked: &[&ResolvedProgram],
    measured: &[Program],
    selected: &dyn Fn(&str) -> bool,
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
        let entry = match analyzer.analyze_function(index, law, &options) {
            FunctionOutcome::Analyzed(entry) => {
                serde_json::from_str(&entry.json).map_err(|error| error.to_string())
            }
            FunctionOutcome::Deferred(reason) => Err(reason.to_owned()),
            FunctionOutcome::Exhausted => Err(REASON_EVALUATION_STEP_BUDGET_EXHAUSTED.to_owned()),
        };
        samples.push(LawSample {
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

    /// Why the law counts as a failed test. A law that was not evaluated is
    /// one, and so is a law without a single sample that held.
    pub fn failure(&self) -> Option<String> {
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
        if self.held() > 0 {
            return None;
        }
        Some(format!(
            "no sample decided `{proposition}`: {} filtered by `requires`, {} failed at run time{}; state both ends of each input in `requires`",
            self.count("filtered_cases"),
            self.count("runtime_failures"),
            listed(&reasons),
        ))
    }

    /// The line of a law that held.
    pub fn held_text(&self) -> String {
        let failures = self.count("runtime_failures");
        let mut text = format!(
            "law {} held on {} samples, not proved",
            self.stable_id,
            self.held()
        );
        if failures != 0 {
            text.push_str(&format!(
                "; {failures} samples failed at run time{}",
                listed(&self.runtime_reasons())
            ));
        }
        text
    }

    pub fn json(&self) -> serde_json::Value {
        let failure = self.failure();
        let deferred = self.entry.as_ref().err();
        serde_json::json!({
            "stable_id": self.stable_id,
            "text": self.proposition,
            "passed": failure.is_none(),
            "deferred": deferred,
            "held": self.held(),
            "filtered": self.count("filtered_cases"),
            "runtime_failures": self.count("runtime_failures"),
            "runtime_reasons": self.runtime_reasons(),
            "counterexample": self.entry.as_ref().ok().map(|entry| &entry["counterexample"]),
            "failure": failure,
        })
    }
}

fn listed(reasons: &[&str]) -> String {
    if reasons.is_empty() {
        String::new()
    } else {
        format!(" ({})", reasons.join(", "))
    }
}
