//! Text and list inputs: their generation, their evaluation by the reference
//! interpreter, and their reduction to a short failing input.

use super::*;
pub(super) mod scalar_list;
use crate::interpreter::property_case::{CaseArgument, CaseOutcome, Cases};
use crate::interpreter::ArgumentValue;
use crate::runtime_status::normalize_arithmetic;
use witness::Failure;

/// The reason of a case that made a loop `invariant` false.
pub(super) const LOOP_INVARIANT_VIOLATED: &str = "loop_invariant_violated";
/// A `forall` in an `ensures` was false at an index.
pub(super) const QUANTIFIER_VIOLATED: &str = "quantified_ensures_violated";

/// Characters or elements of the longest sampled input.
const MAX_ITEMS: u64 = 16;

/// Fixed texts. Case `n` pairs entry `n` with entry `n` of [`I64_LATTICE`]
/// (`0, 1, -1, 2, -2, 3`), so an index of 1, 2 and 3 falls inside a character
/// of two, three and four bytes.
const TEXTS: [&str; 12] = [
    "",
    "\u{e9}",
    "a",
    "\u{65e5}\u{672c}",
    " a ",
    "\u{1f600}a",
    "a,b,,c",
    "0",
    "-9223372036854775809",
    "\0\n\"\\",
    "e\u{301}\u{202e}",
    "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
];

const LISTS: [&[i64]; 12] = [
    &[],
    &[0],
    &[1],
    &[-1],
    &[1, 1],
    &[1, 2, 3],
    &[3, 2, 1],
    &[i64::MIN],
    &[i64::MAX],
    &[i64::MAX, 1],
    &[i64::MIN, -1],
    &[0; 16],
];

/// Few characters, so that sampled texts repeat and contain each other.
const ALPHABET: [char; 16] = [
    'a',
    'b',
    'a',
    'b',
    'A',
    '0',
    '1',
    '-',
    ' ',
    ',',
    '\n',
    '"',
    '\0',
    '\u{e9}',
    '\u{65e5}',
    '\u{1f600}',
];

/// Reasons of the scalar evaluator that text, a list, a `match`, `?` or a
/// variant in the body can cause.
const DATA_REASONS: [&str; 10] = [
    // The reference interpreter evaluates these; the scalar evaluator does not.
    REASON_MATCH_EXPRESSION,
    REASON_TRY_EXPRESSION,
    REASON_VARIANT_CONSTRUCTION,
    REASON_ILL_TYPED_EXPRESSION,
    REASON_UNRESOLVED_CALL,
    REASON_GENERIC_CALL,
    REASON_BYTE_DATA_EXPRESSION,
    REASON_UNSUPPORTED_PARAMETER_TYPE,
    REASON_UNSUPPORTED_RESULT_TYPE,
    REASON_DECREASES_CLAUSE,
];

/// Which evaluator computes the cases of the selected function.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) enum Route {
    /// The scalar evaluator only.
    #[default]
    Scalar,
    /// The scalar evaluator until it meets text or a list.
    Open,
    /// The reference interpreter.
    Interpreter,
    /// A checked caller constructs an optional input or discards a carrier result.
    Calling,
}

fn is_list(ty: &Type) -> bool {
    matches!(ty, Type::Named { name, arguments }
        if name == "Vec" && arguments.as_slice() == [Type::I64])
}

/// The kind of input that a parameter takes, if one is generated for it.
fn input_kind(param: &crate::ast::Param) -> Option<InputKind> {
    match (param.mode, &param.ty) {
        (ParamMode::Value | ParamMode::Own, Type::String) => Some(InputKind::Text),
        (ParamMode::Value, Type::Usize) => Some(InputKind::Usize),
        (ParamMode::Borrow, Type::Str) => Some(InputKind::Text),
        (ParamMode::Borrow, Type::Named { name, arguments })
            if name == "Vec" && arguments.as_slice() == [Type::String] =>
        {
            Some(InputKind::TextList)
        }
        (
            ParamMode::Value | ParamMode::Own | ParamMode::Borrow,
            Type::Named { name, arguments },
        ) if name == "Vec" && arguments.as_slice() == [Type::Bool] => Some(InputKind::BoolList),
        (
            ParamMode::Value | ParamMode::Own | ParamMode::Borrow,
            Type::Named { name, arguments },
        ) if name == "Vec"
            && arguments.len() == 1
            && scalar_list::kind(&arguments[0]).is_some() =>
        {
            Some(InputKind::ScalarList(
                scalar_list::kind(&arguments[0]).unwrap(),
            ))
        }
        (ParamMode::Value | ParamMode::Own | ParamMode::Borrow, ty) if is_list(ty) => {
            Some(InputKind::List)
        }
        (ParamMode::Value, ty) if is_admitted_scalar(ty) => Some(InputKind::of(ty)),
        _ => None,
    }
}

