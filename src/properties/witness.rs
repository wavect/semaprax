//! Replay and reduce a single checked postcondition failure. No target execution.
use super::*;
use crate::declared_inputs::CaseBudget;
mod guided;
mod targeted;
use serde_json::{json, Value as Json};
pub use targeted::{reduce_targeted, TargetedMode, TargetedOptions, WitnessRange};

pub const MAX_PROBES: usize = 4096;
const MAX_INPUTS: usize = 64;

pub(super) enum Case {
    Passed,
    Filtered,
    Failed(usize, Value),
    Runtime(RuntimeReason),
    Unsupported(&'static str),
    Exhausted,
}

impl<'a> Analyzer<'a> {
    pub(super) fn finish_callee(
        &mut self,
        callee: &'a Function,
        frame: &mut Environment,
        depth: usize,
    ) -> Outcome {
        let result = self.evaluate(&callee.body, frame, depth);
        // The helper's postcondition is part of the sampled clause, even
        // when ordinary nested postconditions are outside this profile.
        let quantified = crate::ast::quantifiers::is_check(callee);
        if !self.strict_nested && !quantified {
            return result;
        }
        let Outcome::Value(value) = result else {
            return result;
        };
        frame.push(("result".to_owned(), value.clone()));
        for (index, clause) in callee.ensures.iter().enumerate() {
            match self.evaluate(clause, frame, depth) {
                Outcome::Value(Value::Bool(true)) => {}
                Outcome::Value(Value::Bool(false)) => {
                    if quantified {
                        return Outcome::Runtime(data::refused_by(&callee.stable_id));
                    }
                    if self.nested_failure.is_none() {
                        self.nested_failure = Some((callee.stable_id.clone(), index));
                    }
                    return Outcome::Runtime(RuntimeReason::CalleeEnsuresViolated);
                }
                Outcome::Value(_) => return Outcome::Unsupported(REASON_ILL_TYPED_EXPRESSION),
                other => return other,
            }
        }
        Outcome::Value(value)
    }

    fn scalar(&mut self, expr: &Expr, env: &mut Environment) -> Result<Value, Case> {
        match self.evaluate(expr, env, 0) {
            Outcome::Value(v) => Ok(v),
            Outcome::Runtime(r) => Err(Case::Runtime(r)),
            Outcome::Unsupported(reason) => Err(Case::Unsupported(reason)),
            Outcome::Exhausted => Err(Case::Exhausted),
        }
    }

    pub(super) fn checked_result(
        &mut self,
        f: &Function,
        mut env: Environment,
    ) -> Result<Value, Case> {
        for clause in &f.requires {
            match self.scalar(clause, &mut env) {
                Ok(Value::Bool(true)) => {}
                Ok(Value::Bool(false)) => return Err(Case::Filtered),
                Ok(_) => return Err(Case::Unsupported(REASON_ILL_TYPED_EXPRESSION)),
                Err(Case::Runtime(RuntimeReason::QuantifiedRequires(owner)))
                    if owner == f.stable_id =>
                {
                    return Err(Case::Filtered)
                }
                Err(case) => return Err(case),
            }
        }
        let result = self.scalar(&f.body, &mut env)?;
        self.postconditions(f, env, result)
    }

    // Substitutions and actual results must use the same checked evaluator,
    // short-circuit order, nested contract policy and step accounting.
    fn postconditions(
        &mut self,
        f: &Function,
        mut env: Environment,
        result: Value,
    ) -> Result<Value, Case> {
        env.push(("result".to_owned(), result.clone()));
        for (index, clause) in f.ensures.iter().enumerate() {
            match self.scalar(clause, &mut env)? {
                Value::Bool(true) => {}
                Value::Bool(false) => return Err(Case::Failed(index, result)),
                _ => return Err(Case::Unsupported(REASON_ILL_TYPED_EXPRESSION)),
            }
        }
        Ok(result)
    }
}

fn tuple(env: &Environment, result: &Value) -> Json {
    let arguments = env
        .iter()
        .map(|(name, v)| json!({"name":name,"value":v.render()}))
        .collect::<Vec<_>>();
    json!({"arguments":arguments,"result":result.render()})
}

// Subtract powers of two from the magnitude without negating the signed
// minimum. Signed values approach zero from their original side.
pub(super) fn smaller(value: &Value, shift: u32) -> Option<Value> {
    let amount = 1_i128 << shift;
    let reduce = |n: i128| {
        let magnitude = n.abs();
        (amount <= magnitude).then(|| (magnitude - amount) * n.signum())
    };
    Some(match value {
        Value::Int(n) => Value::Int(reduce(i128::from(*n))? as i64),
        Value::Int32(n) => Value::Int32(reduce(i128::from(*n))? as i32),
        Value::Uint8(n) => Value::Uint8(reduce(i128::from(*n))? as u8),
        Value::Usize(n) => Value::Usize(reduce(i128::from(*n))? as u64),
        Value::Bool(true) if shift == 0 => Value::Bool(false),
        _ => return None,
    })
}

pub(super) struct Failure {
    original: Json,
    pub(super) arguments: Environment,
    pub(super) result: Value,
    pub(super) ordinal: usize,
    pub(super) probes: usize,
    pub(super) accepted: usize,
}

impl Failure {
    pub(super) fn new(arguments: Environment, result: Value, ordinal: usize) -> Self {
        Self {
            original: tuple(&arguments, &result),
            arguments,
            result,
            ordinal,
            probes: 0,
            accepted: 0,
        }
    }

