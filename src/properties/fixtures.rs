//! Opt-in property cases for one function with filesystem effects.
//!
//! Each attempt pairs one generated input with a fresh copy of an explicit,
//! finite script of file answers and runs in the checked interpreter. The
//! script is the only provider: no attempt reaches the host's files, and the
//! request grants nothing beyond the effects that the function declares.

mod provider;

use super::{
    carrier, data, format, graph, input_value, parameter_stream_seed, source_digest, InputKind,
    Value as Input, MAX_TOTAL_STEPS,
};
use crate::ast::{Function, ParamMode, Program, Type};
use crate::diagnostic::Diagnostic;
use crate::hir;
use crate::hosted_interpreter::execute_filesystem_command;
use crate::interpreter::property_case::{CaseOutcome, Cases};
use crate::interpreter::{evaluation_stack_bytes, measures, CommandEvaluationOutcome};
use provider::{Script, ScriptedFiles};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::Path;

const REQUEST_SCHEMA: &str = "semaprax.property-fixtures.v1";
const REPORT_SCHEMA: &str = "semaprax.property-fixtures-report.v1";
const MAX_REQUEST_BYTES: usize = 64 * 1024;
const MAX_REPORT_BYTES: usize = 1024 * 1024;
const MAX_CASES: usize = 64;
/// Attempts that one reduction may make.
const MAX_PROBES: usize = 256;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    op: String,
    path: String,
    bytes: Vec<u8>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Request {
    schema: String,
    function: String,
    seed: u64,
    cases: usize,
    max_steps: usize,
    script: Vec<Entry>,
}

