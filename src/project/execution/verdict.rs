//! `check <project> --contract-verdict`: one report over the existing routes.
//!
//! The Project check proves types, effects and ownership. A clause counts as
//! proved, or as refuted, only when the caller says which reasoning decides
//! it. Every other clause is reported as evaluated at run time (by a passing
//! test or a property sample), as not evaluated, or as violated. The verdict
//! is never positive when a part was skipped.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};

use super::{ProjectContractFailure, ProjectExecutionOptions, ProjectExecutionOutcome};
use super::{ProjectRevision, ProjectTestCase};
use crate::ast::{Expr, Function, ParamMode, Program, Type, TypeDeclarationKind};
use crate::diagnostic::{terminal_field, Diagnostic};
use crate::interpreter::observation;
use crate::properties::LawSample;

mod invariants;
mod sites;
mod source;
pub use source::{sampled_counterexamples, source_contract_verdict};

pub const PROJECT_CONTRACT_VERDICT_SCHEMA: &str = "semaprax.project-contract-verdict.v1";

/// How one clause was decided without running the Project.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProjectDecidedClause {
    pub reasoning: &'static str,
    /// The interval of each value that the clause names, when the body decides.
    pub derivation: Vec<(String, i128, i128)>,
    /// Arguments that make the clause false; `None` for a proved clause.
    pub witness: Option<String>,
    /// Callee clauses, checked only at run time, that the decision assumes.
    /// Such a clause is not counted as proved.
    pub rests_on: Vec<String>,
}

/// Decided clauses, by source path and the first and last byte of the clause.
pub type ProjectDecidedClauses = BTreeMap<(String, usize, usize), ProjectDecidedClause>;

/// What `lock --verify` found for this revision.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProjectLockStatus {
    Verified,
    Missing,
    Mismatch,
}