/// Whether an input is generated for `param`.
pub(super) fn generates(param: &crate::ast::Param) -> bool {
    input_kind(param).is_some()
}

fn takes_data(function: &Function) -> bool {
    function.params.iter().any(|param| {
        matches!(
            input_kind(param),
            Some(
                InputKind::Text
                    | InputKind::List
                    | InputKind::TextList
                    | InputKind::BoolList
                    | InputKind::ScalarList(_)
            )
        )
    })
}

fn signature_is_admitted(function: &Function) -> bool {
    let result = &function.return_type;
    function.type_parameters.is_empty()
        && function.effects.is_empty()
        && function.params.iter().all(|p| input_kind(p).is_some())
        && (is_admitted_scalar(result)
            || matches!(result, Type::Usize | Type::String)
            || is_list(result))
}

pub(super) fn parameter_type_text(param: &crate::ast::Param) -> String {
    let text = result_type_text(&param.ty);
    if param.mode == ParamMode::Borrow {
        return format!("borrow {text}");
    }
    text
}

pub(super) fn result_type_text(ty: &Type) -> String {
    let text = match ty {
        Type::Str => "str",
        Type::String => "string",
        Type::Usize => "usize",
        ty if is_list(ty) => "Vec<i64>",
        // A text list parameter or the `Result` or `Option` of a carrier call.
        Type::Named { .. } => return ty.to_string(),
        ty => scalar_type_text(ty),
    };
    text.to_owned()
}

impl Analyzer<'_> {
    /// The input of one parameter in one case.
    pub(super) fn input(
        &self,
        function: &Function,
        position: usize,
        stream: &mut u64,
        case_index: usize,
    ) -> (String, Value) {
        let param = &function.params[position];
        if let Some(shape) = self.calling.as_ref().and_then(|c| c.optional.as_ref()) {
            if position == shape.position() {
                return (param.name.clone(), shape.sample(stream, case_index));
            }
        }
        let kind = input_kind(param).expect("admitted property parameter");
        let sampled = case_index.checked_sub(kind.lattice_len());
        let stated = carrier::domain(function, &param.name);
        let value = match (input_value(kind, stream, case_index), stated) {
            // The function states where its inputs lie.
            (value, Some(bounds)) => carrier::place(value, bounds, sampled),
            // Beside text or a list an integer is often an index or a count, which
            // a full-range sample never hits.
            (Value::Int(n), None)
                if sampled.is_some() && case_index % 2 == 1 && takes_data(function) =>
            {
                Value::Int(n.rem_euclid(21) - 2)
            }
            (value, _) => value,
        };
        (param.name.clone(), value)
    }
}

pub(super) const fn text_lattice_len() -> usize {
    TEXTS.len()
}

pub(super) const fn size_lattice_len() -> usize {
    SIZES.len()
}

pub(super) const fn list_lattice_len() -> usize {
    LISTS.len()
}

/// Fixed sizes. Like [`I64_LATTICE`] they start with the smallest.
const SIZES: [u64; 7] = [0, 1, 2, 3, u64::MAX, u64::MAX - 1, u64::MAX - 2];

/// Draws one size. Every other sample is at most 18, because a size is mostly
/// an index or a count and a full-range sample never hits one.
pub(super) fn usize_value(state: &mut u64, case_index: usize) -> Value {
    if let Some(size) = SIZES.get(case_index) {
        return Value::Usize(*size);
    }
    let sample = splitmix64(state);
    Value::Usize(if case_index % 2 == 1 {
        sample % 19
    } else {
        sample
    })
}