impl Request {
    fn parse(text: &str) -> Result<Self, String> {
        if text.len() > MAX_REQUEST_BYTES {
            return Err(format!(
                "property fixture request exceeds {MAX_REQUEST_BYTES} bytes"
            ));
        }
        let invalid =
            |error: serde_json::Error| format!("invalid property fixture request: {error}");
        // The typed form refuses unknown and repeated members. It would also
        // take an array for an object, so the untyped form is checked as well.
        let request: Self = serde_json::from_str(text).map_err(invalid)?;
        let raw: Value = serde_json::from_str(text).map_err(invalid)?;
        let objects = raw.is_object()
            && raw["script"]
                .as_array()
                .is_some_and(|entries| entries.iter().all(Value::is_object));
        if !objects {
            return Err(
                "invalid property fixture request: expected objects, not arrays".to_owned(),
            );
        }
        if request.schema != REQUEST_SCHEMA {
            return Err(format!(
                "property fixture request schema must be `{REQUEST_SCHEMA}`"
            ));
        }
        if !(1..=MAX_CASES).contains(&request.cases) {
            return Err(format!("`cases` must be between 1 and {MAX_CASES}"));
        }
        if !(1..=MAX_TOTAL_STEPS).contains(&request.max_steps) {
            return Err(format!(
                "`max_steps` must be between 1 and {MAX_TOTAL_STEPS}"
            ));
        }
        Ok(request)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Class {
    Passed,
    Filtered,
    Failed,
    /// The attempt ran out of steps or call depth, which decides nothing.
    Exhausted,
}

/// What one execution of one input showed.
#[derive(Debug, PartialEq)]
struct Attempt {
    class: Class,
    kind: &'static str,
    result: Option<bool>,
    status: Option<(String, u32)>,
    steps: usize,
    effects: Value,
}

impl Attempt {
    fn same_failure(&self, other: &Self) -> bool {
        self.class == Class::Failed
            && other.class == Class::Failed
            && self.kind == other.kind
            && self.status == other.status
    }

    fn json(&self) -> Value {
        json!({
            "outcome": match self.class {
                Class::Passed => "passed",
                Class::Filtered => "filtered",
                Class::Failed => "failed",
                Class::Exhausted => "exhausted",
            },
            "kind": self.kind,
            "result": self.result,
            "status": self.status.as_ref().map(|(domain, code)| json!({"domain":domain,"code":code})),
            "steps": self.steps,
            "effects": self.effects,
        })
    }
}

/// Why a well-formed request has no attempts: a closed reason and its detail.
struct Unsupported {
    reason: &'static str,
    detail: String,
}

fn unsupported(reason: &'static str, detail: impl Into<String>) -> Unsupported {
    Unsupported {
        reason,
        detail: detail.into(),
    }
}

fn described(diagnostics: &[Diagnostic]) -> String {
    diagnostics
        .iter()
        .map(|item| format!("{}: {}", item.code, item.message))
        .collect::<Vec<_>>()
        .join("; ")
}

/// The input kind of a function in this profile.
fn admit(program: &Program, function: &Function) -> Result<InputKind, Unsupported> {
    if !function.type_parameters.is_empty() {
        return Err(unsupported(
            "generic_function",
            "the function has type parameters",
        ));
    }
    if function.yields.is_some() {
        return Err(unsupported("unsupported_effect", "the function yields"));
    }
    if function.effects.is_empty() {
        return Err(unsupported(
            "no_declared_effects",
            "use the ordinary property command for a function without effects",
        ));
    }
    if let Some(effect) = function
        .effects
        .iter()
        .find(|effect| !crate::filesystem_ops::FILESYSTEM_EFFECTS.contains(&effect.as_str()))
    {
        return Err(unsupported("unsupported_effect", effect.as_str()));
    }
    let [param] = function.params.as_slice() else {
        return Err(unsupported(
            "unsupported_parameter_count",
            "expected exactly one parameter",
        ));
    };
    if param.mode != ParamMode::Value {
        return Err(unsupported("unsupported_parameter_mode", param.mode.text()));
    }
    let kind = match &param.ty {
        Type::I64 => InputKind::Int,
        Type::Bool => InputKind::Bool,
        _ => {
            return Err(unsupported(
                "unsupported_parameter_type",
                "expected i64 or bool",
            ))
        }
    };
    if !matches!(function.return_type, Type::Bool) {
        return Err(unsupported("unsupported_result_type", "expected bool"));
    }
    // The hosted evaluator does not compare measures, so a pass would hide one.
    if !measures::sites(program).is_empty() {
        return Err(unsupported(
            "decreases_clause",
            "this profile does not check `decreases`",
        ));
    }
    Ok(kind)
}

struct Runner<'a> {
    source: &'a str,
    path: &'a Path,
    function: &'a Function,
    /// The name of the generated calling function; absent from the source.
    helper: String,
    /// The function's own `requires` clauses, when it has any.
    domain: Option<Cases>,
    script: &'a Script,
    max_steps: usize,
}

impl<'a> Runner<'a> {
    fn new(
        source: &'a str,
        path: &'a Path,
        function: &'a Function,
        script: &'a Script,
        max_steps: usize,
    ) -> Result<Self, Unsupported> {
        let digest = crate::digest_hex::sha256_hex(source.as_bytes());
        let helper = format!("property_fixture_{}", &digest[..16]);
        if source.contains(&helper) {
            return Err(unsupported("property_helper_defined", helper));
        }
        let mut runner = Self {
            source,
            path,
            function,
            helper,
            domain: None,
            script,
            max_steps,
        };
        runner.domain = runner.domain()?;
        // One step admits the whole closure, or refuses it, before any case.
        let first = match function.params[0].ty {
            Type::Bool => Input::Bool(false),
            _ => Input::Int(0),
        };
        runner.evaluate(&first, 1)?;
        Ok(runner)
    }

    fn helper_id(&self) -> String {
        format!("property.{}", self.helper)
    }