    pub(super) fn reduce(
        &mut self,
        a: &mut Analyzer<'_>,
        f: &Function,
        cap: usize,
    ) -> &'static str {
        self.settle(a, f, cap, Self::reduce_scalars)
    }

    fn reduce_scalars(&mut self, a: &mut Analyzer<'_>, f: &Function, cap: usize) -> &'static str {
        for position in 0..self.arguments.len() {
            if let Value::Optional(sample) = &self.arguments[position].1 {
                let components = sample.components();
                for index in 0..components {
                    let candidate = match &self.arguments[position].1 {
                        Value::Optional(value) => value.without(index),
                        _ => None,
                    };
                    if let Some(next) = candidate {
                        if let Err(stop) = self.probe(a, f, cap, position, next) {
                            return stop;
                        }
                    }
                    for bit in (0..64).rev() {
                        let candidate = match &self.arguments[position].1 {
                            Value::Optional(value) => value.smaller(index, bit),
                            _ => None,
                        };
                        if let Some(next) = candidate {
                            if let Err(stop) = self.probe(a, f, cap, position, next) {
                                return stop;
                            }
                        }
                    }
                }
                continue;
            }
            for bit in (0..64).rev() {
                let Some(next) = smaller(&self.arguments[position].1, bit) else {
                    continue;
                };
                if let Err(stop) = self.probe(a, f, cap, position, next) {
                    return stop;
                }
            }
        }
        "pass_complete"
    }
}

fn search<'a>(
    a: &mut Analyzer<'a>,
    index: usize,
    f: &'a Function,
    options: &PropertyTestOptions,
    cap: usize,
) -> Json {
    if let Some(reason) = a.admit(f) {
        return json!({"outcome":"deferred","reason":reason});
    }
    let mut streams: Vec<_> = (0..f.params.len())
        .map(|p| parameter_stream_seed(options.seed, index, p))
        .collect();
    let (mut passed, mut filtered, mut runtime) = (0usize, 0usize, 0usize);
    let mut first_nested: Option<Json> = None;
    for i in 0..options.max_cases {
        let env: Environment = streams
            .iter_mut()
            .enumerate()
            .map(|(position, stream)| a.input(f, position, stream, i))
            .collect();
        a.nested_failure = None;
        let case = a.classify(f, env.clone());
        if first_nested.is_none() {
            if let Some((id, clause)) = a.nested_failure.take() {
                first_nested = Some(json!({"callee_id":id,"ensures_index":clause,"case_index":i}));
            }
        }
        match case {
            Case::Failed(ordinal, result) => {
                let mut failure = Failure::new(env, result, ordinal);
                let stop = failure.reduce(a, f, cap);
                return with_nested(
                    json!({"outcome":"counterexample","case_index":i,"ensures_index":ordinal,
                    "original":failure.original,"reduced":tuple(&failure.arguments,&failure.result),
                    "probes":failure.probes,"accepted":failure.accepted,"stop":stop}),
                    &first_nested,
                );
            }
            Case::Exhausted => {
                return with_nested(
                    json!({"outcome":"deferred","reason":"step_budget"}),
                    &first_nested,
                )
            }
            Case::Unsupported(reason) => {
                return with_nested(json!({"outcome":"deferred","reason":reason}), &first_nested)
            }
            Case::Passed => passed += 1,
            Case::Filtered => filtered += 1,
            Case::Runtime(_) => runtime += 1,
        }
    }
    with_nested(
        json!({"outcome":"no_counterexample_observed","cases":options.max_cases,
        "passed":passed,"filtered":filtered,"runtime":runtime,"ensures":f.ensures.len()}),
        &first_nested,
    )
}

fn with_nested(mut observation: Json, detail: &Option<Json>) -> Json {
    if let Some(detail) = detail {
        observation["first_callee_failure"] = detail.clone();
    }
    observation
}