pub(super) fn text_value(state: &mut u64, case_index: usize) -> Value {
    if let Some(text) = TEXTS.get(case_index) {
        return Value::Text((*text).into());
    }
    let length = splitmix64(state) % (MAX_ITEMS + 1);
    let text: String = (0..length)
        .map(|_| ALPHABET[(splitmix64(state) >> 60) as usize])
        .collect();
    Value::Text(text.into())
}

pub(super) fn list_value(state: &mut u64, case_index: usize) -> Value {
    if let Some(list) = LISTS.get(case_index) {
        return Value::List((*list).into());
    }
    let length = splitmix64(state) % (MAX_ITEMS + 1);
    Value::List(
        (0..length)
            .map(|_| {
                let sample = splitmix64(state);
                match sample >> 62 {
                    0 => sample as i64,
                    _ => (sample % 17) as i64 - 8,
                }
            })
            .collect(),
    )
}

pub(super) fn argument(value: &Value) -> Option<CaseArgument> {
    Some(CaseArgument::Ordinary(match value {
        Value::Int(value) => ArgumentValue::Int(*value),
        Value::Int32(value) => ArgumentValue::Int32(*value),
        Value::Uint8(value) => ArgumentValue::Uint8(*value),
        Value::Usize(value) => ArgumentValue::Usize(*value),
        Value::Char(value) => ArgumentValue::Char(*value),
        Value::Float32(value) => ArgumentValue::Float32(*value),
        Value::Float64(value) => ArgumentValue::Float64(*value),
        Value::Bool(value) => ArgumentValue::Bool(*value),
        Value::Text(value) => ArgumentValue::BorrowedStr(value.to_string()),
        Value::List(value) => ArgumentValue::ListI64(value.to_vec()),
        Value::TextList(value) => return Some(CaseArgument::TextList(value.clone())),
        Value::BoolList(value) => return Some(CaseArgument::BoolList(value.clone())),
        Value::ScalarList(value) => return Some(scalar_list::argument(value)),
        Value::Rendered(_) | Value::Optional(_) => return None,
    }))
}

pub(super) fn render_text(value: &str) -> String {
    ArgumentValue::BorrowedStr(value.to_owned()).render()
}

pub(super) fn render_list(value: &[i64]) -> String {
    ArgumentValue::ListI64(value.to_vec()).render()
}

/// What a false `requires` of `callee` says: a loop invariant is the clause of
/// the function that has the loop, not of one that it calls.
pub(super) fn refused_by(callee: &str) -> RuntimeReason {
    use crate::ast::quantifiers::{check, INVARIANT};
    // A false `forall` is the clause of the function that states it.
    match (crate::ast::loop_invariants::check(callee), check(callee)) {
        (Some(_), _) => RuntimeReason::Status(LOOP_INVARIANT_VIOLATED.into()),
        (None, Some(stated)) if stated.phase == INVARIANT => {
            RuntimeReason::Status(LOOP_INVARIANT_VIOLATED.into())
        }
        (None, Some(stated)) if stated.phase == "ensures" => {
            RuntimeReason::Status(QUANTIFIER_VIOLATED.into())
        }
        (None, Some(stated)) if stated.phase == "requires" => {
            RuntimeReason::QuantifiedRequires(stated.function.to_owned())
        }
        _ => RuntimeReason::CalleeRequiresViolated,
    }
}

/// Whether the false clause of `callee` is a `forall` in the `requires` of
/// the function `sampled`: then the input is none of that function.
fn filters(callee: &str, sampled: &str) -> bool {
    crate::ast::quantifiers::check(callee)
        .is_some_and(|stated| stated.phase == "requires" && stated.function == sampled)
}

fn runtime_reason(status: &crate::conformance::NormalizedStatus) -> RuntimeReason {
    use crate::cleanup_plan::StatusCase::*;
    for (cases, reason) in [
        (&[DivisionByZero][..], RuntimeReason::DivisionByZero),
        (&[RemainderByZero], RuntimeReason::RemainderByZero),
        (&[NegationOverflow], RuntimeReason::NegationOverflow),
        (
            &[
                AddOverflow,
                SubOverflow,
                MulOverflow,
                DivisionOverflow,
                RemainderOverflow,
            ],
            RuntimeReason::ArithmeticOverflow,
        ),
    ] {
        if cases
            .iter()
            .any(|case| normalize_arithmetic(*case) == *status)
        {
            return reason;
        }
    }
    RuntimeReason::Status(format!("{}/{}", status.domain_id(), status.code()).into())
}