    /// A pure function that only has the parameter and the `requires` clauses.
    /// It tells an input outside the domain from a callee's false `requires`.
    fn domain(&self) -> Result<Option<Cases>, Unsupported> {
        if self.function.requires.is_empty() {
            return Ok(None);
        }
        let param = &self.function.params[0];
        let ty = match param.ty {
            Type::Bool => "bool",
            _ => "i64",
        };
        let requires: String = self
            .function
            .requires
            .iter()
            .map(|clause| format!("    requires {}\n", format::expr(clause, 0)))
            .collect();
        let id = self.helper_id();
        let text = format!(
            "{}\n@id(\"{id}\")\nfn {}({}: {ty}) -> bool\n{requires}{{\n    true\n}}\n",
            self.source, self.helper, param.name
        );
        let program = crate::check(&text, self.path)
            .map_err(|errors| unsupported("unsupported_precondition", described(&errors)))?;
        Cases::new(&program)
            .filter(|cases| cases.admits(&id))
            .map(Some)
            .ok_or_else(|| {
                unsupported(
                    "unsupported_precondition",
                    "the interpreter does not admit the `requires` clauses",
                )
            })
    }

    /// The steps of the `requires` clauses for an input in the domain, or the
    /// attempt that they decide.
    fn precondition(&self, input: &Input) -> Result<Result<usize, Attempt>, Unsupported> {
        let Some(cases) = &self.domain else {
            return Ok(Ok(0));
        };
        let argument = data::argument(input)
            .ok_or_else(|| unsupported("unsupported_parameter_type", "no argument form"))?;
        let arguments = [(self.function.params[0].name.clone(), argument)];
        let (steps, outcome) = cases.run(&self.helper_id(), &arguments, self.max_steps);
        let mut status = None;
        let (class, kind) = match outcome {
            CaseOutcome::Returned if steps < self.max_steps => return Ok(Ok(steps)),
            CaseOutcome::Returned => (Class::Exhausted, "step_budget_exhausted"),
            CaseOutcome::Filtered => (Class::Filtered, "filtered"),
            CaseOutcome::Limit => (Class::Exhausted, "step_budget_exhausted"),
            CaseOutcome::DepthExceeded => (Class::Exhausted, "call_depth_exceeded"),
            CaseOutcome::Status(found) => {
                status = Some((found.domain_id().to_owned(), found.code()));
                (Class::Failed, "precondition_failure")
            }
            CaseOutcome::CalleeRequires(_)
            | CaseOutcome::CalleeEnsures { .. }
            | CaseOutcome::Failed { .. }
            | CaseOutcome::Measure(_) => (Class::Failed, "precondition_failure"),
            CaseOutcome::Refused => {
                return Err(unsupported(
                    "unsupported_precondition",
                    "the interpreter refused the `requires` clauses",
                ))
            }
        };
        Ok(Err(Attempt {
            class,
            kind,
            result: None,
            status,
            steps,
            effects: ScriptedFiles::new(self.script).observed(),
        }))
    }

    /// Run the whole case from fresh state. The domain check and body share the step limit.
    fn run(&self, input: &Input) -> Result<Attempt, Unsupported> {
        match self.precondition(input)? {
            Err(decided) => Ok(decided),
            Ok(steps) => {
                let mut attempt = self.evaluate(input, self.max_steps - steps)?;
                attempt.steps += steps;
                Ok(attempt)
            }
        }
    }