impl ProjectLockStatus {
    fn text(self) -> &'static str {
        match self {
            Self::Verified => "verified",
            Self::Missing => "skipped, no semaprax.lock",
            Self::Mismatch => "mismatch",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProjectContractVerdict {
    /// Nothing failed, no part was skipped and every clause was evaluated.
    pub passed: bool,
    pub json: String,
    pub text: String,
}

struct Clause {
    owner: String,
    phase: &'static str,
    index: usize,
    path: String,
    line: usize,
    text: String,
    /// The source slice a contract failure reports.
    source: String,
    proof: Option<ProjectDecidedClause>,
    violated: Option<String>,
    evaluated: Vec<String>,
    /// Byte offset of the clause in its source.
    at: usize,
    /// Why no run evaluated the clause, when that is known.
    unran: Option<String>,
    /// The function's name, when a test can call it with literals.
    call: Option<String>,
    /// Vector owners can be reconstructed only from typed property samples.
    vector_call: Option<String>,
    /// A `requires` of a law, which chooses its samples.
    guard: bool,
}

impl Clause {
    /// A decision that rests on nothing unproved.
    fn proved(&self) -> Option<&ProjectDecidedClause> {
        self.proof
            .as_ref()
            .filter(|proof| proof.rests_on.is_empty())
    }

    /// A law's `requires` is evaluated on every sample (#3072): say how many
    /// of the seeded ones it let through.
    fn chose(&mut self, sampled: u64, filtered: u64) {
        if self.guard && sampled != 0 && self.evaluated.is_empty() {
            let met = sampled.saturating_sub(filtered);
            self.evaluated.push(format!(
                "the `requires` of this law let {met} of {sampled} sampled inputs through"
            ));
        }
    }

    fn status(&self) -> &'static str {
        if self.violated.is_some() {
            "counterexample"
        } else if self.proved().is_some() {
            "proved_statically"
        } else if self.evaluated.is_empty() {
            "not_checked"
        } else {
            "run_time"
        }
    }

    fn evidence(&self) -> String {
        if let Some(violated) = &self.violated {
            return violated.clone();
        }
        let ran = if self.evaluated.is_empty() {
            match &self.unran {
                Some(reason) => format!("not run: {reason}"),
                None => "no test or sample evaluated it".to_owned(),
            }
        } else {
            self.evaluated.join("; ")
        };
        let Some(proof) = &self.proof else {
            return ran;
        };
        let reasoning = proof.reasoning;
        let of_loops = invariants::evidence(reasoning, self.phase, &proof.rests_on, &ran);
        if let Some(text) = of_loops {
            return text;
        }
        if !reasoning.starts_with("body_") {
            return format!("holds for every value ({reasoning}), so it says nothing");
        }
        let ranges: Vec<_> = proof
            .derivation
            .iter()
            .map(|(name, low, high)| format!("{name} in [{low}, {high}]"))
            .collect();
        let ranges = ranges.join(", ");
        if reasoning == "body_paths" {
            return format!("holds whenever the body returns ({reasoning})");
        }
        if proof.rests_on.is_empty() {
            return format!("holds whenever the body returns ({reasoning}): {ranges}");
        }
        let rests = proof.rests_on.join(", ");
        format!("{ran}; the body gives it if {rests} holds ({reasoning}): {ranges}")
    }
}

/// The clauses of every declared source, in source order.
fn clauses(
    revision: &ProjectRevision,
    decided: &ProjectDecidedClauses,
) -> Result<Vec<Clause>, Vec<Diagnostic>> {
    let mut found = Vec::new();
    for source in revision.sources() {
        if source.source_graph_schema() == "semaprax.native-law.v1" {
            continue;
        }
        let (program, _) = crate::parse_with_comments(source.source(), source.path())
            .map_err(|error| vec![error])?;
        clauses_of(
            source.path(),
            source.source(),
            &program,
            decided,
            &mut found,
        );
    }
    Ok(found)
}

/// The clauses of one source.
fn clauses_of(
    path: &str,
    source: &str,
    program: &Program,
    decided: &ProjectDecidedClauses,
    found: &mut Vec<Clause>,
) {
    let mut add = |owner: &str, function: Option<&Function>, phase: &'static str, list: &[Expr]| {
        let vector = function.is_some_and(|f| {
            f.params
                .iter()
                .any(|p| matches!(&p.ty, Type::Named { name, .. } if name == "Vec"))
        });
        let call = function.filter(|f| {
            !vector
                && f.params
                    .iter()
                    .all(|p| matches!(p.mode, ParamMode::Value | ParamMode::Own))
        });
        let vector_call = function.filter(|f| {
            vector && source.get(f.name_span.start..f.name_span.end) == Some(f.name.as_str())
        });
        for (index, clause) in list.iter().enumerate() {
            let place = (path.to_owned(), clause.span.start, clause.span.end);
            let decision = decided.get(&place);
            let refuted = decision.and_then(|decision| decision.witness.as_ref());
            found.push(Clause {
                owner: owner.to_owned(),
                phase,
                index,
                path: path.to_owned(),
                line: clause.span.line,
                text: crate::format::expr(clause, 0),
                source: source
                    .get(clause.span.start..clause.span.end)
                    .unwrap_or_default()
                    .trim()
                    .to_owned(),
                // A quantifier is run, and no reasoning here shows it (#3076).
                proof: decision
                    .filter(|decision| decision.witness.is_none())
                    .filter(|_| !crate::ast::quantifiers::reads(program, clause))
                    .cloned(),
                violated: refuted.map(|witness| format!("refuted from the body: {witness}")),
                evaluated: Vec::new(),
                at: clause.span.start,
                unran: None,
                call: call.map(|f| f.name.clone()),
                vector_call: vector_call.map(|f| f.name.clone()),
                guard: false,
            });
        }
    };
    for declaration in &program.types {
        add(
            &format!("{}#invariant", declaration.stable_id),
            None,
            "invariant",
            declaration.invariants(),
        );
        if let TypeDeclarationKind::Class { methods, .. } = &declaration.kind {
            for method in methods {
                add(&method.stable_id, None, "requires", &method.requires);
                add(&method.stable_id, None, "ensures", &method.ensures);
            }
        }
    }
    for function in &program.functions {
        if crate::ast::quantifiers::is_minted(function) {
            continue;
        }
        let call = (function.type_parameters.is_empty() && !function.is_law()).then_some(function);
        add(&function.stable_id, call, "requires", &function.requires);
        if function.is_law() {
            let proposition = std::slice::from_ref(function.proposition());
            add(&function.stable_id, call, "ensures", proposition);
        } else {
            add(&function.stable_id, call, "ensures", &function.ensures);
        }
    }
    let mut written: BTreeMap<String, Vec<Expr>> = BTreeMap::new();
    for (owner, clause) in invariants::of(program) {
        written.entry(owner).or_default().push(clause);
    }
    for (owner, list) in &mut written {
        list.sort_by_key(|clause| clause.span.start);
        add(owner, None, invariants::PHASE, list);
    }
    for law in program
        .functions
        .iter()
        .filter(|function| function.is_law())
    {
        for clause in found.iter_mut() {
            let of_law = clause.owner == law.stable_id && clause.path == path;
            clause.guard |= of_law && clause.phase == "requires";
        }
    }
}