impl<'a> Analyzer<'a> {
    /// Why no case of `function` can be computed, or `None` with the evaluator
    /// chosen.
    pub(super) fn admit(&mut self, function: &'a Function) -> Option<&'static str> {
        self.route = Route::Open;
        self.calling = None;
        match carrier::calling_program(self.program, function, self.source) {
            Ok(calling) => {
                self.calling = Some(calling);
                self.route = Route::Calling;
                return None;
            }
            Err(Some(reason)) => return Some(reason),
            Err(None) => {}
        }
        let mut reason = Self::admission(function)
            .or_else(|| self.scan_function_contracts_and_body(function))?;
        if self.use_interpreter(function, reason) {
            return None;
        }
        if signature_is_admitted(function) && Self::admission(function).is_some() {
            // The signature is not what stands in the way.
            reason = self
                .scan_function_contracts_and_body(function)
                .unwrap_or(REASON_UNSUPPORTED_CALLEE);
        }
        Some(reason)
    }

    /// Leave the scalar evaluator, which refused `function` for `reason`.
    fn use_interpreter(&mut self, function: &Function, reason: &'static str) -> bool {
        if self.route != Route::Open
            || !signature_is_admitted(function)
            || !(takes_data(function) || DATA_REASONS.contains(&reason))
        {
            return false;
        }
        let program = self.program;
        let admitted = self
            .cases
            .get_or_insert_with(|| Cases::new(program))
            .as_ref()
            .is_some_and(|cases| cases.admits(&function.stable_id));
        if admitted {
            self.route = Route::Interpreter;
        }
        admitted
    }

    /// The generator and reducer must agree even when an earlier predicate
    /// traps, a guard filters the input, or another clause fails first.
    pub(super) fn classify(&mut self, function: &Function, env: Environment) -> Case {
        let retry = match self.route {
            Route::Interpreter | Route::Calling => return self.interpret(function, &env),
            Route::Open => Some(env.clone()),
            Route::Scalar => None,
        };
        let case = self
            .checked_result(function, env)
            .map_or_else(|case| case, |_| Case::Passed);
        if let (Case::Unsupported(reason), Some(env)) = (&case, retry) {
            if self.use_interpreter(function, reason) {
                return self.interpret(function, &env);
            }
        }
        case
    }

    fn interpret(&mut self, function: &Function, env: &Environment) -> Case {
        let mut expanded;
        let env = if env
            .iter()
            .any(|(_, value)| matches!(value, Value::Optional(_)))
        {
            expanded = env
                .iter()
                .find_map(|(_, value)| match value {
                    Value::Optional(sample) => Some(sample.arguments()),
                    _ => None,
                })
                .expect("optional input exists");
            expanded.extend(env.iter().filter_map(|(name, value)| match value {
                Value::Optional(_) => None,
                value => Some((name.clone(), value.clone())),
            }));
            &expanded
        } else {
            env
        };
        let arguments: Option<Vec<_>> = env
            .iter()
            .map(|(name, value)| Some((name.clone(), argument(value)?)))
            .collect();
        let calling = self.route == Route::Calling;
        let (cases, entry) = if calling {
            (self.calling.as_ref().map(|c| &c.cases), carrier::CASE_ID)
        } else {
            (
                self.cases.as_ref().and_then(Option::as_ref),
                function.stable_id.as_str(),
            )
        };
        let (Some(arguments), Some(cases)) = (arguments, cases) else {
            return Case::Unsupported(REASON_UNSUPPORTED_CALLEE);
        };
        let fuel = self.limit.saturating_sub(self.steps);
        let (steps, outcome) = cases.run(entry, &arguments, fuel);
        self.steps += steps.max(1);
        if self.steps >= self.limit {
            return Case::Exhausted;
        }
        match outcome {
            CaseOutcome::Returned => Case::Passed,
            CaseOutcome::Filtered => Case::Filtered,
            CaseOutcome::Failed { clause, result } => {
                Case::Failed(clause, Value::Rendered(result.into()))
            }
            CaseOutcome::CalleeRequires(callee) if filters(&callee, &function.stable_id) => {
                Case::Filtered
            }
            CaseOutcome::CalleeRequires(callee) => Case::Runtime(refused_by(&callee)),
            // A false `forall` in an `ensures` is a false `ensures` of its
            // function for one index.
            CaseOutcome::CalleeEnsures {
                function: callee, ..
            } if crate::ast::quantifiers::check(&callee).is_some() => {
                Case::Runtime(refused_by(&callee))
            }
            // The generated function calls only the selected one.
            CaseOutcome::CalleeEnsures {
                function: callee,
                clause,
                result,
            } if calling && callee == function.stable_id => {
                Case::Failed(clause, Value::Rendered(result.into()))
            }
            CaseOutcome::CalleeEnsures {
                function, clause, ..
            } => {
                self.nested_failure.get_or_insert((function, clause));
                Case::Runtime(RuntimeReason::CalleeEnsuresViolated)
            }
            CaseOutcome::Status(status) => Case::Runtime(runtime_reason(&status)),
            CaseOutcome::DepthExceeded => Case::Runtime(RuntimeReason::CallDepthExceeded),
            CaseOutcome::Limit => Case::Runtime(RuntimeReason::CaseLimit),
            CaseOutcome::Measure(failure) => {
                self.measure_failure = Some(failure);
                Case::Runtime(RuntimeReason::MeasureNotDecreasing)
            }
            CaseOutcome::Refused => Case::Unsupported(REASON_UNSUPPORTED_CALLEE),
        }
    }
}

impl Value {
    /// Characters of a text, elements of a list, zero for any other value.
    fn items(&self) -> usize {
        match self {
            Value::Text(text) => text.chars().count(),
            Value::List(list) => list.len(),
            Value::TextList(list) => list.len(),
            Value::BoolList(list) => list.len(),
            Value::ScalarList(list) => list.words.len(),
            _ => 0,
        }
    }