    /// Call the function with `input` as a literal and a fresh script.
    fn evaluate(&self, input: &Input, max_steps: usize) -> Result<Attempt, Unsupported> {
        let id = self.helper_id();
        let text = format!(
            "{}\n@id(\"{id}\")\nfn {}() -> bool\n    uses {{ {} }}\n{{\n    {}({})\n}}\n",
            self.source,
            self.helper,
            self.function.effects.join(", "),
            self.function.name,
            input.render(),
        );
        let refused =
            |errors: Vec<Diagnostic>| unsupported("unsupported_program", described(&errors));
        let program = crate::check(&text, self.path).map_err(refused)?;
        let resolved = hir::resolve(&program).map_err(refused)?;
        let mut files = ScriptedFiles::new(self.script);
        let evaluation = execute_filesystem_command(&resolved, &id, &mut files, max_steps)
            .map_err(|error| refused(vec![error]))?;
        let (mut result, mut status) = (None, None);
        let (mut class, mut kind) = match evaluation.outcome {
            CommandEvaluationOutcome::ReturnedBool(value) => {
                result = Some(value);
                if value {
                    (Class::Passed, "returned_true")
                } else {
                    (Class::Failed, "returned_false")
                }
            }
            CommandEvaluationOutcome::LanguageFailure(found) => {
                use crate::conformance::{
                    CONTRACT_ENSURES_FALSE_CODE, CONTRACT_REQUIRES_FALSE_CODE,
                    CONTRACT_STATUS_DOMAIN_V1,
                };
                let contract = found.domain_id() == CONTRACT_STATUS_DOMAIN_V1;
                let kind = match found.code() {
                    // The function's own clauses held before this call.
                    CONTRACT_REQUIRES_FALSE_CODE if contract => "callee_requires_false",
                    CONTRACT_ENSURES_FALSE_CODE if contract => "ensures_false",
                    _ => "runtime_failure",
                };
                status = Some((found.domain_id().to_owned(), found.code()));
                (Class::Failed, kind)
            }
            CommandEvaluationOutcome::FuelExhausted => (Class::Exhausted, "step_budget_exhausted"),
            CommandEvaluationOutcome::CallDepthExceeded => {
                (Class::Exhausted, "call_depth_exceeded")
            }
            CommandEvaluationOutcome::GuardError(detail) => {
                return Err(unsupported("evaluation_refused", detail))
            }
        };
        // A departure from the script decides the attempt, even when the
        // program handled the refusal and returned.
        if let Some(departure) = files.failure() {
            (class, kind) = (Class::Failed, departure);
        }
        Ok(Attempt {
            class,
            kind,
            result,
            status,
            steps: evaluation.steps_used,
            effects: files.observed(),
        })
    }

    fn arguments(&self, input: &Input) -> Value {
        let param = &self.function.params[0];
        let ty = match param.ty {
            Type::Bool => "bool",
            _ => "i64",
        };
        json!([{"name":param.name,"type":ty,"value":input.render()}])
    }
}

/// Simpler inputs, simplest first. Each has a smaller magnitude, or is the
/// positive form of the same one, so repeated reduction ends.
fn simpler(input: &Input) -> Vec<Input> {
    match input {
        Input::Bool(true) => vec![Input::Bool(false)],
        Input::Int(value) => {
            let mut found = Vec::new();
            let mut delta = *value;
            while delta != 0 {
                found.push(Input::Int(value - delta));
                delta /= 2;
            }
            if *value < 0 {
                found.extend(value.checked_neg().map(Input::Int));
            }
            found
        }
        _ => Vec::new(),
    }
}

/// The steps that all cases and probes of one request share.
struct Budget {
    left: usize,
    per_attempt: usize,
}

impl Budget {
    /// Whether the next attempt can have its full allowance.
    fn allows(&self) -> bool {
        self.left >= self.per_attempt
    }

    fn charge(&mut self, attempt: &Attempt) {
        self.left = self.left.saturating_sub(attempt.steps.max(1));
    }
}

/// Reduce `input`, keeping a candidate only when its own execution fails in
/// the same way. The note says whether every simpler candidate was tried.
fn reduce(
    runner: &Runner<'_>,
    budget: &mut Budget,
    mut input: Input,
    mut failure: Attempt,
) -> Result<(Input, Attempt, usize, &'static str), Unsupported> {
    let mut probes = 0;
    'reduced: loop {
        for candidate in simpler(&input) {
            if probes == MAX_PROBES {
                return Ok((input, failure, probes, "probe_limit"));
            }
            if !budget.allows() {
                return Ok((input, failure, probes, "total_step_budget_exhausted"));
            }
            probes += 1;
            let attempt = runner.run(&candidate)?;
            budget.charge(&attempt);
            if attempt.same_failure(&failure) {
                (input, failure) = (candidate, attempt);
                continue 'reduced;
            }
        }
        return Ok((input, failure, probes, "local_minimum"));
    }
}