struct Tests {
    status: &'static str,
    named_cases: usize,
    skipped_cases: usize,
    diagnostic: Option<&'static str>,
}

/// The failing call written for a test, or nothing when a value has no
/// literal, such as a record or an infinite float.
fn reproduce(function: Option<&str>, values: &[&str]) -> String {
    let Some(function) = function else {
        return String::new();
    };
    let mut literals = Vec::new();
    for value in values {
        let Some(text) = literal(value) else {
            return String::new();
        };
        literals.push(text);
    }
    let literals = literals.join(", ");
    format!("; to reproduce, call `{function}({literals})`")
}

fn literal(value: &str) -> Option<String> {
    let special = value.starts_with('<')
        || value.starts_with("inf")
        || value.starts_with("-inf")
        || value.starts_with("NaN")
        || value.starts_with('"') && value.contains("\\u");
    if special {
        return None;
    }
    // A float literal with an exponent needs a point: `1.0e300`.
    let digits = value.strip_prefix('-').unwrap_or(value);
    let whole = digits.len()
        - digits
            .trim_start_matches(|c: char| c.is_ascii_digit())
            .len();
    Some(if whole != 0 && digits[whole..].starts_with('e') {
        let at = value.len() - digits.len() + whole;
        format!("{}.0{}", &value[..at], &value[at..])
    } else {
        value.to_owned()
    })
}

// A property report carries lists as JSON, not as SEMAPRAX expressions.
// Keep that evidence untouched and construct a separate source projection.
fn vector_example(function: &str, row: &Value, values: &[&str]) -> Option<String> {
    use crate::format::{canonical_int, canonical_string};
    use std::fmt::Write;
    let params = row["signature"]["params"].as_array()?;
    let args = row["counterexample"]["arguments"].as_array()?;
    if params.len() != values.len() || row["name"].as_str()? != function {
        return None;
    }
    let mut bindings = String::new();
    let mut arguments = Vec::new();
    for (index, (param, value)) in params.iter().zip(values).enumerate() {
        if param["name"].as_str()? != args.get(index)?["name"].as_str()? {
            return None;
        }
        let ty = param["type"].as_str()?;
        let items: Vec<_> = match ty {
            "Vec<i64>" | "borrow Vec<i64>" => serde_json::from_str::<Vec<i64>>(value)
                .ok()?
                .into_iter()
                .map(canonical_int)
                .collect(),
            "borrow Vec<string>" => serde_json::from_str::<Vec<String>>(value)
                .ok()?
                .iter()
                .map(|s| canonical_string(s))
                .collect(),
            "string" => {
                arguments.push(canonical_string(
                    &serde_json::from_str::<String>(value).ok()?,
                ));
                continue;
            }
            "i64" | "i32" | "u8" | "usize" | "bool" | "char" | "f32" | "f64" => {
                arguments.push(literal(value)?);
                continue;
            }
            _ => return None,
        };
        let mut name = format!("sample{index}");
        if name == function {
            name.push('_');
        }
        let owner = ty.strip_prefix("borrow ").unwrap_or(ty);
        write!(bindings, "let {name}: {owner} = [{}]; ", items.join(", ")).ok()?;
        arguments.push(name);
    }
    if bindings.is_empty() {
        return None;
    }
    let arguments = arguments.join(", ");
    Some(format!(
        "; to reproduce, call `{{ {bindings}{function}({arguments}) }}`"
    ))
}

/// A sampled value as a report shows it. The sample report carries a float as
/// the hex digits of its bits.
fn sampled_value(ty: &str, value: &str) -> String {
    let float = match ty {
        "f32" => u32::from_str_radix(value, 16)
            .ok()
            .map(|bits| format!("{:?}f32", f32::from_bits(bits))),
        "f64" => u64::from_str_radix(value, 16)
            .ok()
            .map(|bits| format!("{:?}", f64::from_bits(bits))),
        _ => None,
    };
    float.unwrap_or_else(|| value.to_owned())
}