    fn without(&self, start: usize, count: usize) -> Value {
        let kept = |index: usize| index < start || index >= start + count;
        match self {
            Value::Text(text) => Value::Text(
                text.chars()
                    .enumerate()
                    .filter(|(index, _)| kept(*index))
                    .map(|(_, character)| character)
                    .collect::<String>()
                    .into(),
            ),
            Value::List(list) => Value::List(
                list.iter()
                    .enumerate()
                    .filter(|(index, _)| kept(*index))
                    .map(|(_, item)| *item)
                    .collect(),
            ),
            Value::ScalarList(list) => Value::ScalarList(scalar_list::without(list, start, count)),
            Value::BoolList(list) => Value::BoolList(
                list.iter()
                    .enumerate()
                    .filter(|(index, _)| kept(*index))
                    .map(|(_, item)| *item)
                    .collect(),
            ),
            Value::TextList(list) => Value::TextList(
                list.iter()
                    .enumerate()
                    .filter(|(index, _)| kept(*index))
                    .map(|(_, item)| item.clone())
                    .collect(),
            ),
            other => other.clone(),
        }
    }

    /// Try `a` in a text, an empty string in a text list, or zero and smaller
    /// magnitudes in an integer list. `step` counts the attempts for one item.
    fn plainer(&self, index: usize, step: u32) -> Option<Value> {
        match self {
            Value::Text(text) => {
                let mut characters: Vec<char> = text.chars().collect();
                if step > 0 || characters[index] == 'a' {
                    return None;
                }
                characters[index] = 'a';
                Some(Value::Text(
                    characters.into_iter().collect::<String>().into(),
                ))
            }
            Value::List(list) => {
                let item = match step {
                    0 if list[index] == 0 => return None,
                    0 => 0,
                    _ => match witness::smaller(&Value::Int(list[index]), 64 - step)? {
                        Value::Int(item) => item,
                        _ => return None,
                    },
                };
                let mut items = list.to_vec();
                items[index] = item;
                Some(Value::List(items.into()))
            }
            Value::ScalarList(list) => {
                scalar_list::plainer(list, index, step).map(Value::ScalarList)
            }
            Value::BoolList(list) if step == 0 && list[index] => {
                let mut items = list.to_vec();
                items[index] = false;
                Some(Value::BoolList(items.into()))
            }
            Value::TextList(list) if step == 0 && !list[index].is_empty() => {
                let mut items = list.to_vec();
                items[index].clear();
                Some(Value::TextList(items.into()))
            }
            _ => None,
        }
    }
}

impl Failure {
    /// Reduce every text and list, then the scalars with `scalars`. With text
    /// or a list this repeats until nothing changes, because a shorter text
    /// may admit a smaller index and the reverse.
    pub(super) fn settle(
        &mut self,
        a: &mut Analyzer<'_>,
        f: &Function,
        cap: usize,
        scalars: impl Fn(&mut Self, &mut Analyzer<'_>, &Function, usize) -> &'static str,
    ) -> &'static str {
        loop {
            let before = self.accepted;
            for position in 0..self.arguments.len() {
                if let Err(stop) = self.shorten(a, f, cap, position) {
                    return stop;
                }
            }
            let stop = scalars(self, a, f, cap);
            if stop != "pass_complete" || !takes_data(f) || self.accepted == before {
                return stop;
            }
        }
    }