/// The members of the report that depend on executions.
fn sample(
    runner: &Runner<'_>,
    kind: InputKind,
    request: &Request,
    source: &str,
) -> Result<Value, Unsupported> {
    let stated = carrier::domain(runner.function, &runner.function.params[0].name);
    let mut stream = parameter_stream_seed(request.seed, 0, 0);
    let mut budget = Budget {
        left: MAX_TOTAL_STEPS,
        per_attempt: request.max_steps,
    };
    let mut rows = Vec::new();
    let (mut passed, mut filtered, mut exhausted) = (0, 0, 0);
    let mut stopped = false;
    let mut failure = Value::Null;
    for case in 0..request.cases {
        if !budget.allows() {
            stopped = true;
            break;
        }
        let mut input = input_value(kind, &mut stream, case);
        if let Some(bounds) = stated {
            input = carrier::place(input, bounds, case.checked_sub(kind.lattice_len()));
        }
        let attempt = runner.run(&input)?;
        budget.charge(&attempt);
        rows.push(json!({
            "case":case,"arguments":runner.arguments(&input),"observed":attempt.json()
        }));
        match attempt.class {
            Class::Passed => passed += 1,
            Class::Filtered => filtered += 1,
            Class::Exhausted => exhausted += 1,
            Class::Failed => {
                let (input, reduced, probes, reduction) =
                    reduce(runner, &mut budget, input, attempt)?;
                // Replay the reported input once more, from fresh state.
                if runner.run(&input)? != reduced {
                    return Err(unsupported(
                        "replay_mismatch",
                        "the reduced case did not repeat its observation",
                    ));
                }
                failure = json!({
                    "case": case,
                    "reduction": {"result":reduction,"probes":probes,"max_probes":MAX_PROBES},
                    "replay": {
                        "source":source_digest(source),
                        "function":request.function,
                        "seed":request.seed,
                        "max_steps":request.max_steps,
                        "arguments":runner.arguments(&input),
                        "script":request.script,
                        "observed":reduced.json(),
                    },
                });
                break;
            }
        }
    }
    let (status, reason) = if !failure.is_null() {
        ("failed", None)
    } else if stopped {
        ("incomplete", Some("total_step_budget_exhausted"))
    } else if exhausted > 0 {
        ("incomplete", Some("attempt_budget_exhausted"))
    } else if passed == 0 {
        ("incomplete", Some("all_filtered"))
    } else {
        ("passed", None)
    };
    Ok(json!({
        "status":status,
        "reason":reason,
        "detail":null,
        "summary":{
            "attempted":rows.len(),"passed":passed,"filtered":filtered,
            "failed":usize::from(!failure.is_null()),"exhausted":exhausted,
        },
        "attempts":rows,
        "failure":failure,
        "steps":MAX_TOTAL_STEPS - budget.left,
    }))
}

fn refused(unsupported: Unsupported) -> Value {
    json!({
        "status":"unsupported",
        "reason":unsupported.reason,
        "detail":unsupported.detail,
        "summary":{"attempted":0,"passed":0,"filtered":0,"failed":0,"exhausted":0},
        "attempts":[],
        "failure":null,
        "steps":0,
    })
}

fn report(source: &str, path: &Path, request_text: &str) -> Result<String, String> {
    let request = Request::parse(request_text)?;
    let script = Script::parse(&json!(request.script))?;
    let program = crate::check(source, path).map_err(|errors| described(&errors))?;
    let function = program
        .functions
        .iter()
        .find(|function| function.explicit_id && function.stable_id == request.function)
        .ok_or_else(|| {
            format!(
                "no function has the explicit identity `{}`",
                request.function
            )
        })?;
    let sampled = admit(&program, function).and_then(|kind| {
        let runner = Runner::new(source, path, function, &script, request.max_steps)?;
        sample(&runner, kind, &request, source)
    });
    let mut report = sampled.unwrap_or_else(refused);
    report["schema"] = json!(REPORT_SCHEMA);
    report["source"] = json!(source_digest(source));
    report["revision"] = json!(graph::revision(&program));
    report["request"] = json!(request);
    report["request_sha256"] = json!(format!(
        "sha256:{}",
        crate::digest_hex::sha256_hex(request_text.as_bytes())
    ));
    report["target"] = json!("interpreter");
    report["step_limit"] = json!(MAX_TOTAL_STEPS);
    report["nonclaims"] = json!([
        "sampling_is_not_proof",
        "scripted_answers_are_not_host_behavior",
        "no_native_or_wasm_execution"
    ]);
    let mut text = report.to_string();
    text.push('\n');
    if text.len() > MAX_REPORT_BYTES {
        return Err(format!(
            "property fixture report exceeds {MAX_REPORT_BYTES} bytes"
        ));
    }
    Ok(text)
}