fn violated(clauses: &mut [Clause], failure: &ProjectContractFailure) {
    let is_clause = |clause: &Clause| clause.source == failure.clause;
    if invariants::violated(clauses, &failure.function_id, "in the tests", is_clause) {
        return;
    }
    let arguments = failure
        .arguments
        .iter()
        .map(|argument| format!("{} = {}", argument.name, argument.value))
        .collect::<Vec<_>>()
        .join(", ");
    let values: Vec<_> = failure.arguments.iter().map(|a| a.value.as_str()).collect();
    let owned = |clause: &Clause| {
        clause.owner == failure.function_id
            && (clause.phase == failure.phase
                || clause.phase == "invariant" && failure.phase == "requires")
    };
    // An unreadable clause text is reported by identity: mark them all.
    let exact = clauses
        .iter()
        .any(|clause| owned(clause) && clause.source == failure.clause);
    for clause in clauses.iter_mut().filter(|clause| owned(clause)) {
        if !exact || clause.source == failure.clause {
            let call = reproduce(clause.call.as_deref(), &values);
            clause.violated = Some(format!("violated in the tests with {arguments}{call}"));
        }
    }
}

/// Run the tests, and let them speak for a clause only when all passed.
fn run_tests(revision: &ProjectRevision, clauses: &mut [Clause]) -> Tests {
    let options = ProjectExecutionOptions::default();
    let (execution, observed) = observation::observe(false, || revision.execute_test(&options));
    let execution = match execution {
        Ok(execution) => execution,
        Err(errors) => {
            return Tests {
                status: "skipped",
                named_cases: 0,
                skipped_cases: 0,
                diagnostic: errors.first().map(|error| error.code),
            }
        }
    };
    let failures = execution.failure().into_iter().chain(
        execution
            .cases()
            .iter()
            .filter_map(ProjectTestCase::failure),
    );
    for failure in failures {
        violated(clauses, failure);
    }
    let passed = matches!(execution.outcome(), ProjectExecutionOutcome::Returned(0))
        && execution.cases().iter().all(ProjectTestCase::passed);
    if passed {
        for clause in clauses.iter_mut() {
            if observed.functions.contains_key(&clause.owner) {
                clause.evaluated.push("held in passing tests".to_owned());
            }
        }
    }
    Tests {
        status: if passed { "passed" } else { "failed" },
        named_cases: execution.cases().len(),
        skipped_cases: execution.skipped_cases().len(),
        diagnostic: None,
    }
}

/// Property sampling of one source. A function it cannot evaluate, such as one
/// calling another module, stays with what the tests showed. Returns the
/// number of functions sampled.
fn sample_source(source: &str, path: &str, clauses: &mut [Clause]) -> usize {
    let report = crate::properties::sample_checked_source(source, std::path::Path::new(path));
    judge_samples(report.ok(), path, clauses)
}

/// Record what the property report of the source at `path` says of its clauses.
fn judge_samples(report: Option<String>, path: &str, clauses: &mut [Clause]) -> usize {
    let report = report.and_then(|report| serde_json::from_str::<Value>(&report).ok());
    let Some(report) = report else {
        for clause in clauses.iter_mut().filter(|clause| clause.path == path) {
            clause.unran = Some("its source cannot be sampled".to_owned());
        }
        return 0;
    };
    let mut rows = BTreeMap::new();
    let mut sampled = 0;
    for row in report["functions"].as_array().into_iter().flatten() {
        if row["outcome"] == "analyzed" {
            sampled += 1;
            rows.insert(row["stable_id"].as_str().unwrap_or_default(), row);
        }
    }
    for clause in clauses.iter_mut() {
        let Some(row) = rows.get(clause.owner.as_str()) else {
            continue;
        };
        if clause.phase == invariants::PHASE {
            let count = |name: &str| row[name].as_u64().unwrap_or_default();
            let held = held_on(count("discharged_cases"), count("boundary_held"));
            invariants::sampled(clause, row, held);
            continue;
        }
        // Sampling only keeps inputs that meet `requires`.
        if clause.phase != "ensures" {
            let count = |name: &str| row[name].as_u64().unwrap_or_default();
            clause.chose(count("cases_attempted"), count("filtered_cases"));
            continue;
        }
        let counterexample = &row["counterexample"];
        if counterexample.is_null() {
            let count = |name: &str| row[name].as_u64().unwrap_or_default();
            let held = held_on(count("discharged_cases"), count("boundary_held"));
            clause.evaluated.extend(held);
        } else if counterexample["index"] == clause.index && clause.violated.is_none() {
            let types: BTreeMap<&str, &str> = row["signature"]["params"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|param| Some((param["name"].as_str()?, param["type"].as_str()?)))
                .collect();
            let (names, values): (Vec<_>, Vec<_>) = counterexample["arguments"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|argument| {
                    let name = argument["name"].as_str().unwrap_or_default();
                    let value = argument["value"].as_str().unwrap_or_default();
                    let ty = types.get(name).copied().unwrap_or_default();
                    (name, sampled_value(ty, value))
                })
                .unzip();
            let arguments = names
                .iter()
                .zip(&values)
                .map(|(name, value)| format!("{name} = {value}"))
                .collect::<Vec<_>>()
                .join(", ");
            let values: Vec<_> = values.iter().map(String::as_str).collect();
            let call = match &clause.vector_call {
                Some(name) => vector_example(name, row, &values).unwrap_or_default(),
                None => reproduce(clause.call.as_deref(), &values),
            };
            clause.violated = Some(format!("property sample with {arguments}{call}"));
        }
    }
    sampled
}