    /// Remove ever smaller runs, starting with everything, then make the items
    /// that must stay plainer.
    fn shorten(
        &mut self,
        a: &mut Analyzer<'_>,
        f: &Function,
        cap: usize,
        position: usize,
    ) -> Result<(), &'static str> {
        let mut size = self.arguments[position].1.items();
        while size > 0 {
            let mut start = 0;
            while start < self.arguments[position].1.items() {
                let next = self.arguments[position].1.without(start, size);
                if !self.probe(a, f, cap, position, next)? {
                    start += size;
                }
            }
            size /= 2;
        }
        for index in 0..self.arguments[position].1.items() {
            for step in 0..=64 {
                let Some(next) = self.arguments[position].1.plainer(index, step) else {
                    continue;
                };
                self.probe(a, f, cap, position, next)?;
            }
        }
        Ok(())
    }

    /// Keep `next` at `position` if the same clause still fails first.
    pub(super) fn probe(
        &mut self,
        a: &mut Analyzer<'_>,
        f: &Function,
        cap: usize,
        position: usize,
        next: Value,
    ) -> Result<bool, &'static str> {
        if self.probes == cap {
            return Err("probe_budget");
        }
        let mut candidate = self.arguments.clone();
        candidate[position].1 = next;
        self.probes += 1;
        match a.classify(f, candidate.clone()) {
            Case::Failed(index, value) if index == self.ordinal => {
                self.arguments = candidate;
                self.result = value;
                self.accepted += 1;
                Ok(true)
            }
            Case::Exhausted => Err("step_budget"),
            Case::Unsupported(_) => Err("unsupported"),
            _ => Ok(false),
        }
    }
}

/// Probes that a bulk report spends on one text or list counterexample.
const REPORT_PROBES: usize = 256;

/// The counterexample a bulk report shows: short for text and lists, the first
/// one found for scalars.
pub(super) fn reported(
    a: &mut Analyzer<'_>,
    f: &Function,
    env: Environment,
    result: Value,
    clause: usize,
) -> (Environment, Value) {
    let mut failure = Failure::new(env, result, clause);
    if takes_data(f) {
        failure.reduce(a, f, REPORT_PROBES);
    }
    (failure.arguments, failure.result)
}

/// A result of checked arithmetic, or the overflow.
pub(super) fn checked_int(value: Option<i64>) -> Outcome {
    match value {
        Some(value) => Outcome::Value(Value::Int(value)),
        None => Outcome::Runtime(RuntimeReason::ArithmeticOverflow),
    }
}

pub(super) fn checked_int32(value: Option<i32>) -> Outcome {
    match value {
        Some(value) => Outcome::Value(Value::Int32(value)),
        None => Outcome::Runtime(RuntimeReason::ArithmeticOverflow),
    }
}

pub(super) fn checked_uint8(value: Option<u8>) -> Outcome {
    match value {
        Some(value) => Outcome::Value(Value::Uint8(value)),
        None => Outcome::Runtime(RuntimeReason::ArithmeticOverflow),
    }
}