/// Sample a single file through the same bounded source reader as ordinary properties.
pub fn sample_file(path: &Path, request: &str) -> Result<String, String> {
    let canonical =
        super::patch::canonical_source_path(path).map_err(|errors| described(&errors))?;
    let snapshot =
        super::patch::read_source_snapshot(&canonical).map_err(|errors| described(&errors))?;
    generate(snapshot.source(), path, request)
}

/// Run the property fixture `request` against `source` and return its whole
/// report, with a final newline. `path` only labels diagnostics; nothing is
/// read from it. A malformed request, a source that does not check and an
/// unknown function are errors. A function outside the profile is a report
/// with status `unsupported`.
pub fn generate(source: &str, path: &Path, request: &str) -> Result<String, String> {
    std::thread::scope(|scope| {
        std::thread::Builder::new()
            .name("semaprax-property-fixture".to_owned())
            .stack_size(evaluation_stack_bytes())
            .spawn_scoped(scope, || report(source, path, request))
            .map_err(|error| format!("cannot start the property fixture evaluator: {error}"))?
            .join()
            .map_err(|_| "the property fixture evaluator stopped unexpectedly".to_owned())?
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `run` skips the effect up to `limit`, else writes `A` to `out`, reads it
    /// back and compares the length with `length`.
    fn source(limit: i64, length: usize) -> String {
        format!(
            r#"module demo.fixture;
permit {{ fs.read, fs.write }}
@id("demo.touch")
fn touch() -> bool
    uses {{ fs.read, fs.write }}
{{
    let path = [111u8, 117u8, 116u8];
    let data = [65u8];
    let written = file_write_new(array_as_slice(path), 3usize, array_as_slice(data), 1usize);
    let bytes = file_read(array_as_slice(path), 3usize, 1usize);
    written == 1usize && byte_len(bytes_as_slice(bytes)) == {length}usize
}}
@id("demo.run")
fn run(n: i64) -> bool
    uses {{ fs.read, fs.write }}
{{
    if n <= {limit} {{ true }} else {{ touch() }}
}}
@id("demo.pure")
fn pure(n: i64) -> bool {{ n == n }}
@id("app.main")
fn main() -> i64 {{ 0 }}
"#
        )
    }

    fn request(function: &str, cases: usize, max_steps: usize, script: Value) -> String {
        json!({"schema":REQUEST_SCHEMA,"function":function,"seed":42,"cases":cases,
            "max_steps":max_steps,"script":script})
        .to_string()
    }

    fn write_read() -> Value {
        json!([{"op":"write","path":"out","bytes":[65]},{"op":"read","path":"out","bytes":[65]}])
    }

    fn run(source: &str, request: &str) -> Value {
        let text = generate(source, Path::new("demo.spx"), request).unwrap();
        assert!(text.ends_with('\n'));
        assert_eq!(
            text,
            generate(source, Path::new("demo.spx"), request).unwrap()
        );
        serde_json::from_str(&text).unwrap()
    }

    #[test]
    fn inputs_that_skip_and_take_the_effect_pass_from_fresh_state() {
        let report = run(
            &source(0, 1),
            &request("demo.run", 11, 20_000, write_read()),
        );
        assert_eq!(report["status"], "passed", "{report}");
        assert_eq!(report["summary"]["passed"], 11);
        let effects = |case: usize| &report["attempts"][case]["observed"]["effects"];
        assert_ne!(effects(0), effects(1));
        assert_eq!(effects(1), effects(3));
    }

    #[test]
    fn a_false_result_is_reduced_and_replayed() {
        let report = run(
            &source(4, 2),
            &request("demo.run", 11, 20_000, write_read()),
        );
        assert_eq!(report["status"], "failed", "{report}");
        assert_eq!(report["failure"]["reduction"]["result"], "local_minimum");
        let replay = &report["failure"]["replay"];
        assert_eq!(replay["arguments"][0]["value"], "5");
        assert_eq!(replay["observed"]["kind"], "returned_false");
        assert_eq!(replay["script"], write_read());
        assert_eq!(replay["source"], report["source"]);
    }

    #[test]
    fn departures_from_the_script_are_distinct_failures() {
        let other = json!([{"op":"write","path":"other","bytes":[65]}]);
        let short = json!([{"op":"write","path":"out","bytes":[65]}]);
        for (script, kind) in [(other, "unexpected_operation"), (short, "script_exhausted")] {
            let report = run(&source(0, 1), &request("demo.run", 8, 20_000, script));
            assert_eq!(report["status"], "failed", "{report}");
            assert_eq!(report["failure"]["replay"]["observed"]["kind"], kind);
        }
    }

    #[test]
    fn exhausted_and_unsupported_requests_do_not_pass() {
        let report = run(&source(0, 1), &request("demo.run", 2, 1, write_read()));
        assert_eq!(report["status"], "incomplete", "{report}");
        assert_eq!(report["reason"], "attempt_budget_exhausted");
        assert_eq!(report["summary"]["exhausted"], 2);
        let report = run(&source(0, 1), &request("demo.pure", 2, 100, write_read()));
        assert_eq!(report["status"], "unsupported");
        assert_eq!(report["reason"], "no_declared_effects");
    }

    #[test]
    fn preconditions_filter_cases() {
        let source = source(0, 1).replace(
            "fn run(n: i64) -> bool\n    uses { fs.read, fs.write }\n",
            "fn run(n: i64) -> bool\n    uses { fs.read, fs.write }\n    requires n > 0\n",
        );
        let report = run(&source, &request("demo.run", 2, 20_000, write_read()));
        assert_eq!(report["status"], "passed", "{report}");
        assert_eq!(report["summary"]["filtered"], 1);
        assert_eq!(report["summary"]["passed"], 1);
    }

    #[test]
    fn requests_are_strict() {
        let valid = request("demo.run", 2, 100, write_read());
        let entry = r#"{"bytes":[65],"op":"write","path":"out"}"#;
        assert!(valid.contains(entry));
        for invalid in [
            valid.replace("\"seed\":42", "\"seed\":42,\"seed\":43"),
            valid.replace("\"seed\":42", "\"seed\":42,\"extra\":1"),
            valid.replace("\"cases\":2", "\"cases\":65"),
            valid.replace("\"max_steps\":100", "\"max_steps\":0"),
            valid.replace(REQUEST_SCHEMA, "semaprax.property-fixtures.v2"),
            valid.replace(entry, r#"["write","out",[65]]"#),
            valid.replace(
                entry,
                r#"{"op":"write","op":"read","path":"out","bytes":[65]}"#,
            ),
            request("demo.absent", 2, 100, write_read()),
        ] {
            let refused = generate(&source(0, 1), Path::new("demo.spx"), &invalid);
            assert!(refused.is_err(), "{invalid}");
        }
    }

    #[test]
    fn simpler_inputs_always_make_progress() {
        for value in [i64::MIN, i64::MAX, -1, 1, 7] {
            for candidate in simpler(&Input::Int(value)) {
                let Input::Int(found) = candidate else {
                    panic!("an i64 reduces to an i64");
                };
                assert!(
                    found.unsigned_abs() < value.unsigned_abs() || (value < 0 && found == -value)
                );
            }
        }
        assert!(simpler(&Input::Int(0)).is_empty());
        assert!(simpler(&Input::Bool(false)).is_empty());
    }
}