fn sample(revision: &ProjectRevision, clauses: &mut [Clause]) -> Result<usize, Vec<Diagnostic>> {
    let mut sampled = 0;
    for source in revision.sources() {
        if source.source_graph_schema() == "semaprax.native-law.v1" {
            continue;
        }
        sampled += sample_source(source.source(), source.path(), clauses);
    }
    // A law may call another module, which the sample of one source leaves out.
    sampled_laws(revision.sample_laws()?, clauses);
    Ok(sampled)
}

/// What the inputs that held say: the seeded ones, and those at the constants
/// that a law compares with (#3072).
fn held_on(sampled: u64, at_constants: u64) -> Option<String> {
    match (sampled, at_constants) {
        (0, 0) => None,
        (sampled, 0) => Some(format!("held on {sampled} sampled inputs")),
        (sampled, near) => Some(format!(
            "held on {sampled} sampled inputs and {near} inputs at its constants"
        )),
    }
}

fn sampled_laws(laws: Vec<LawSample>, clauses: &mut [Clause]) {
    for law in laws {
        let (sampled, filtered) = law.guarded();
        for clause in clauses.iter_mut() {
            if clause.owner == law.stable_id() && clause.phase == "requires" {
                clause.chose(sampled, filtered);
            }
        }
        let open = clauses.iter_mut().find(|clause| {
            clause.owner == law.stable_id()
                && clause.phase == "ensures"
                && clause.status() == "not_checked"
        });
        let Some(clause) = open else {
            continue;
        };
        match law.failure() {
            None => clause
                .evaluated
                .extend(held_on(law.held(), law.held_at_constants())),
            Some(failure) if law.has_counterexample() => clause.violated = Some(failure),
            Some(_) => {}
        }
    }
}

impl ProjectRevision {
    /// Combine the checked revision, its contracts, property samples, tests
    /// and the caller's lock verification into one verdict.
    pub fn contract_verdict(
        &self,
        lock: ProjectLockStatus,
        decided: &ProjectDecidedClauses,
        unjudged: &BTreeSet<String>,
    ) -> Result<ProjectContractVerdict, Vec<Diagnostic>> {
        self.check()?;
        let mut clauses = clauses(self, decided)?;
        for clause in &mut clauses {
            if unjudged.contains(&clause.path) {
                clause.unran = Some(
                    "no test or sample evaluated this dependency; \
                     --include-dependencies judges its clauses"
                        .to_owned(),
                );
            }
        }
        let tests = run_tests(self, &mut clauses);
        let sampled = sample(self, &mut clauses)?;
        let verdict = render(
            &clauses,
            &tests,
            sampled,
            Some(lock),
            ("project_revision", self.project_revision()),
        );
        let sources: Vec<_> = self
            .sources()
            .iter()
            .map(|source| (source.path(), source.source()))
            .collect();
        Ok(sites::add(verdict, decided, &sources))
    }
}

/// What a verdict speaks about.
const VERDICT_SCOPE: &str = "the clauses of this source, as `run` evaluates them; a \
     sampled clause holds only for the inputs that were tried";
/// What a verdict assumes and does not show.
const VERDICT_PREMISES: &str = "the checker itself, and arithmetic that stops instead of \
     wrapping; nothing about the host, foreign functions, other compiled targets or their ABI";

