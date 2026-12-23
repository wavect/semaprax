//! Deterministic, read-only Property-Test Generation v1.
mod carrier;
mod data;
mod laws;
pub use carrier::strict_failures;
pub(crate) use laws::sample_selected_laws;
pub use laws::{sample_laws, LawSample};
mod sampler;
mod scalar_types;
mod witness;
use witness::Case;
pub use witness::{
    mutate_results, reduce_counterexample, reduce_guided, reduce_targeted, TargetedMode,
    TargetedOptions, WitnessRange, MAX_PROBES,
};

use crate::ast::{
    BinaryOp, Expr, ExprKind, Function, LetSyntax, ParamMode, Program, Statement, Type, UnaryOp,
};
use crate::bounded_output::{bformat, with_limit, BudgetedJoin as _};
use crate::diagnostic::{quote_json, Diagnostic};
use crate::{format, graph, parse, patch, verify};
use sha2::{Digest as _, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

pub const SCHEMA: &str = "semaprax.property-tests.v1";

const DEFAULT_MAX_CASES: usize = 64;
const DEFAULT_MAX_FUNCTIONS: usize = 64;
const DEFAULT_MAX_BYTES: usize = 64 * 1024;
pub const DEFAULT_SEED: u64 = 0x9e37_79b9_7f4a_7c15;

pub const MAX_CASES_LIMIT: usize = 4096;
pub const MAX_FUNCTIONS_LIMIT: usize = 1024;
const MAX_TOTAL_STEPS: usize = 1_000_000;
const MAX_CALL_DEPTH: usize = 16;

const REASON_GENERIC_FUNCTION: &str = "generic_function";
const REASON_DECLARED_EFFECTS: &str = "declared_effects";
const REASON_UNSUPPORTED_PARAMETER_MODE: &str = "unsupported_parameter_mode";
const REASON_UNSUPPORTED_PARAMETER_TYPE: &str = "unsupported_parameter_type";
const REASON_UNSUPPORTED_RESULT_TYPE: &str = "unsupported_result_type";
const REASON_EVALUATION_STEP_BUDGET_EXHAUSTED: &str = "evaluation_step_budget_exhausted";
const REASON_RECORD_CONSTRUCTION: &str = "record_construction";
const REASON_VARIANT_CONSTRUCTION: &str = "variant_construction";
const REASON_RECORD_UPDATE: &str = "record_update";
const REASON_RECORD_PROJECTION: &str = "record_projection";
const REASON_MATCH_EXPRESSION: &str = "match_expression";
const REASON_TRY_EXPRESSION: &str = "try_expression";
const REASON_LEXICAL_EXIT_EXPRESSION: &str = "lexical_exit_expression";
const REASON_YIELD_EXPRESSION: &str = "yield_expression";
const REASON_ASSIGNMENT: &str = "assignment_statement";
const REASON_GENERIC_CALL: &str = "generic_call";
const REASON_UNRESOLVED_CALL: &str = "unresolved_call";
const REASON_UNRESOLVED_VARIABLE: &str = "unresolved_variable";
const REASON_UNSUPPORTED_CALLEE: &str = "unsupported_callee";
const REASON_ILL_TYPED_EXPRESSION: &str = "ill_typed_expression";
const REASON_METHOD_CALL: &str = "method_call";
const REASON_BYTE_DATA_EXPRESSION: &str = "byte_data_expression";
const REASON_DECREASES_CLAUSE: &str = "decreases_clause";

const RUNTIME_ARITHMETIC_OVERFLOW: &str = "arithmetic_overflow";
const RUNTIME_DIVISION_BY_ZERO: &str = "division_by_zero";
const RUNTIME_REMAINDER_BY_ZERO: &str = "remainder_by_zero";
const RUNTIME_NEGATION_OVERFLOW: &str = "negation_overflow";
const RUNTIME_CALL_DEPTH_EXCEEDED: &str = "call_depth_exceeded";
const RUNTIME_CALLEE_REQUIRES_VIOLATED: &str = "callee_requires_violated";

const TRUNCATION_BYTE_BUDGET: &str = "byte_budget";
const TRUNCATION_FUNCTION_BUDGET: &str = "function_budget";
const TRUNCATION_STEP_BUDGET: &str = "step_budget";

const NONCLAIMS_JSON: &str = "\"no_symbolic_execution_or_smt\",\
\"no_static_contract_discharge\",\
\"no_counterexample_minimization\",\
\"no_statistical_coverage_guarantee\",\
\"not_a_test_runner\",\
\"no_target_execution\"";

const I64_LATTICE: [i64; 11] = [
    0,
    1,
    -1,
    2,
    -2,
    3,
    -3,
    i64::MIN,
    i64::MAX,
    i64::MIN + 1,
    i64::MAX - 1,
];

const I32_LATTICE: [i32; 11] = [
    0,
    1,
    -1,
    2,
    -2,
    3,
    -3,
    i32::MIN,
    i32::MAX,
    i32::MIN + 1,
    i32::MAX - 1,
];

const U8_LATTICE: [u8; 7] = [0, 1, 2, 3, u8::MAX, u8::MAX - 1, u8::MAX - 2];

/// Char boundaries cover the named escapes, printable ASCII anchors, and the
/// maximum Unicode scalar value; surrogate halves are never scalars.
const CHAR_LATTICE: [u32; 11] = [
    'a' as u32,
    'A' as u32,
    '0' as u32,
    ' ' as u32,
    '\n' as u32,
    '\t' as u32,
    '\r' as u32,
    '\0' as u32,
    '\\' as u32,
    '\'' as u32,
    0x0010_FFFF,
];

/// Float lattices hold only finite literals (`MIN`/`MAX` inclusive); NaN and
/// infinities are excluded because verified HIR rejects non-finite literals.
const F32_LATTICE: [f32; 11] = [
    0.0,
    1.0,
    -1.0,
    2.0,
    -2.0,
    3.0,
    -3.0,
    f32::MIN,
    f32::MAX,
    0.5,
    -0.5,
];

const F64_LATTICE: [f64; 11] = [
    0.0,
    1.0,
    -1.0,
    2.0,
    -2.0,
    3.0,
    -3.0,
    f64::MIN,
    f64::MAX,
    0.5,
    -0.5,
];

/// One Unicode scalar value below the surrogate range plus one above it.
const CHAR_SCALAR_SPACE: u64 = 0x11_0000 - 0x800;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PropertyTestOptions {
    pub max_cases: usize,
    pub max_functions: usize,
    pub max_bytes: usize,
    pub seed: u64,
}

impl PropertyTestOptions {
    pub fn new(
        max_cases: usize,
        max_functions: usize,
        max_bytes: usize,
        seed: u64,
    ) -> Result<Self, Diagnostic> {
        if max_cases == 0 || max_cases > MAX_CASES_LIMIT {
            return Err(option_error(format!(
                "property test max_cases must be between 1 and {MAX_CASES_LIMIT}"
            )));
        }
        if max_functions == 0 || max_functions > MAX_FUNCTIONS_LIMIT {
            return Err(option_error(format!(
                "property test max_functions must be between 1 and {MAX_FUNCTIONS_LIMIT}"
            )));
        }
        if !(graph::MIN_AGENT_CONTEXT_BYTES..=graph::MAX_AGENT_CONTEXT_BYTES).contains(&max_bytes) {
            return Err(option_error(format!(
                "property test max_bytes must be between {} and {}",
                graph::MIN_AGENT_CONTEXT_BYTES,
                graph::MAX_AGENT_CONTEXT_BYTES
            )));
        }
        Ok(Self {
            max_cases,
            max_functions,
            max_bytes,
            seed,
        })
    }
}

impl Default for PropertyTestOptions {
    fn default() -> Self {
        Self {
            max_cases: DEFAULT_MAX_CASES,
            max_functions: DEFAULT_MAX_FUNCTIONS,
            max_bytes: DEFAULT_MAX_BYTES,
            seed: DEFAULT_SEED,
        }
    }
}

fn option_error(message: String) -> Diagnostic {
    Diagnostic::io("SPX-P101", message)
}

/// The property report of one source that a Project check already admitted.
/// A call into another module is unresolved here and defers its function.
pub(crate) fn sample_checked_source(source: &str, path: &Path) -> Result<String, Diagnostic> {
    let program = parse(source, path)?;
    let options = PropertyTestOptions::new(
        DEFAULT_MAX_CASES,
        MAX_FUNCTIONS_LIMIT,
        graph::MAX_AGENT_CONTEXT_BYTES,
        DEFAULT_SEED,
    )?;
    Ok(build_report(source, path, &program, &options))
}

pub fn generate(
    source_path: &Path,
    options: &PropertyTestOptions,
) -> Result<String, Vec<Diagnostic>> {
    generate_with_hook(source_path, options, &mut |_, _| Ok(()))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum HookPhase {
    AfterParse,
    BeforeFinalCheck,
}

fn generate_with_hook(
    source_path: &Path,
    options: &PropertyTestOptions,
    hook: &mut dyn FnMut(HookPhase, &Path) -> std::io::Result<()>,
) -> Result<String, Vec<Diagnostic>> {
    let canonical_source_path = patch::canonical_source_path(source_path)?;
    let snapshot = patch::read_source_snapshot(&canonical_source_path)?;
    let program = parse(snapshot.source(), source_path).map_err(|error| vec![error])?;
    let diagnostics = verify::verify(&program);
    if diagnostics.iter().any(|item| item.severity.is_error()) {
        return Err(diagnostics);
    }
    hook(HookPhase::AfterParse, &canonical_source_path).map_err(|error| {
        vec![Diagnostic::io(
            "SPX-I207",
            format!("property test hook failed: {error}"),
        )]
    })?;
    let revision = graph::revision(&program);
    let report = build_report(snapshot.source(), source_path, &program, options);
    hook(HookPhase::BeforeFinalCheck, &canonical_source_path).map_err(|error| {
        vec![Diagnostic::io(
            "SPX-I207",
            format!("property test final-check hook failed: {error}"),
        )]
    })?;
    patch::validate_source_unchanged(&canonical_source_path, source_path, &snapshot, &revision)?;
    Ok(report)
}

#[derive(Default)]
struct Summary {
    functions_total: usize,
    functions_analyzed: usize,
    functions_deferred: usize,
    functions_with_counterexamples: usize,
    cases_attempted: usize,
    filtered_cases: usize,
    discharged_cases: usize,
    runtime_failure_cases: usize,
}

fn build_report<'a>(
    source: &'a str,
    source_path: &Path,
    program: &'a Program,
    options: &PropertyTestOptions,
) -> String {
    let mut analyzer = Analyzer::new(program);
    analyzer.source = Some(source);
    let mut entries: Vec<String> = Vec::new();
    let mut summary = Summary::default();
    let mut used_cases = 0usize;
    let mut step_stop = false;

    for (index, function) in program.functions.iter().enumerate() {
        if step_stop || entries.len() >= options.max_functions {
            break;
        }
        match analyzer.analyze_function(index, function, options) {
            FunctionOutcome::Deferred(reason) => {
                summary.functions_deferred += 1;
                entries.push(deferred_entry_json(function, reason));
            }
            FunctionOutcome::Analyzed(entry) => {
                summary.functions_analyzed += 1;
                summary.functions_with_counterexamples += usize::from(entry.counterexample);
                summary.cases_attempted += entry.cases_attempted;
                summary.filtered_cases += entry.filtered_cases;
                summary.discharged_cases += entry.discharged_cases;
                summary.runtime_failure_cases += entry.runtime_failure_cases;
                used_cases += entry.cases_attempted;
                entries.push(entry.json);
            }
            FunctionOutcome::Exhausted => {
                step_stop = true;
            }
        }
    }

    summary.functions_total = program.functions.len();
    let omitted_functions = program.functions.len() - entries.len();
    let mut reasons: Vec<&'static str> = Vec::new();
    if omitted_functions > 0 {
        reasons.push(if step_stop {
            TRUNCATION_STEP_BUDGET
        } else {
            TRUNCATION_FUNCTION_BUDGET
        });
    }

    let path_json = quote_json(&source_path.display().to_string());
    let revision_json = quote_json(&graph::revision(program));
    let digest_json = quote_json(&source_digest(source));

    let render =
        |count: usize, dropped: usize, render_reasons: &[&'static str]| -> (String, bool) {
            with_limit(options.max_bytes, || {
                render_report(
                    &path_json,
                    &revision_json,
                    &digest_json,
                    options,
                    count,
                    dropped,
                    omitted_functions,
                    render_reasons,
                    &summary,
                    analyzer.steps,
                    used_cases,
                    &entries,
                )
            })
        };

    let total_entries = entries.len();
    let (output, overflowed) = render(total_entries, 0, &reasons);
    if !overflowed {
        return output;
    }
    reasons.push(TRUNCATION_BYTE_BUDGET);
    let mut low = 0usize;
    let mut high = total_entries;
    let mut best: Option<(String, usize)> = None;
    while low <= high {
        let middle = (low + high) / 2;
        let dropped = total_entries - middle;
        let (candidate, still_over) = render(middle, dropped, &reasons);
        if still_over {
            if middle == 0 {
                break;
            }
            high = middle - 1;
        } else {
            best = Some((candidate, middle));
            if middle == total_entries {
                break;
            }
            low = middle + 1;
        }
    }
    let (count, dropped) = best.map_or((0, total_entries), |(_, count)| {
        (count, total_entries - count)
    });
    render(count, dropped, &reasons).0
}

#[allow(clippy::too_many_arguments)]
fn render_report(
    path_json: &str,
    revision_json: &str,
    digest_json: &str,
    options: &PropertyTestOptions,
    count: usize,
    byte_dropped: usize,
    omitted_functions: usize,
    reasons: &[&'static str],
    summary: &Summary,
    used_nodes: usize,
    used_cases: usize,
    entries: &[String],
) -> String {
    let truncated = !reasons.is_empty() || byte_dropped > 0;
    let total_omitted = omitted_functions + byte_dropped;
    let reasons_json = reasons
        .iter()
        .map(|reason| bformat!("\"{reason}\""))
        .collect::<Vec<_>>();
    let functions_json = entries[..count].budgeted_join(",");
    bformat!(
        "{{\"schema\":\"{}\",\"source\":{{\"path\":{},\"revision\":{},\"sha256\":{}}},\
\"seed\":\"{}\",\"limits\":{{\"max_cases\":{},\"max_functions\":{},\"max_bytes\":{}}},\
\"budget\":{{\"used_functions\":{},\"used_cases\":{},\"used_nodes\":{}}},\
\"truncation\":{{\"truncated\":{},\"reasons\":[{}],\"omitted_functions\":{}}},\
\"summary\":{{\"functions_total\":{},\"functions_analyzed\":{},\"functions_deferred\":{},\
\"functions_with_counterexamples\":{},\"cases_attempted\":{},\"filtered_cases\":{},\
\"discharged_cases\":{},\"runtime_failure_cases\":{}}},\
\"functions\":[{}],\"nonclaims\":[{}]}}",
        SCHEMA,
        path_json,
        revision_json,
        digest_json,
        options.seed,
        options.max_cases,
        options.max_functions,
        options.max_bytes,
        entries.len(),
        used_cases,
        used_nodes,
        truncated,
        reasons_json.budgeted_join(","),
        total_omitted,
        summary.functions_total,
        summary.functions_analyzed,
        summary.functions_deferred,
        summary.functions_with_counterexamples,
        summary.cases_attempted,
        summary.filtered_cases,
        summary.discharged_cases,
        summary.runtime_failure_cases,
        functions_json,
        NONCLAIMS_JSON,
    )
}

fn source_digest(source: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"semaprax.property-tests.source.v1\0");
    hasher.update((source.len() as u64).to_le_bytes());
    hasher.update(source.as_bytes());
    format!(
        "sha256:{:x}",
        crate::digest_hex::LowerHex(hasher.finalize())
    )
}

fn deferred_entry_json(function: &Function, reason: &str) -> String {
    bformat!(
        "{{\"stable_id\":{},\"name\":{},\"outcome\":\"deferred\",\"reason\":\"{}\"}}",
        quote_json(&function.stable_id),
        quote_json(&function.name),
        reason,
    )
}

#[derive(Clone, Debug, PartialEq)]
enum Value {
    Int(i64),
    Int32(i32),
    Uint8(u8),
    Usize(u64),
    Char(u32),
    Float32(f32),
    Float64(f64),
    Bool(bool),
    Text(std::sync::Arc<str>),
    List(std::sync::Arc<[i64]>),
    /// A result of the reference interpreter in its report rendering.
    Rendered(std::sync::Arc<str>),
}

impl Value {
    /// Canonical report rendering per widened type:
    ///
    /// - `i64` as bare decimal (legacy convention);
    /// - suffixed widths with their explicit `i32`/`u8` suffixes;
    /// - `char` through the canonical escape projection;
    /// - floats as their exact big-endian IEEE-754 bit pattern, the same
    ///   convention the interpreter's envelopes use, so `-0.0`, infinities,
    ///   and NaN results stay distinguishable without relying on any
    ///   platform's decimal formatting;
    /// - text as the JSON string that `interpret --arg` takes, and a list as
    ///   its literal.
    fn render(&self) -> String {
        match self {
            Value::Int(value) => value.to_string(),
            Value::Int32(value) => format!("{value}i32"),
            Value::Uint8(value) => format!("{value}u8"),
            Value::Usize(value) => format!("{value}usize"),
            Value::Char(value) => crate::format::canonical_char(*value),
            Value::Float32(value) => format!("{:08x}", value.to_bits()),
            Value::Float64(value) => format!("{:016x}", value.to_bits()),
            Value::Bool(value) => value.to_string(),
            Value::Text(value) => data::render_text(value),
            Value::List(value) => data::render_list(value),
            Value::Rendered(value) => value.to_string(),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum RuntimeReason {
    ArithmeticOverflow,
    DivisionByZero,
    RemainderByZero,
    NegationOverflow,
    CallDepthExceeded,
    CalleeRequiresViolated,
    CalleeEnsuresViolated,
    CaseLimit,
    MeasureNotDecreasing,
    /// Any other checked failure, as `domain/code`.
    Status(std::sync::Arc<str>),
}

impl RuntimeReason {
    fn text(&self) -> &str {
        match self {
            RuntimeReason::ArithmeticOverflow => RUNTIME_ARITHMETIC_OVERFLOW,
            RuntimeReason::DivisionByZero => RUNTIME_DIVISION_BY_ZERO,
            RuntimeReason::RemainderByZero => RUNTIME_REMAINDER_BY_ZERO,
            RuntimeReason::NegationOverflow => RUNTIME_NEGATION_OVERFLOW,
            RuntimeReason::CallDepthExceeded => RUNTIME_CALL_DEPTH_EXCEEDED,
            RuntimeReason::CalleeRequiresViolated => RUNTIME_CALLEE_REQUIRES_VIOLATED,
            RuntimeReason::CalleeEnsuresViolated => "callee_ensures_violated",
            RuntimeReason::CaseLimit => "case_limit",
            RuntimeReason::MeasureNotDecreasing => "measure_not_decreasing",
            RuntimeReason::Status(status) => status,
        }
    }
}

enum Outcome {
    Value(Value),
    Runtime(RuntimeReason),
    Unsupported(&'static str),
    Exhausted,
}

struct AnalyzedEntry {
    json: String,
    cases_attempted: usize,
    filtered_cases: usize,
    runtime_failure_cases: usize,
    discharged_cases: usize,
    counterexample: bool,
}

enum FunctionOutcome {
    Analyzed(AnalyzedEntry),
    Deferred(&'static str),
    Exhausted,
}

type Environment = Vec<(String, Value)>;

fn lookup(environment: &Environment, name: &str) -> Option<Value> {
    environment
        .iter()
        .rev()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.clone())
}

struct Analyzer<'a> {
    program: &'a Program,
    admitted: BTreeMap<&'a str, &'a Function>,
    names: BTreeSet<&'a str>,
    steps: usize,
    strict_nested: bool,
    nested_failure: Option<(String, usize)>,
    /// The last `decreases` measure that did not decrease.
    measure_failure: Option<crate::interpreter::measures::MeasureFailure>,
    /// The text of the program, when a report shows places in it.
    source: Option<&'a str>,
    route: data::Route,
    /// The program for [`data::Route::Interpreter`], resolved on first use.
    cases: Option<Option<crate::interpreter::property_case::Cases>>,
    /// The program for [`data::Route::Calling`] of the selected function.
    calling: Option<crate::interpreter::property_case::Cases>,
}

impl<'a> Analyzer<'a> {
    fn new(program: &'a Program) -> Self {
        let mut admitted = BTreeMap::new();
        let mut names = BTreeSet::new();
        for function in &program.functions {
            names.insert(function.name.as_str());
            admitted.entry(function.name.as_str()).or_insert(function);
        }
        Self {
            program,
            admitted,
            names,
            steps: 0,
            strict_nested: false,
            nested_failure: None,
            measure_failure: None,
            source: None,
            route: data::Route::Scalar,
            cases: None,
            calling: None,
        }
    }

    /// Closed AST-level admission gate mirroring the scalar interpreter
    /// profile: monomorphic, effect-free, by-value direct signature over the
    /// admitted Copy-scalar types (`i64`, `i32`, `u8`, `char`, `f32`, `f64`,
    /// `bool`).
    fn admission(function: &Function) -> Option<&'static str> {
        if !function.type_parameters.is_empty() {
            return Some(REASON_GENERIC_FUNCTION);
        }
        if !function.effects.is_empty() {
            return Some(REASON_DECLARED_EFFECTS);
        }
        for param in &function.params {
            if param.mode != ParamMode::Value {
                return Some(REASON_UNSUPPORTED_PARAMETER_MODE);
            }
            if !is_admitted_scalar(&param.ty) {
                return Some(REASON_UNSUPPORTED_PARAMETER_TYPE);
            }
        }
        if !is_admitted_scalar(&function.return_type) {
            return Some(REASON_UNSUPPORTED_RESULT_TYPE);
        }
        None
    }

    fn scan(&mut self, expression: &Expr) -> Option<&'static str> {
        self.steps += 1;
        if self.steps >= MAX_TOTAL_STEPS {
            return Some(REASON_EVALUATION_STEP_BUDGET_EXHAUSTED);
        }
        match &expression.kind {
            ExprKind::Closure { .. } => Some(REASON_UNSUPPORTED_CALLEE),
            ExprKind::Int(_)
            | ExprKind::Int32(_)
            | ExprKind::Uint8(_)
            | ExprKind::Usize(_)
            | ExprKind::Char(_)
            | ExprKind::Float32(_)
            | ExprKind::Float64(_)
            | ExprKind::Bool(_)
            | ExprKind::String(_)
            | ExprKind::BorrowedUtf8Literal(_)
            | ExprKind::Var(_) => None,
            ExprKind::ArrayU8(_) | ExprKind::RepeatArrayU8 { .. } => {
                Some(REASON_BYTE_DATA_EXPRESSION)
            }
            ExprKind::Call {
                name,
                type_arguments,
                args,
            } => {
                if !type_arguments.is_empty() {
                    return Some(REASON_GENERIC_CALL);
                }
                if !self.names.contains(name.as_str()) {
                    return Some(REASON_UNRESOLVED_CALL);
                }
                if !self.admitted.contains_key(name.as_str()) {
                    return Some(REASON_UNSUPPORTED_CALLEE);
                }
                args.iter().find_map(|argument| self.scan(argument))
            }
            ExprKind::VecConstructor { value, .. } | ExprKind::Unary { value, .. } => {
                self.scan(value)
            }
            ExprKind::Binary { left, right, .. } => self.scan(left).or_else(|| self.scan(right)),
            ExprKind::Block { statements, tail } => statements
                .iter()
                .find_map(|statement| match statement {
                    // Field Mutation v1 targets stay outside the scalar
                    // property slice.
                    Statement::Assign { field: Some(_), .. } => Some(REASON_RECORD_PROJECTION),
                    Statement::Let {
                        syntax: LetSyntax::Decreases,
                        ..
                    } => Some(REASON_DECREASES_CLAUSE),
                    _ => (0..statement.child_count()).find_map(|index| {
                        statement.child(index).and_then(|child| self.scan(child))
                    }),
                })
                .or_else(|| self.scan(tail)),
            ExprKind::If {
                condition,
                then_branch,
                else_branch,
            } => self
                .scan(condition)
                .or_else(|| self.scan(then_branch))
                .or_else(|| self.scan(else_branch)),
            ExprKind::ConstructRecord { .. } => Some(REASON_RECORD_CONSTRUCTION),
            ExprKind::ConstructVariant { .. } => Some(REASON_VARIANT_CONSTRUCTION),
            ExprKind::UpdateRecord { .. } => Some(REASON_RECORD_UPDATE),
            ExprKind::Project { .. } => Some(REASON_RECORD_PROJECTION),
            ExprKind::MethodCall { .. } | ExprKind::SuperMethod { .. } => Some(REASON_METHOD_CALL),
            ExprKind::Match { .. } => Some(REASON_MATCH_EXPRESSION),
            ExprKind::Try { .. } => Some(REASON_TRY_EXPRESSION),
            ExprKind::LexicalExit { .. } => Some(REASON_LEXICAL_EXIT_EXPRESSION),
            ExprKind::Yield { .. } => Some(REASON_YIELD_EXPRESSION),
        }
    }

    fn scan_function_contracts_and_body(&mut self, function: &'a Function) -> Option<&'static str> {
        for clause in function.requires.iter().chain(function.ensures.iter()) {
            if let Some(reason) = self.scan(clause) {
                return Some(reason);
            }
        }
        self.scan(&function.body)
    }

    fn evaluate(
        &mut self,
        expression: &Expr,
        environment: &mut Environment,
        depth: usize,
    ) -> Outcome {
        self.steps += 1;
        if self.steps >= MAX_TOTAL_STEPS {
            return Outcome::Exhausted;
        }
        match &expression.kind {
            ExprKind::VecConstructor { .. } => Outcome::Unsupported(REASON_BYTE_DATA_EXPRESSION),
            ExprKind::Closure { .. } => Outcome::Unsupported(REASON_UNSUPPORTED_CALLEE),
            ExprKind::Int(value) => Outcome::Value(Value::Int(*value)),
            ExprKind::Int32(value) => Outcome::Value(Value::Int32(*value)),
            ExprKind::Uint8(value) => Outcome::Value(Value::Uint8(*value)),
            ExprKind::Usize(_) => Outcome::Unsupported(REASON_UNSUPPORTED_PARAMETER_TYPE),
            ExprKind::Char(value) => Outcome::Value(Value::Char(*value)),
            ExprKind::Float32(value) => Outcome::Value(Value::Float32(f32::from_bits(*value))),
            ExprKind::Float64(value) => Outcome::Value(Value::Float64(f64::from_bits(*value))),
            ExprKind::Bool(value) => Outcome::Value(Value::Bool(*value)),
            ExprKind::MethodCall { .. } | ExprKind::SuperMethod { .. } => {
                Outcome::Unsupported(REASON_METHOD_CALL)
            }
            ExprKind::String(_) | ExprKind::BorrowedUtf8Literal(_) => {
                Outcome::Unsupported(REASON_ILL_TYPED_EXPRESSION)
            }
            ExprKind::ArrayU8(_) | ExprKind::RepeatArrayU8 { .. } => {
                Outcome::Unsupported(REASON_BYTE_DATA_EXPRESSION)
            }
            ExprKind::Var(name) => lookup(environment, name).map_or_else(
                || Outcome::Unsupported(REASON_UNRESOLVED_VARIABLE),
                Outcome::Value,
            ),
            ExprKind::Unary { op, value } => match self.evaluate(value, environment, depth) {
                Outcome::Value(Value::Bool(inner)) => match op {
                    UnaryOp::Not => Outcome::Value(Value::Bool(!inner)),
                    UnaryOp::Neg => Outcome::Unsupported(REASON_ILL_TYPED_EXPRESSION),
                },
                Outcome::Value(Value::Int(inner)) => match op {
                    UnaryOp::Neg => inner.checked_neg().map_or(
                        Outcome::Runtime(RuntimeReason::NegationOverflow),
                        |result| Outcome::Value(Value::Int(result)),
                    ),
                    UnaryOp::Not => Outcome::Unsupported(REASON_ILL_TYPED_EXPRESSION),
                },
                Outcome::Value(Value::Int32(inner)) => match op {
                    UnaryOp::Neg => inner.checked_neg().map_or(
                        Outcome::Runtime(RuntimeReason::NegationOverflow),
                        |result| Outcome::Value(Value::Int32(result)),
                    ),
                    UnaryOp::Not => Outcome::Unsupported(REASON_ILL_TYPED_EXPRESSION),
                },
                // IEEE-754 negation is total over finite and non-finite
                // floats alike; only integer widths overflow.
                Outcome::Value(Value::Float32(inner)) => match op {
                    UnaryOp::Neg => Outcome::Value(Value::Float32(-inner)),
                    UnaryOp::Not => Outcome::Unsupported(REASON_ILL_TYPED_EXPRESSION),
                },
                Outcome::Value(Value::Float64(inner)) => match op {
                    UnaryOp::Neg => Outcome::Value(Value::Float64(-inner)),
                    UnaryOp::Not => Outcome::Unsupported(REASON_ILL_TYPED_EXPRESSION),
                },
                other => other,
            },
            ExprKind::Binary { op, left, right } => match op {
                BinaryOp::And => match self.evaluate(left, environment, depth) {
                    Outcome::Value(Value::Bool(false)) => Outcome::Value(Value::Bool(false)),
                    Outcome::Value(Value::Bool(true)) => self.evaluate(right, environment, depth),
                    other => other,
                },
                BinaryOp::Or => match self.evaluate(left, environment, depth) {
                    Outcome::Value(Value::Bool(true)) => Outcome::Value(Value::Bool(true)),
                    Outcome::Value(Value::Bool(false)) => self.evaluate(right, environment, depth),
                    other => other,
                },
                _ => {
                    let evaluated_left = self.evaluate(left, environment, depth);
                    let Outcome::Value(left_value) = evaluated_left else {
                        return evaluated_left;
                    };
                    let evaluated_right = self.evaluate(right, environment, depth);
                    let Outcome::Value(right_value) = evaluated_right else {
                        return evaluated_right;
                    };
                    combine_binary(*op, left_value, right_value)
                }
            },
            ExprKind::Call {
                name,
                type_arguments,
                args,
            } => {
                if !type_arguments.is_empty() {
                    return Outcome::Unsupported(REASON_GENERIC_CALL);
                }
                let Some(callee) = self.admitted.get(name.as_str()).copied() else {
                    return if self.names.contains(name.as_str()) {
                        Outcome::Unsupported(REASON_UNSUPPORTED_CALLEE)
                    } else {
                        Outcome::Unsupported(REASON_UNRESOLVED_CALL)
                    };
                };
                if depth >= MAX_CALL_DEPTH {
                    return Outcome::Runtime(RuntimeReason::CallDepthExceeded);
                }
                let mut arguments = Vec::with_capacity(args.len());
                for argument in args {
                    match self.evaluate(argument, environment, depth) {
                        Outcome::Value(value) => arguments.push(value),
                        other => return other,
                    }
                }
                if arguments.len() != callee.params.len() {
                    return Outcome::Unsupported(REASON_ILL_TYPED_EXPRESSION);
                }
                let mut frame: Environment = callee
                    .params
                    .iter()
                    .zip(arguments)
                    .map(|(param, value)| (param.name.clone(), value))
                    .collect();
                for clause in &callee.requires {
                    match self.evaluate(clause, &mut frame, depth + 1) {
                        Outcome::Value(Value::Bool(true)) => {}
                        Outcome::Value(Value::Bool(false)) => {
                            return Outcome::Runtime(RuntimeReason::CalleeRequiresViolated);
                        }
                        other => return other,
                    }
                }
                self.finish_callee(callee, &mut frame, depth + 1)
            }
            ExprKind::Block { statements, tail } => {
                let base = environment.len();
                let mut interrupted = None;
                for statement in statements {
                    match statement {
                        // The reference interpreter compares the measures.
                        Statement::Let {
                            syntax: LetSyntax::Decreases,
                            ..
                        } => {
                            interrupted = Some(Outcome::Unsupported(REASON_DECREASES_CLAUSE));
                            break;
                        }
                        Statement::Let { name, value, .. } => {
                            match self.evaluate(value, environment, depth) {
                                Outcome::Value(value) => environment.push((name.clone(), value)),
                                other => {
                                    interrupted = Some(other);
                                    break;
                                }
                            }
                        }
                        Statement::Assign {
                            name, field, value, ..
                        } => {
                            // Field Mutation v1 targets stay outside the
                            // scalar property slice.
                            if field.is_some() {
                                interrupted = Some(Outcome::Unsupported(REASON_RECORD_PROJECTION));
                                break;
                            }
                            match self.evaluate(value, environment, depth) {
                                Outcome::Value(value) => {
                                    // Update the nearest binding of the name;
                                    // unknown targets are unsupported here.
                                    match environment
                                        .iter_mut()
                                        .rev()
                                        .find(|(bound, _)| bound == name)
                                    {
                                        Some((_, slot)) => *slot = value,
                                        None => {
                                            interrupted =
                                                Some(Outcome::Unsupported(REASON_ASSIGNMENT));
                                            break;
                                        }
                                    }
                                }
                                other => {
                                    interrupted = Some(other);
                                    break;
                                }
                            }
                        }
                        Statement::Unsafe { body, .. } => {
                            // The boundary's ordinary block body evaluates
                            // through this same block path; its scalar result
                            // is discarded.
                            match self.evaluate(body, environment, depth) {
                                Outcome::Value(_) => {}
                                other => {
                                    interrupted = Some(other);
                                    break;
                                }
                            }
                        }
                        Statement::While {
                            condition, body, ..
                        } => loop {
                            if self.steps >= MAX_TOTAL_STEPS {
                                interrupted = Some(Outcome::Exhausted);
                                break;
                            }
                            self.steps += 1;
                            match self.evaluate(condition, environment, depth) {
                                Outcome::Value(Value::Bool(true)) => {}
                                Outcome::Value(Value::Bool(false)) => break,
                                Outcome::Value(_) => {
                                    interrupted =
                                        Some(Outcome::Unsupported(REASON_ILL_TYPED_EXPRESSION));
                                    break;
                                }
                                other => {
                                    interrupted = Some(other);
                                    break;
                                }
                            }
                            match self.evaluate(body, environment, depth) {
                                Outcome::Value(_) => {}
                                other => {
                                    interrupted = Some(other);
                                    break;
                                }
                            }
                        },
                        Statement::For { .. }
                        | Statement::ForBorrow { .. }
                        | Statement::ForOwn { .. } => {
                            interrupted = Some(Outcome::Unsupported(REASON_ILL_TYPED_EXPRESSION));
                            break;
                        }
                    }
                }
                let outcome =
                    interrupted.unwrap_or_else(|| self.evaluate(tail, environment, depth));
                environment.truncate(base);
                outcome
            }
            ExprKind::If {
                condition,
                then_branch,
                else_branch,
            } => match self.evaluate(condition, environment, depth) {
                Outcome::Value(Value::Bool(true)) => self.evaluate(then_branch, environment, depth),
                Outcome::Value(Value::Bool(false)) => {
                    self.evaluate(else_branch, environment, depth)
                }
                other => other,
            },
            ExprKind::ConstructRecord { .. } => Outcome::Unsupported(REASON_RECORD_CONSTRUCTION),
            ExprKind::ConstructVariant { .. } => Outcome::Unsupported(REASON_VARIANT_CONSTRUCTION),
            ExprKind::UpdateRecord { .. } => Outcome::Unsupported(REASON_RECORD_UPDATE),
            ExprKind::Project { .. } => Outcome::Unsupported(REASON_RECORD_PROJECTION),
            ExprKind::Match { .. } => Outcome::Unsupported(REASON_MATCH_EXPRESSION),
            ExprKind::Try { .. } => Outcome::Unsupported(REASON_TRY_EXPRESSION),
            ExprKind::LexicalExit { .. } => Outcome::Unsupported(REASON_LEXICAL_EXIT_EXPRESSION),
            ExprKind::Yield { .. } => Outcome::Unsupported(REASON_YIELD_EXPRESSION),
        }
    }

    fn analyze_function(
        &mut self,
        index: usize,
        function: &'a Function,
        options: &PropertyTestOptions,
    ) -> FunctionOutcome {
        if let Some(reason) = self.admit(function) {
            return FunctionOutcome::Deferred(reason);
        }
        let mut streams: Vec<u64> = function
            .params
            .iter()
            .enumerate()
            .map(|(position, _)| parameter_stream_seed(options.seed, index, position))
            .collect();
        let requires_json: Vec<String> = function
            .requires
            .iter()
            .enumerate()
            .map(|(index, clause)| {
                bformat!(
                    "{{\"index\":{},\"text\":{}}}",
                    index,
                    quote_json(&format::expr(clause, 0))
                )
            })
            .collect();
        let ensures_json: Vec<String> = function
            .ensures
            .iter()
            .enumerate()
            .map(|(index, _)| {
                bformat!(
                    "{{\"index\":{},\"text\":{}}}",
                    index,
                    quote_json(&function.ensures_text(index))
                )
            })
            .collect();

        let mut cases_attempted = 0usize;
        let mut filtered_cases = 0usize;
        let mut runtime_failure_cases = 0usize;
        let mut discharged_cases = 0usize;
        let mut runtime_reasons: BTreeSet<String> = BTreeSet::new();
        let mut counterexample: Option<String> = None;
        let mut measure_json = String::new();

        for case_index in 0..options.max_cases {
            if self.steps >= MAX_TOTAL_STEPS {
                return FunctionOutcome::Exhausted;
            }
            cases_attempted += 1;
            let environment: Environment = streams
                .iter_mut()
                .enumerate()
                .map(|(position, stream)| data::input(function, position, stream, case_index))
                .collect();

            match self.classify(function, environment.clone()) {
                Case::Filtered => filtered_cases += 1,
                Case::Passed => discharged_cases += 1,
                Case::Failed(clause_index, result_value) => {
                    let (arguments, result_value) =
                        data::reported(self, function, environment, result_value, clause_index);
                    let arguments_json = arguments_json(&arguments);
                    counterexample = Some(bformat!(
                        "{{\"index\":{},\"text\":{},\"arguments\":[{}],\"result\":{}}}",
                        clause_index,
                        quote_json(&function.ensures_text(clause_index)),
                        arguments_json,
                        quote_json(&result_value.render())
                    ));
                    break;
                }
                Case::Runtime(reason) => {
                    runtime_failure_cases += 1;
                    runtime_reasons.insert(reason.text().to_owned());
                    let failure = self.measure_failure.take();
                    if let (true, Some(failure)) = (measure_json.is_empty(), failure) {
                        measure_json = self.measure_failure_json(&failure, &environment);
                    }
                }
                Case::Unsupported(reason) => return FunctionOutcome::Deferred(reason),
                Case::Exhausted => return FunctionOutcome::Exhausted,
            }
        }

        let runtime_reasons_json = runtime_reasons
            .iter()
            .map(|reason| bformat!("\"{reason}\""))
            .collect::<Vec<_>>();
        let found_counterexample = counterexample.is_some();
        let counterexample_json = counterexample.unwrap_or_else(|| "null".to_owned());
        let json = bformat!(
            "{{\"stable_id\":{},\"name\":{},\"outcome\":\"analyzed\",\
\"signature\":{{\"params\":[{}],\"result\":\"{}\"}},\
\"requires\":[{}],\"ensures\":[{}],\
\"cases_attempted\":{},\"filtered_cases\":{},\"runtime_failures\":{},\
\"runtime_reasons\":[{}],\"discharged_cases\":{},\"counterexample\":{}{}}}",
            quote_json(&function.stable_id),
            quote_json(&function.name),
            function
                .params
                .iter()
                .map(|param| {
                    bformat!(
                        "{{\"name\":{},\"type\":\"{}\"}}",
                        quote_json(&param.name),
                        data::parameter_type_text(param)
                    )
                })
                .collect::<Vec<_>>()
                .budgeted_join(","),
            data::result_type_text(&function.return_type),
            requires_json.budgeted_join(","),
            ensures_json.budgeted_join(","),
            cases_attempted,
            filtered_cases,
            runtime_failure_cases,
            runtime_reasons_json.budgeted_join(","),
            discharged_cases,
            counterexample_json,
            measure_json,
        );
        FunctionOutcome::Analyzed(AnalyzedEntry {
            json,
            cases_attempted,
            filtered_cases,
            runtime_failure_cases,
            discharged_cases,
            counterexample: found_counterexample,
        })
    }

    /// The additive `measure_failure` member: the clause, the call that repeated
    /// the function unless a loop did, and the measure before and after.
    fn measure_failure_json(
        &self,
        failure: &crate::interpreter::measures::MeasureFailure,
        arguments: &Environment,
    ) -> String {
        let text = |span: crate::ast::Span| {
            let source = self.source.unwrap_or_default();
            quote_json(source.get(span.start..span.end).unwrap_or_default())
        };
        let call = failure.call.map_or_else(
            || "null".to_owned(),
            |call| {
                bformat!(
                    "{{\"line\":{},\"column\":{},\"text\":{}}}",
                    call.line,
                    call.column,
                    text(call)
                )
            },
        );
        bformat!(
            ",\"measure_failure\":{{\"decreases\":{},\"line\":{},\"call\":{},\
\"before\":\"{}\",\"after\":\"{}\",\"arguments\":[{}]}}",
            text(failure.measure),
            failure.measure.line,
            call,
            failure.before,
            failure.after,
            arguments_json(arguments),
        )
    }
}

fn arguments_json(arguments: &Environment) -> String {
    arguments
        .iter()
        .map(|(name, value)| {
            bformat!(
                "{{\"name\":{},\"value\":{}}}",
                quote_json(name),
                quote_json(&value.render())
            )
        })
        .collect::<Vec<_>>()
        .budgeted_join(",")
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum InputKind {
    Int,
    Int32,
    Uint8,
    Usize,
    Char,
    Float32,
    Float64,
    Bool,
    Text,
    List,
}

impl InputKind {
    fn of(ty: &Type) -> Self {
        match ty {
            Type::Never => unreachable!("compiler-only completion marker is not an admitted property scalar"),
            Type::I64 => InputKind::Int,
            Type::I32 => InputKind::Int32,
            Type::U8 => InputKind::Uint8,
            Type::Char => InputKind::Char,
            Type::F32 => InputKind::Float32,
            Type::F64 => InputKind::Float64,
            Type::Bool => InputKind::Bool,
            Type::Usize
            | Type::String
            | Type::Str
            | Type::SliceU8 | Type::StringMap
            | Type::ArrayU8(_)
            | Type::Bytes
            | Type::OnceFunction
            | Type::OnceFunctionI64
            | Type::OnceFunctionI64Pair
            | Type::MutFunctionI64
            | Type::Function { .. }
            | Type::Named { .. } => unreachable!(
                "InputKind::of called for unsupported type `{:?}`; admitted scalars are the seven primitive Copy types",
                ty
            ),
        }
    }

    fn lattice_len(self) -> usize {
        match self {
            InputKind::Int
            | InputKind::Int32
            | InputKind::Char
            | InputKind::Float32
            | InputKind::Float64 => 11,
            InputKind::Uint8 => U8_LATTICE.len(),
            InputKind::Usize => data::size_lattice_len(),
            InputKind::Bool => 2,
            InputKind::Text => data::text_lattice_len(),
            InputKind::List => data::list_lattice_len(),
        }
    }
}

use sampler::{parameter_stream_seed, splitmix64};
use scalar_types::{is_admitted_scalar, scalar_type_text};

/// Deterministic per-kind candidate values. The first cases walk the fixed
/// boundary lattice; later cases draw from the parameter's splitmix64 stream.
fn input_value(kind: InputKind, state: &mut u64, case_index: usize) -> Value {
    match kind {
        InputKind::Text => return data::text_value(state, case_index),
        InputKind::List => return data::list_value(state, case_index),
        InputKind::Usize => return data::usize_value(state, case_index),
        _ => {}
    }
    if case_index < kind.lattice_len() {
        return match kind {
            InputKind::Int => Value::Int(I64_LATTICE[case_index]),
            InputKind::Int32 => Value::Int32(I32_LATTICE[case_index]),
            InputKind::Uint8 => Value::Uint8(U8_LATTICE[case_index]),
            InputKind::Char => Value::Char(CHAR_LATTICE[case_index]),
            InputKind::Float32 => Value::Float32(F32_LATTICE[case_index]),
            InputKind::Float64 => Value::Float64(F64_LATTICE[case_index]),
            InputKind::Bool => Value::Bool(case_index == 0),
            _ => unreachable!("handled above"),
        };
    }
    let sample = splitmix64(state);
    match kind {
        InputKind::Int => Value::Int(sample as i64),
        InputKind::Int32 => Value::Int32(sample as i32),
        InputKind::Uint8 => Value::Uint8((sample & 0xFF) as u8),
        // Uniform over the 0x10F800 valid scalars; samples landing in the
        // surrogate range skip past it.
        InputKind::Char => {
            let mut scalar = (sample % CHAR_SCALAR_SPACE) as u32;
            if (0xD800..0xE000).contains(&scalar) {
                scalar += 0x800;
            }
            Value::Char(scalar)
        }
        // A 24-bit magnitude divided by 2^24 lands exactly in [-1, 1); every
        // sampled float stays finite by construction.
        InputKind::Float32 => {
            let magnitude = ((sample & 0x00FF_FFFF) as f32) / 16_777_216.0;
            Value::Float32(if sample >> 63 == 1 {
                -magnitude
            } else {
                magnitude
            })
        }
        // Same construction at double precision with a 53-bit magnitude.
        InputKind::Float64 => {
            let magnitude = ((sample & 0x001F_FFFF_FFFF_FFFF) as f64) / 9_007_199_254_740_992.0;
            Value::Float64(if sample >> 63 == 1 {
                -magnitude
            } else {
                magnitude
            })
        }
        InputKind::Bool => Value::Bool(sample & 1 == 1),
        _ => unreachable!("handled above"),
    }
}

fn combine_binary(op: BinaryOp, left: Value, right: Value) -> Outcome {
    // Checked integer arithmetic collapses every width-specific overflow
    // status into `arithmetic_overflow`, matching the closed runtime-reason
    // vocabulary this report already pins.
    match (left, right) {
        (Value::Int(left), Value::Int(right)) => match op {
            BinaryOp::Add => checked_int(left.checked_add(right)),
            BinaryOp::Sub => checked_int(left.checked_sub(right)),
            BinaryOp::Mul => checked_int(left.checked_mul(right)),
            BinaryOp::Div => {
                if right == 0 {
                    Outcome::Runtime(RuntimeReason::DivisionByZero)
                } else {
                    checked_int(left.checked_div(right))
                }
            }
            BinaryOp::Rem => {
                if right == 0 {
                    Outcome::Runtime(RuntimeReason::RemainderByZero)
                } else {
                    checked_int(left.checked_rem(right))
                }
            }
            _ => ordered(op, left < right, left == right),
        },
        (Value::Int32(left), Value::Int32(right)) => match op {
            BinaryOp::Add => checked_int32(left.checked_add(right)),
            BinaryOp::Sub => checked_int32(left.checked_sub(right)),
            BinaryOp::Mul => checked_int32(left.checked_mul(right)),
            BinaryOp::Div => match (right, left.checked_div(right)) {
                (0, _) => Outcome::Runtime(RuntimeReason::DivisionByZero),
                (_, None) => Outcome::Runtime(RuntimeReason::ArithmeticOverflow),
                (_, Some(quotient)) => Outcome::Value(Value::Int32(quotient)),
            },
            BinaryOp::Rem => match (right, left.checked_rem(right)) {
                (0, _) => Outcome::Runtime(RuntimeReason::RemainderByZero),
                (_, None) => Outcome::Runtime(RuntimeReason::ArithmeticOverflow),
                (_, Some(remainder)) => Outcome::Value(Value::Int32(remainder)),
            },
            _ => ordered(op, left < right, left == right),
        },
        (Value::Uint8(left), Value::Uint8(right)) => match op {
            BinaryOp::Add => checked_uint8(left.checked_add(right)),
            BinaryOp::Sub => checked_uint8(left.checked_sub(right)),
            BinaryOp::Mul => checked_uint8(left.checked_mul(right)),
            // `u8` division and remainder can only fail on a zero divisor,
            // so the checked operations select exactly that status.
            BinaryOp::Div => left.checked_div(right).map_or(
                Outcome::Runtime(RuntimeReason::DivisionByZero),
                |quotient| Outcome::Value(Value::Uint8(quotient)),
            ),
            BinaryOp::Rem => left.checked_rem(right).map_or(
                Outcome::Runtime(RuntimeReason::RemainderByZero),
                |remainder| Outcome::Value(Value::Uint8(remainder)),
            ),
            _ => ordered(op, left < right, left == right),
        },
        // Chars admit only scalar ordering; arithmetic over chars is
        // ill-typed on verified programs.
        (Value::Char(left), Value::Char(right)) => ordered(op, left < right, left == right),
        // IEEE-754 semantics: division by zero yields an infinity rather than
        // a failure, and unordered NaN comparisons are false except `!=`.
        (Value::Float32(left), Value::Float32(right)) => match op {
            BinaryOp::Add => Outcome::Value(Value::Float32(left + right)),
            BinaryOp::Sub => Outcome::Value(Value::Float32(left - right)),
            BinaryOp::Mul => Outcome::Value(Value::Float32(left * right)),
            BinaryOp::Div => Outcome::Value(Value::Float32(left / right)),
            _ => float_ordered(op, left.partial_cmp(&right), left == right),
        },
        (Value::Float64(left), Value::Float64(right)) => match op {
            BinaryOp::Add => Outcome::Value(Value::Float64(left + right)),
            BinaryOp::Sub => Outcome::Value(Value::Float64(left - right)),
            BinaryOp::Mul => Outcome::Value(Value::Float64(left * right)),
            BinaryOp::Div => Outcome::Value(Value::Float64(left / right)),
            _ => float_ordered(op, left.partial_cmp(&right), left == right),
        },
        (Value::Bool(left), Value::Bool(right)) => match op {
            BinaryOp::Eq => Outcome::Value(Value::Bool(left == right)),
            BinaryOp::Ne => Outcome::Value(Value::Bool(left != right)),
            _ => Outcome::Unsupported(REASON_ILL_TYPED_EXPRESSION),
        },
        _ => Outcome::Unsupported(REASON_ILL_TYPED_EXPRESSION),
    }
}

/// Shared comparison projection for scalar widths whose remaining operators
/// are ill-typed on verified programs.
fn ordered(op: BinaryOp, less: bool, equal: bool) -> Outcome {
    let value = match op {
        BinaryOp::Eq => equal,
        BinaryOp::Ne => !equal,
        BinaryOp::Lt => less,
        BinaryOp::Le => less || equal,
        BinaryOp::Gt => !less && !equal,
        BinaryOp::Ge => !less,
        _ => return Outcome::Unsupported(REASON_ILL_TYPED_EXPRESSION),
    };
    Outcome::Value(Value::Bool(value))
}

/// IEEE-754 comparisons exactly as the interpreter evaluates them: unordered
/// operands compare false everywhere except `!=`.
fn float_ordered(op: BinaryOp, ordering: Option<std::cmp::Ordering>, equal: bool) -> Outcome {
    use std::cmp::Ordering;
    let value = match op {
        BinaryOp::Eq => equal,
        BinaryOp::Ne => !equal,
        BinaryOp::Lt => ordering == Some(Ordering::Less),
        BinaryOp::Le => matches!(ordering, Some(Ordering::Less) | Some(Ordering::Equal)),
        BinaryOp::Gt => ordering == Some(Ordering::Greater),
        BinaryOp::Ge => matches!(ordering, Some(Ordering::Greater) | Some(Ordering::Equal)),
        _ => return Outcome::Unsupported(REASON_ILL_TYPED_EXPRESSION),
    };
    Outcome::Value(Value::Bool(value))
}

fn checked_int(value: Option<i64>) -> Outcome {
    match value {
        Some(value) => Outcome::Value(Value::Int(value)),
        None => Outcome::Runtime(RuntimeReason::ArithmeticOverflow),
    }
}

fn checked_int32(value: Option<i32>) -> Outcome {
    match value {
        Some(value) => Outcome::Value(Value::Int32(value)),
        None => Outcome::Runtime(RuntimeReason::ArithmeticOverflow),
    }
}

fn checked_uint8(value: Option<u8>) -> Outcome {
    match value {
        Some(value) => Outcome::Value(Value::Uint8(value)),
        None => Outcome::Runtime(RuntimeReason::ArithmeticOverflow),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_temp(source: &str) -> crate::test_source::TempSource {
        crate::test_source::TempSource::write(source, "property-tests")
    }

    const VALID_SOURCE: &str = r#"
module test.probe;

@id("probe.ok")
fn ok(value: i64) -> bool
    ensures result == true
{
    true
}

@id("app.main")
fn main() -> i64
    ensures result == 1
{
    if ok(3) { 1 } else { 0 }
}
"#;

    #[test]
    fn options_reject_out_of_bounds_values() {
        assert!(PropertyTestOptions::new(0, 8, DEFAULT_MAX_BYTES, 1).is_err());
        assert!(PropertyTestOptions::new(MAX_CASES_LIMIT + 1, 8, DEFAULT_MAX_BYTES, 1).is_err());
        assert!(PropertyTestOptions::new(8, 0, DEFAULT_MAX_BYTES, 1).is_err());
        assert!(
            PropertyTestOptions::new(8, MAX_FUNCTIONS_LIMIT + 1, DEFAULT_MAX_BYTES, 1).is_err()
        );
        assert!(PropertyTestOptions::new(8, 8, 512, 1).is_err());
        assert!(PropertyTestOptions::new(8, 8, graph::MAX_AGENT_CONTEXT_BYTES + 1, 1).is_err());
        assert!(PropertyTestOptions::new(1, 1, graph::MIN_AGENT_CONTEXT_BYTES, u64::MAX).is_ok());
    }

    #[test]
    fn defaults_are_stable() {
        let options = PropertyTestOptions::default();
        assert_eq!(options.max_cases, 64);
        assert_eq!(options.max_functions, 64);
        assert_eq!(options.max_bytes, 64 * 1024);
        assert_eq!(options.seed, DEFAULT_SEED);
    }

    #[test]
    fn lattice_covers_boundaries_before_sampling() {
        let mut state = parameter_stream_seed(DEFAULT_SEED, 0, 0);
        assert_eq!(input_value(InputKind::Int, &mut state, 0), Value::Int(0));
        assert_eq!(
            input_value(InputKind::Int, &mut state, 7),
            Value::Int(i64::MIN)
        );
        assert_eq!(
            input_value(InputKind::Bool, &mut state, 0),
            Value::Bool(true)
        );
        assert_eq!(
            input_value(InputKind::Bool, &mut state, 1),
            Value::Bool(false)
        );
    }

    #[test]
    fn parse_errors_surface_as_diagnostics() {
        let path = write_temp("this is not semaprax");
        let outcome = generate(&path, &PropertyTestOptions::default());
        assert!(outcome.is_err());
    }

    #[test]
    fn verification_errors_fail_closed() {
        let source = r#"
module test.probe;

@id("probe.bad")
fn bad(value: i64) -> i64
    ensures result == missing
{
    value
}
"#;
        let path = write_temp(source);
        let outcome = generate(&path, &PropertyTestOptions::default());
        let errors = outcome.expect_err("verification errors must fail closed");
        assert!(errors.iter().any(|item| item.severity.is_error()));
    }

    #[test]
    fn drift_after_parse_fails_closed() {
        let path = write_temp(VALID_SOURCE);
        let mut mutate = |_phase: HookPhase, canonical: &Path| {
            let mut current = std::fs::read_to_string(canonical)?;
            current.push('\n');
            std::fs::write(canonical, current)
        };
        let outcome = generate_with_hook(&path, &PropertyTestOptions::default(), &mut mutate);
        assert!(outcome.is_err(), "drift after parse must reject the report");
    }

    #[test]
    fn clean_hooks_preserve_success() {
        let path = write_temp(VALID_SOURCE);
        let mut noop = |_phase, _canonical: &Path| Ok(());
        let outcome = generate_with_hook(&path, &PropertyTestOptions::default(), &mut noop);
        let report = outcome.expect("clean hooks must not interfere");
        assert!(report.contains(SCHEMA));
    }
}