/// Select by explicit ID in the live checked module. Sampling uses v1's
/// authored index and seed. The function limit of the bulk v1 generator
/// does not participate in this single-function interface.
pub fn reduce_counterexample(
    path: &Path,
    stable_id: &str,
    seed: u64,
    max_cases: usize,
    max_probes: usize,
) -> Result<String, Vec<Diagnostic>> {
    run_witness(
        path,
        stable_id,
        seed,
        max_cases,
        max_probes,
        Search::Witness,
        None,
    )
}

/// [`reduce_guided`], or [`mutate_results`] with `mutate`, as one case of
/// `budget`: its samples, its probes and the reduction share one limit. A
/// search that exceeds it reports that and no witness.
pub fn guided_within(
    path: &Path,
    stable_id: &str,
    seed: u64,
    max_cases: usize,
    max_probes: usize,
    mutate: bool,
    budget: Option<&CaseBudget>,
) -> Result<String, Vec<Diagnostic>> {
    let mode = if mutate {
        Search::Mutations
    } else {
        Search::Guided
    };
    run_witness(path, stable_id, seed, max_cases, max_probes, mode, budget)
}

/// Infer candidate domains from the checked function's own preconditions.
pub fn reduce_guided(
    path: &Path,
    stable_id: &str,
    seed: u64,
    max_cases: usize,
    max_probes: usize,
) -> Result<String, Vec<Diagnostic>> {
    guided_within(path, stable_id, seed, max_cases, max_probes, false, None)
}

/// Check whether authored postconditions reject a bounded set of alternate
/// results for the same inputs that passed the ordinary guided check.
pub fn mutate_results(
    path: &Path,
    stable_id: &str,
    seed: u64,
    max_cases: usize,
    max_probes: usize,
) -> Result<String, Vec<Diagnostic>> {
    guided_within(path, stable_id, seed, max_cases, max_probes, true, None)
}

enum Search {
    Witness,
    Guided,
    Mutations,
}

fn run_witness(
    path: &Path,
    stable_id: &str,
    seed: u64,
    max_cases: usize,
    max_probes: usize,
    mode: Search,
    budget: Option<&CaseBudget>,
) -> Result<String, Vec<Diagnostic>> {
    let options =
        PropertyTestOptions::new(max_cases, 1, DEFAULT_MAX_BYTES, seed).map_err(|d| vec![d])?;
    if max_probes > MAX_PROBES {
        return Err(vec![option_error(format!(
            "max probes must be at most {MAX_PROBES}"
        ))]);
    }
    let canonical = patch::canonical_source_path(path)?;
    let snapshot = patch::read_source_snapshot(&canonical)?;
    let program = crate::check(snapshot.source(), path)?;
    let (index, f) = program
        .functions
        .iter()
        .enumerate()
        .find(|(_, f)| f.explicit_id && f.stable_id == stable_id)
        .ok_or_else(|| vec![option_error("expected an explicit function ID".to_owned())])?;
    if f.params.len() > MAX_INPUTS {
        return Err(vec![option_error(
            "property witness exceeds 64 parameters".to_owned(),
        )]);
    }
    let revision = graph::revision(&program);
    let mut analyzer = Analyzer::new(&program);
    analyzer.strict_nested = true;
    let (schema, mutate) = match mode {
        Search::Witness => ("semaprax.property-witness.v1", false),
        Search::Guided => ("semaprax.property-guided.v1", false),
        Search::Mutations => ("semaprax.property-mutations.v1", true),
    };
    let analyze = || match mode {
        Search::Witness => {
            json!({"observation":search(&mut analyzer,index,f,&options,max_probes)})
        }
        Search::Guided | Search::Mutations => {
            guided::search(&mut analyzer, index, f, &options, max_probes, mutate)
        }
    };
    let details = timed::bounded(budget, analyze).unwrap_or_else(|(outcome, reason)| {
        // What the search had counted is discarded with its result.
        let mut details = json!({"mode":outcome,"complete":false,
            "case_timeout_ms":timed::limit_ms(budget),"attempted":null,"passed":null,
            "filtered":null,"runtime":null,"observation":{"outcome":outcome,"reason":reason}});
        if mutate {
            details["mutations"] = Json::Null;
        }
        details
    });
    let mut report = json!({"schema":schema,"authority":"none",
        "source_sha256":source_digest(snapshot.source()),"revision":revision,"stable_id":stable_id,
        "seed":seed.to_string(),"max_cases":max_cases,"max_probes":max_probes,
        "steps":analyzer.steps});
    for (field, value) in details.as_object().expect("witness fields") {
        report[field.as_str()] = value.clone();
    }
    let report = report.to_string();
    patch::validate_source_unchanged(&canonical, &snapshot)?;
    if report.len() + 1 > DEFAULT_MAX_BYTES {
        return Err(vec![option_error(
            "property witness exceeds output limit".to_owned(),
        )]);
    }
    Ok(report)
}