/// The report over judged clauses. A single source has no lock.
fn render(
    clauses: &[Clause],
    tests: &Tests,
    sampled: usize,
    lock: Option<ProjectLockStatus>,
    subject: (&str, &str),
) -> ProjectContractVerdict {
    let count = |status: &str| clauses.iter().filter(|c| c.status() == status).count();
    let (proved, run_time, not_checked, counterexamples) = (
        count("proved_statically"),
        count("run_time"),
        count("not_checked"),
        count("counterexample"),
    );
    let verdict = if counterexamples != 0 {
        "counterexample"
    } else if tests.status == "failed" || lock == Some(ProjectLockStatus::Mismatch) {
        "failed"
    } else if lock == Some(ProjectLockStatus::Missing)
        || tests.status == "skipped"
        || tests.skipped_cases != 0
        || not_checked != 0
    {
        "incomplete"
    } else if clauses.is_empty() {
        "no_contracts"
    } else if proved == clauses.len() {
        "proved"
    } else {
        "not_proved"
    };
    let statically = if proved == 0 {
        "no contract clause is proved statically"
    } else {
        "contract clauses as counted below"
    };
    let mut text = format!(
            "contract verdict: {verdict}\n\
             checked statically: types, effects and ownership; {statically}\n\
             scope: {VERDICT_SCOPE}\n\
             premises: {VERDICT_PREMISES}\n\
             semaprax.lock: {}\n\
             tests: {} ({} named cases, {} skipped){}\n\
             properties: {sampled} functions sampled\n\
             clauses: {proved} proved statically, {run_time} sampled, not proved, {not_checked} not checked, {counterexamples} with a counterexample\n",
            lock.map_or("not applicable to a single file", ProjectLockStatus::text),
            tests.status,
            tests.named_cases,
            tests.skipped_cases,
            tests
                .diagnostic
                .map_or_else(String::new, |code| format!(" {code}")),
        );
    let rows: Vec<Value> = clauses
        .iter()
        .map(|clause| {
            let status = clause.status();
            text.push_str(&format!(
                "{} {} {}[{}] {}:{} `{}`: {}\n",
                // A run-time guard and samples are not a proof.
                match status {
                    "run_time" => "sampled, not proved:".to_owned(),
                    "proved_statically" => "proved statically:".to_owned(),
                    _ => status.replace('_', " "),
                },
                terminal_field(&clause.owner),
                clause.phase,
                clause.index,
                terminal_field(&clause.path),
                clause.line,
                terminal_field(&clause.text),
                terminal_field(&clause.evidence()),
            ));
            json!({
                "function": clause.owner, "phase": clause.phase, "index": clause.index,
                "path": clause.path, "line": clause.line, "text": clause.text,
                "status": status, "evidence": clause.evidence(),
                "reasoning": clause.proof.as_ref().filter(|_| status != "counterexample")
                    .map(|proof| proof.reasoning),
                "rests_on": clause.proof.as_ref().filter(|_| status != "counterexample")
                    .filter(|proof| !proof.rests_on.is_empty())
                    .map(|proof| &proof.rests_on),
                "derivation": clause.proof.as_ref().filter(|_| status != "counterexample")
                    .filter(|proof| !proof.derivation.is_empty())
                    .map(|proof| {
                        let ranges = proof.derivation.iter().map(|(name, low, high)| {
                            (name.clone(), json!([low.to_string(), high.to_string()]))
                        });
                        Value::Object(ranges.collect())
                    }),
            })
        })
        .collect();
    let json = json!({
        "schema": PROJECT_CONTRACT_VERDICT_SCHEMA,
        (subject.0): subject.1,
        "verdict": verdict,
        "scope": VERDICT_SCOPE,
        "premises": VERDICT_PREMISES,
        "statically_checked": ["types", "effects", "ownership"],
        "lock": match lock {
            Some(ProjectLockStatus::Verified) => "verified",
            Some(ProjectLockStatus::Missing) => "skipped",
            Some(ProjectLockStatus::Mismatch) => "mismatch",
            None => "not_applicable",
        },
        "tests": {
            "status": tests.status, "named_cases": tests.named_cases,
            "skipped_cases": tests.skipped_cases, "diagnostic": tests.diagnostic,
        },
        "properties": {"sampled_functions": sampled},
        "counts": {
            "proved_statically": proved, "run_time": run_time,
            "not_checked": not_checked, "counterexample": counterexamples,
        },
        "clauses": rows,
    })
    .to_string();
    ProjectContractVerdict {
        passed: matches!(verdict, "proved" | "not_proved" | "no_contracts"),
        json,
        text,
    }
}
