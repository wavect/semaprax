//! Tests that declare the files, environment, stdin, arguments and time they read
//! (`docs/PROJECT-TEST-CASES-V1.md`, "Declared inputs").
//!
//! The declared answers are the whole world of the test. No provider here, and
//! no line of the generated C and no import of the generated WebAssembly, can
//! reach the operating system's files, environment, stdin or arguments. A path the test did not declare fails the
//! test by name, and writes are kept in memory for the `@expect_…` checks.

use std::collections::{BTreeMap, BTreeSet};

use crate::ast::{Function, Program, Span, TestInput, TestInputKind, Type};
use crate::diagnostic::Diagnostic;
use crate::filesystem_provider::{
    validate_path, FileFailure, FileProvider, MAX_FILE_BYTES, MAX_TOTAL_BYTES,
};
use crate::hir::{
    DeclarationId, ResolvedExpr, ResolvedExprKind, ResolvedHostCommandOperation as Operation,
    ResolvedProgram,
};
use crate::interpreter::effect_trace::{self, EffectTrace};
pub use crate::interpreter::private_deadline::{CaseBudget, CaseRun};
pub use crate::interpreter::source_command::CommandSteps;
use crate::interpreter::{evaluation_stack_bytes, FailureDetail, ResolvedEvaluationOutcome};

mod answers;
pub mod boundary;
mod calls;
#[cfg(unix)]
mod private_case;
mod recorded;
#[cfg(unix)]
pub use private_case::interpret_private;
mod witness;
pub use answers::MAX_RUNS;
use calls::CallRule;
pub use recorded::{case_from_recording, case_from_recording_with_clock_reads, RecordedRun};
pub use witness::{case_from_difference, WitnessCase};
pub mod effects;

/// The most files one test declares.
pub(crate) const MAX_FILES: usize = 64;
/// The most bytes of text one failure message shows.
const MAX_SHOWN_BYTES: usize = 256;

const ARGUMENTS: &str = crate::command_io_ops::ARGS_READ_EFFECT;
const STDIN: &str = crate::command_io_ops::STDIN_READ_EFFECT;
const STDOUT: &str = crate::command_io_ops::STDOUT_WRITE_EFFECT;
const STDERR: &str = crate::command_io_ops::STDERR_WRITE_EFFECT;
const ENVIRONMENT: &str = crate::environment_ops::EFFECT;
const FILE_READ: &str = crate::filesystem_ops::READ_EFFECT;
const FILE_WRITE: &str = crate::filesystem_ops::WRITE_EFFECT;
const CLOCK: &str = crate::clock_ops::EFFECT;
const EFFECTS: [&str; 7] = [
    ARGUMENTS,
    STDIN,
    STDOUT,
    STDERR,
    ENVIRONMENT,
    FILE_READ,
    FILE_WRITE,
];

/// The checked `@given_…` and `@expect_…` attributes of one function.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct DeclaredInputs {
    pub(crate) files: BTreeMap<String, String>,
    pub(crate) environment: BTreeMap<String, String>,
    pub(crate) stdin: Option<String>,
    pub(crate) arguments: Option<Vec<String>>,
    /// What `clock_read` returns, see [`Self::supply_clock`].
    pub(crate) clock_ms: Option<i64>,
    stdout: Option<String>,
    stderr: Option<String>,
    written: BTreeMap<String, String>,
    calls: Vec<CallRule>,
    /// The answers of each input that has several, one attribute for each
    /// answer. The fields above hold the first of them.
    choices: Vec<Vec<TestInput>>,
}

pub(crate) fn rule_error(span: Span, message: impl Into<String>) -> Diagnostic {
    Diagnostic::error("SPX-P131", message, span)
}

/// Only single-file tests can have a fixed clock. A runner and an
/// attribute cannot both select a time, even when their answers agree.
#[derive(Clone, Copy)]
pub(crate) enum TestClock {
    Declared,
    Runner(i64),
    Project,
}

impl DeclaredInputs {
    /// Check the attributes of `function` against its shape and its `uses`
    /// set. A function without attributes declares nothing, which is only
    /// sound while it reads nothing or the runner supplies its only input.
    pub(crate) fn of(function: &Function, clock: TestClock) -> Result<Self, Diagnostic> {
        let mut inputs = Self::default();
        let items = function
            .test_inputs()
            .map_or(&[][..], |declared| &declared.items);
        if !items.is_empty() && !is_case(function) {
            return Err(rule_error(
                function.name_span,
                "only a test function can declare inputs",
            )
            .with_help("a test is `fn test_<name>() -> i64` with an explicit `@id`"));
        }
        let uses = |effect: &str| function.effects.iter().any(|used| used == effect);
        if let TestClock::Runner(time) = clock {
            if uses(CLOCK) {
                inputs
                    .supply_clock(time)
                    .map_err(|message| rule_error(function.name_span, message))?;
            }
        }
        let mut given: Vec<Vec<TestInput>> = Vec::new();
        for item in items {
            let refuse = |message: String| Err(rule_error(item.span, message));
            let name = item.kind.name();
            if !item.kind.takes(item.values.len()) {
                return refuse(format!("write this attribute as `{}`", item.kind.shape()));
            }
            let needed: &[&str] = match item.kind {
                // A given file can also stand in the way of `file_write_new`.
                TestInputKind::GivenFile => &[FILE_READ, FILE_WRITE],
                TestInputKind::GivenEnv => &[ENVIRONMENT],
                TestInputKind::GivenStdin => &[STDIN],
                TestInputKind::GivenArgs => &[ARGUMENTS],
                TestInputKind::GivenClock => &[CLOCK],
                TestInputKind::ExpectStdout => &[STDOUT],
                TestInputKind::ExpectStderr => &[STDERR],
                TestInputKind::ExpectFile => &[FILE_WRITE],
                TestInputKind::ExpectCalled
                | TestInputKind::ExpectNotCalled
                | TestInputKind::ExpectFollowedBy
                | TestInputKind::ExpectCallCount => {
                    for call in calls::named(item) {
                        let effect = calls::effect(call)
                            .map_err(|message| rule_error(item.span, message))?;
                        if !uses(effect) {
                            return Err(rule_error(
                                item.span,
                                format!("`{call}` needs `{effect}` in the test's `uses`"),
                            )
                            .with_help(
                                "a test that lacks the effect cannot make the call; remove the expectation",
                            ));
                        }
                    }
                    match CallRule::of(item) {
                        Ok(rule) => inputs.calls.push(rule),
                        Err(message) => return refuse(message),
                    }
                    continue;
                }
            };
            if !needed.iter().any(|effect| uses(effect)) {
                return Err(rule_error(
                    item.span,
                    format!("`@{name}` needs `{}` in the test's `uses`", needed[0]),
                )
                .with_help("a declared input answers an effect the test names; it grants none"));
            }
            // The time is fixed across all combinations of other answers.
            if item.kind == TestInputKind::GivenClock {
                inputs
                    .declare_clock(clock, &item.values[0])
                    .map_err(|message| rule_error(item.span, message))?;
                continue;
            }
            let first = item.values.first().cloned().unwrap_or_default();
            let second = item.values.get(1).cloned().unwrap_or_default();
            let repeated = match item.kind {
                TestInputKind::GivenFile | TestInputKind::ExpectFile => {
                    if validate_path(first.as_bytes()).is_err() {
                        return refuse(format!(
                            "`{first}` is not a relative path of names separated by `/`"
                        ));
                    }
                    if item.values[1..]
                        .iter()
                        .any(|text| text.len() > MAX_FILE_BYTES)
                    {
                        return refuse(format!("a file holds at most {MAX_FILE_BYTES} bytes"));
                    }
                    item.kind == TestInputKind::ExpectFile
                        && inputs.written.insert(first, second).is_some()
                }
                TestInputKind::GivenEnv => {
                    if first.is_empty()
                        || first.contains(['=', '\0'])
                        || item.values[1..].iter().any(|value| value.contains('\0'))
                    {
                        return refuse(
                            "an environment name is not empty and has no `=`; neither it nor its value has a NUL"
                                .to_owned(),
                        );
                    }
                    false
                }
                TestInputKind::GivenArgs => {
                    if item.values.iter().any(|value| value.contains('\0')) {
                        return refuse("an argument has no NUL".to_owned());
                    }
                    false
                }
                TestInputKind::GivenStdin => false,
                TestInputKind::ExpectStdout => inputs.stdout.replace(first).is_some(),
                TestInputKind::ExpectStderr => inputs.stderr.replace(first).is_some(),
                TestInputKind::GivenClock
                | TestInputKind::ExpectCalled
                | TestInputKind::ExpectNotCalled
                | TestInputKind::ExpectFollowedBy
                | TestInputKind::ExpectCallCount => unreachable!("handled above"),
            };
            let earlier = given
                .iter()
                .position(|answers| answers::same_input(&answers[0], item));
            // Every further `@given_args` is one more answer.
            if repeated || (earlier.is_some() && item.kind != TestInputKind::GivenArgs) {
                return refuse(format!("this `@{name}` is declared twice"));
            }
            let new = match item.kind {
                TestInputKind::ExpectStdout
                | TestInputKind::ExpectStderr
                | TestInputKind::ExpectFile => continue,
                _ => answers::split(item),
            };
            let index = earlier.unwrap_or(given.len());
            if earlier.is_none() {
                given.push(Vec::new());
            }
            given[index].extend(new);
            let mut seen = BTreeSet::new();
            if !given[index]
                .iter()
                .all(|answer| seen.insert(&answer.values))
            {
                return refuse(format!("this `@{name}` gives one answer twice"));
            }
        }
        // The limits hold for the combination of the largest answers.
        let mut largest = inputs.clone();
        for answers in &given {
            largest.give(answers::largest(answers));
            inputs.give(&answers[0]);
        }
        largest.within_limits(function)?;
        given.retain(|answers| answers.len() > 1);
        inputs.choices = given;
        for (effect, declared, shape) in [
            (
                ARGUMENTS,
                inputs.arguments.is_some(),
                TestInputKind::GivenArgs,
            ),
            (STDIN, inputs.stdin.is_some(), TestInputKind::GivenStdin),
            (
                ENVIRONMENT,
                !inputs.environment.is_empty(),
                TestInputKind::GivenEnv,
            ),
            (CLOCK, inputs.clock_ms.is_some(), TestInputKind::GivenClock),
        ] {
            // A Project or main cannot resolve this by adding an attribute.
            // Keep the existing unsupported-effect diagnostic below.
            if effect == CLOCK && (matches!(clock, TestClock::Project) || !is_case(function)) {
                continue;
            }
            if uses(effect) && !declared {
                return Err(rule_error(
                    function.name_span,
                    format!(
                        "`{}` uses `{effect}` but declares no `@{}`",
                        function.name,
                        shape.name()
                    ),
                )
                .with_help(if is_case(function) && !function.explicit_id {
                    format!("write `@id(\"..\") {}` before `fn`", shape.shape())
                } else if is_case(function) {
                    format!("add `{}` below the test's `@id`", shape.shape())
                } else {
                    "only a `test_` function can declare inputs; move the check into one".to_owned()
                }));
            }
        }
        if let Some(other) = function.effects.iter().find(|effect| {
            !EFFECTS.contains(&effect.as_str()) && !(*effect == CLOCK && inputs.clock_ms.is_some())
        }) {
            return Err(rule_error(
                function.name_span,
                format!("a test cannot declare answers for `{other}`"),
            )
            .with_help(
                "declared inputs cover files, environment, stdin, arguments, stdout and stderr",
            ));
        }
        Ok(inputs)
    }

    /// Take one answer, in place of an earlier one for the same input.
    fn give(&mut self, answer: &TestInput) {
        match (answer.kind, answer.values.as_slice()) {
            (TestInputKind::GivenFile, [path, text]) => {
                self.files.insert(path.clone(), text.clone());
            }
            (TestInputKind::GivenEnv, [name, value]) => {
                self.environment.insert(name.clone(), value.clone());
            }
            (TestInputKind::GivenStdin, [text]) => self.stdin = Some(text.clone()),
            (TestInputKind::GivenArgs, values) => self.arguments = Some(values.to_vec()),
            _ => unreachable!("a checked attribute gives one answer"),
        }
    }

    fn declare_clock(&mut self, clock: TestClock, text: &str) -> Result<(), String> {
        match clock {
            TestClock::Project => {
                return Err("`@given_clock` is only for single-file tests".to_owned())
            }
            TestClock::Runner(_) => {
                return Err("`@given_clock` conflicts with the runner's fixed time".to_owned())
            }
            TestClock::Declared if self.clock_ms.is_some() => {
                return Err("`@given_clock` may appear only once".to_owned())
            }
            TestClock::Declared => {}
        }
        if text.is_empty()
            || (text.starts_with('0') && text.len() != 1)
            || !text.bytes().all(|b| b.is_ascii_digit())
        {
            return Err(
                "`@given_clock` takes decimal milliseconds without a sign or leading zeros"
                    .to_owned(),
            );
        }
        let time = text.parse::<i64>().map_err(|_| {
            format!(
                "the supplied time must be between 0 and {} milliseconds",
                crate::clock_ops::MAX_MS
            )
        })?;
        self.supply_clock(time)
    }

    /// Fix the time that `clock_read` returns in this test, in milliseconds
    /// since 1970. An attribute that declares the time calls this too.
    pub(crate) fn supply_clock(&mut self, time: i64) -> Result<(), String> {
        self.clock_ms = Some(crate::clock_ops::bounded(time)?);
        Ok(())
    }

    fn within_limits(&self, function: &Function) -> Result<(), Diagnostic> {
        let command_bytes = self.stdin.iter().map(String::len).sum::<usize>()
            + self
                .arguments
                .iter()
                .flatten()
                .map(String::len)
                .sum::<usize>()
            + self
                .environment
                .iter()
                .map(|(name, value)| name.len() + value.len())
                .sum::<usize>();
        let message = if self.files.len() > MAX_FILES
            || self.files.values().map(String::len).sum::<usize>() > MAX_TOTAL_BYTES
        {
            format!("a test declares at most {MAX_FILES} files and {MAX_TOTAL_BYTES} file bytes")
        } else if self.arguments.as_ref().map_or(0, Vec::len)
            > crate::command_io_ops::MAX_ARGUMENTS as usize
            || self.environment.len() > crate::environment_snapshot::MAX_ENVIRONMENT_ENTRIES
            || command_bytes > crate::command_io_ops::MAX_INPUT_BYTES as usize
        {
            format!(
                "a test declares at most {} arguments, {} environment variables, and {} bytes of arguments, environment and stdin together",
                crate::command_io_ops::MAX_ARGUMENTS,
                crate::environment_snapshot::MAX_ENVIRONMENT_ENTRIES,
                crate::command_io_ops::MAX_INPUT_BYTES
            )
        } else {
            return Ok(());
        };
        Err(rule_error(function.name_span, message))
    }
}

/// The shape of a named test case.
pub(crate) fn is_case(function: &Function) -> bool {
    function.name.starts_with(crate::project::TEST_CASE_PREFIX)
        && function.params.is_empty()
        && function.type_parameters.is_empty()
        && function.return_type == Type::I64
}

/// One run of a function on its declared inputs. A test whose inputs have
/// several answers has one run for each combination.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DeclaredTest {
    stable_id: String,
    name: String,
    inputs: DeclaredInputs,
    given: Vec<String>,
    combinations: usize,
}

impl DeclaredTest {
    pub fn stable_id(&self) -> &str {
        &self.stable_id
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    /// The same test, reported as `name`.
    pub(crate) fn named(mut self, name: String) -> Self {
        self.name = name;
        self
    }

    /// The answers of this run, as attributes, for the inputs that have
    /// several; empty when none has.
    pub fn given(&self) -> &[String] {
        &self.given
    }

    /// How many runs the declared answers ask for. The test is incomplete when
    /// this is above [`MAX_RUNS`].
    pub fn combinations(&self) -> usize {
        self.combinations
    }

    /// Whether the test expects host calls, which only [`interpret`] keeps.
    fn expects_calls(&self) -> bool {
        !self.inputs.calls.is_empty()
    }

    /// Whether `other` declares the same answers. Expectations may differ.
    pub fn same_inputs(&self, other: &Self) -> bool {
        let given = |test: &Self| {
            let inputs = test.inputs.clone();
            DeclaredInputs {
                stdout: None,
                stderr: None,
                written: BTreeMap::new(),
                calls: Vec::new(),
                ..inputs
            }
        };
        given(self) == given(other)
    }

    /// Why `run` fails this test; `None` when it passes.
    pub fn failure(&self, run: &TestRun) -> Option<String> {
        match &run.outcome {
            TestOutcome::Returned(0) => {}
            outcome => return Some(outcome.text()),
        }
        for (channel, expected, actual) in [
            ("stdout", &self.inputs.stdout, &run.stdout),
            ("stderr", &self.inputs.stderr, &run.stderr),
        ] {
            if let Some(expected) = expected {
                if expected.as_bytes() != actual.as_slice() {
                    return Some(format!(
                        "{channel} is {}, expected {}",
                        shown(actual),
                        shown(expected.as_bytes())
                    ));
                }
            }
        }
        for (path, expected) in &self.inputs.written {
            match run.files.get(path.as_bytes()) {
                None => return Some(format!("the test did not write `{path}`")),
                Some(actual) if actual.as_slice() != expected.as_bytes() => {
                    return Some(format!(
                        "the file `{path}` is {}, expected {}",
                        shown(actual),
                        shown(expected.as_bytes())
                    ))
                }
                Some(_) => {}
            }
        }
        if run.more_calls {
            return Some(format!(
                "the test made more host calls than are kept, {} here, so its expected calls cannot be checked",
                run.calls.len()
            ));
        }
        self.inputs
            .calls
            .iter()
            .find_map(|rule| rule.failure(&run.calls))
    }
}

/// `text` cut after [`MAX_SHOWN_BYTES`].
pub fn shortened(text: &str) -> String {
    let mut end = text.len().min(MAX_SHOWN_BYTES);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    let more = if end < text.len() { "…" } else { "" };
    format!("{}{more}", &text[..end])
}

/// Bytes as one quoted, escaped and bounded line.
fn shown(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes);
    let mut end = text.len().min(MAX_SHOWN_BYTES);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    let more = if end < text.len() {
        format!("… ({} bytes)", bytes.len())
    } else {
        String::new()
    };
    format!("{:?}{more}", &text[..end])
}

/// What a test run did. Output and files are empty unless the test returned.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TestRun {
    pub outcome: TestOutcome,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    /// The files the test wrote, by path.
    pub files: BTreeMap<Vec<u8>, Vec<u8>>,
    /// The host calls in order, each a name and for a file operation its path.
    /// Kept only for a test that expects calls.
    pub calls: Vec<String>,
    /// The test made further host calls, which are not in `calls`.
    pub more_calls: bool,
    /// The failing expression or contract, from the interpreter.
    pub detail: Option<FailureDetail>,
    /// What a test that failed before its end had printed, as one line.
    pub unpublished: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum TestOutcome {
    Returned(i64),
    /// The test read this path without declaring it.
    Undeclared(String),
    LanguageFailure {
        domain: String,
        code: u32,
    },
    FuelExhausted,
    CallDepthExceeded,
    /// The compiled test ended without a report.
    Stopped(String),
}

impl TestOutcome {
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Returned(_) => "returned",
            Self::Undeclared(_) => "undeclared_read",
            Self::LanguageFailure { .. } => "language_failure",
            Self::FuelExhausted => "fuel_exhausted",
            Self::CallDepthExceeded => "call_depth_exceeded",
            Self::Stopped(_) => "stopped",
        }
    }

    fn text(&self) -> String {
        match self {
            Self::Returned(value) => format!("returned {value}"),
            Self::Undeclared(path) => format!(
                "read the undeclared file {path:?}; add `@given_file({path:?}, \"…\")` to the test"
            ),
            Self::LanguageFailure { domain, code } => {
                format!("failed with `{domain}` status {code}")
            }
            Self::FuelExhausted => "exceeded its step budget".to_owned(),
            Self::CallDepthExceeded => "exceeded the call-depth bound".to_owned(),
            Self::Stopped(detail) => format!("the compiled test stopped: {detail}"),
        }
    }
}

/// Whether any function of `program` declares inputs.
pub fn declares(program: &Program) -> bool {
    program
        .functions
        .iter()
        .any(|function| function.test_inputs().is_some())
}

/// The `test_` cases of `program`, after its `main` when `with_main`.
///
/// A test that uses `clock.read` must declare one fixed `@given_clock`.
pub fn tests(program: &Program, with_main: bool) -> Result<Vec<DeclaredTest>, Vec<Diagnostic>> {
    select(program, with_main, TestClock::Declared)
}

/// [`tests`] at a fixed time: `clock_read` returns `clock_ms`, milliseconds
/// since 1970, in every test that uses `clock.read`, on both engines. The
/// real clock is never read. An explicit `@given_clock` conflicts with this input.
pub fn tests_at(
    program: &Program,
    with_main: bool,
    clock_ms: i64,
) -> Result<Vec<DeclaredTest>, Vec<Diagnostic>> {
    select(program, with_main, TestClock::Runner(clock_ms))
}

pub(crate) fn select(
    program: &Program,
    with_main: bool,
    clock: TestClock,
) -> Result<Vec<DeclaredTest>, Vec<Diagnostic>> {
    let main = program
        .functions
        .iter()
        .filter(|function| with_main && function.name == "main");
    let cases = program.functions.iter().filter(|item| is_case(item));
    tests_of(main.chain(cases), &program.path, clock)
}

/// The runs of `functions`, each a case or a `main`, of the file `path`.
pub(crate) fn tests_of<'a>(
    functions: impl Iterator<Item = &'a Function>,
    path: &str,
    clock: TestClock,
) -> Result<Vec<DeclaredTest>, Vec<Diagnostic>> {
    let mut errors = Vec::new();
    let mut tests = Vec::new();
    for function in functions {
        match DeclaredInputs::of(function, clock) {
            Ok(inputs) => {
                let (runs, combinations) = answers::runs(inputs);
                tests.extend(runs.into_iter().map(|run| DeclaredTest {
                    stable_id: function.stable_id.clone(),
                    name: function.name.clone(),
                    inputs: run.inputs,
                    given: run.given,
                    combinations,
                }));
            }
            Err(error) => errors.push(error.at_path(path)),
        }
    }
    if errors.is_empty() {
        Ok(tests)
    } else {
        Err(errors)
    }
}

/// Refuse what the declared answers cannot serve, on every engine alike. The
/// result is whether any function reads the clock.
fn admit(program: &ResolvedProgram) -> Result<bool, Diagnostic> {
    let mut reads_clock = false;
    crate::hir::validate(program)?;
    if !program.interfaces.is_empty() {
        return Err(unsupported("interfaces and imports"));
    }
    let instances = program.function_instances.iter().map(|item| &item.function);
    for function in program.functions.iter().chain(instances) {
        let mut pending: Vec<&ResolvedExpr> = vec![&function.body];
        pending.extend(function.requires.iter().chain(&function.ensures));
        while let Some(expression) = pending.pop() {
            if let ResolvedExprKind::HostCommandCall(call) = &expression.kind {
                reads_clock |= call.operation == Operation::ClockRead;
                if !matches!(
                    call.operation,
                    Operation::ArgsLen
                        | Operation::ClockRead
                        | Operation::ArgUtf8
                        | Operation::StdinRead
                        | Operation::StdoutAppend
                        | Operation::StderrWrite
                        | Operation::StderrAppend
                        | Operation::EnvLen
                        | Operation::EnvNameUtf8
                        | Operation::EnvValueUtf8
                        | Operation::FileRead
                        | Operation::FileWriteNew
                        | Operation::FileWriteAtomic
                ) {
                    return Err(unsupported(&format!(
                        "`{}` in `{}`",
                        crate::command_io_ops::name(call.operation),
                        function.id
                    )));
                }
            }
            crate::hir::push_resolved_expression_children_in_authored_order(
                expression,
                &mut pending,
            );
        }
    }
    Ok(reads_clock)
}

/// Refuse a program with an operation that could block outside the evaluator,
/// where a [`CaseBudget`] cannot stop it. Every operation that remains is
/// answered from memory. [`interpret`] refuses the same programs, one by one.
pub fn refuse_blocking(program: &ResolvedProgram) -> Result<(), Diagnostic> {
    admit(program).map(|_| ())
}

fn unsupported(what: &str) -> Diagnostic {
    Diagnostic::io("SPX-F118", format!("declared test inputs do not cover {what}")).with_help(
        "test the functions that use it in another file or Project; declared inputs answer `file_read`, `file_read_text`, `file_write_new`, `file_write_atomic`, `args_len`, `arg_utf8`, `stdin_read`, the environment reads, and stdout and stderr writes",
    )
}

/// The declared files and what the test wrote. It never opens a real file.
struct DeclaredFiles {
    files: BTreeMap<Vec<u8>, Vec<u8>>,
    written: BTreeSet<Vec<u8>>,
    /// A path declared to have no file.
    missing: Option<Vec<u8>>,
    undeclared: Option<Vec<u8>>,
}

impl DeclaredFiles {
    fn write(&mut self, path: &[u8], data: &[u8]) -> Result<usize, FileFailure> {
        let replaced = self.files.get(path).map_or(0, Vec::len);
        let total = self.files.values().map(Vec::len).sum::<usize>() - replaced + data.len();
        if data.len() > MAX_FILE_BYTES || total > MAX_TOTAL_BYTES {
            return Err(FileFailure::CapacityExceeded);
        }
        self.files.insert(path.to_vec(), data.to_vec());
        self.written.insert(path.to_vec());
        Ok(data.len())
    }
}

impl FileProvider for DeclaredFiles {
    fn is_isolated_fixture(&self) -> bool {
        true
    }
    fn read(&mut self, path: &[u8], max: usize) -> Result<Vec<u8>, FileFailure> {
        let Some(bytes) = self.files.get(path) else {
            if self.missing.as_deref() != Some(path) {
                self.undeclared = Some(path.to_vec());
            }
            return Err(FileFailure::NotFound);
        };
        if bytes.len() > max {
            return Err(FileFailure::CapacityExceeded);
        }
        Ok(bytes.clone())
    }

    fn write_new(&mut self, path: &[u8], data: &[u8]) -> Result<usize, FileFailure> {
        if self.files.contains_key(path) {
            return Err(FileFailure::AlreadyExists);
        }
        self.write(path, data)
    }

    fn write_atomic(&mut self, path: &[u8], data: &[u8]) -> Result<usize, FileFailure> {
        self.write(path, data)
    }
}

/// Run `test` on the reference interpreter.
pub fn interpret(
    program: &ResolvedProgram,
    test: &DeclaredTest,
    steps: CommandSteps,
) -> Result<TestRun, Vec<Diagnostic>> {
    interpret_with(program, test, steps, false).map(|(run, _)| run)
}

/// What the interpreter counted in one run, and the status of its failure.
pub(crate) struct Measured {
    pub(crate) steps_used: usize,
    pub(crate) max_steps: usize,
    pub(crate) status: Option<crate::conformance::NormalizedStatus>,
}

/// [`interpret`], also returning what a report of selected cases states.
pub(crate) fn interpret_measured(
    program: &ResolvedProgram,
    test: &DeclaredTest,
    steps: CommandSteps,
) -> Result<(TestRun, Measured), Vec<Diagnostic>> {
    interpret_all(program, test, steps, false).map(|(run, _, measured)| (run, measured))
}

/// [`interpret`], also returning the effect calls when `traced`.
fn interpret_with(
    program: &ResolvedProgram,
    test: &DeclaredTest,
    steps: CommandSteps,
    traced: bool,
) -> Result<(TestRun, EffectTrace), Vec<Diagnostic>> {
    interpret_all(program, test, steps, traced).map(|(run, trace, _)| (run, trace))
}

fn interpret_all(
    program: &ResolvedProgram,
    test: &DeclaredTest,
    steps: CommandSteps,
    traced: bool,
) -> Result<(TestRun, EffectTrace, Measured), Vec<Diagnostic>> {
    let expects = test.expects_calls();
    let (mut run, trace, measured) = evaluate_measured(
        program,
        &test.stable_id,
        Answers::of(&test.inputs),
        steps,
        traced || expects,
    )?;
    if expects {
        run.calls = trace
            .calls
            .iter()
            .enumerate()
            .map(|(index, call)| calls::describe(call, trace.read_empty(index), &test.inputs.calls))
            .collect();
        run.more_calls = trace.truncated;
    }
    Ok((run, trace, measured))
}

/// The answers of one run as the bytes a host gives. Unlike the attributes,
/// they need not be UTF-8.
#[derive(Clone)]
struct Answers {
    files: BTreeMap<Vec<u8>, Vec<u8>>,
    /// A declared path that has no file in this run.
    missing: Option<Vec<u8>>,
    environment: BTreeMap<String, String>,
    stdin: Vec<u8>,
    arguments: Vec<Vec<u8>>,
    clock_ms: Option<i64>,
}

impl Answers {
    fn of(inputs: &DeclaredInputs) -> Self {
        let bytes = |text: &String| text.clone().into_bytes();
        Self {
            files: inputs
                .files
                .iter()
                .map(|(path, text)| (bytes(path), bytes(text)))
                .collect(),
            missing: None,
            environment: inputs.environment.clone(),
            stdin: inputs.stdin.iter().flat_map(bytes).collect(),
            arguments: inputs.arguments.iter().flatten().map(bytes).collect(),
            clock_ms: inputs.clock_ms,
        }
    }
}

/// Run the test `stable_id` on `answers`.
fn evaluate(
    program: &ResolvedProgram,
    stable_id: &str,
    answers: Answers,
    steps: CommandSteps,
    traced: bool,
) -> Result<(TestRun, EffectTrace), Vec<Diagnostic>> {
    evaluate_measured(program, stable_id, answers, steps, traced)
        .map(|(run, trace, _)| (run, trace))
}

fn evaluate_measured(
    program: &ResolvedProgram,
    stable_id: &str,
    answers: Answers,
    steps: CommandSteps,
    traced: bool,
) -> Result<(TestRun, EffectTrace, Measured), Vec<Diagnostic>> {
    admit(program).map_err(|error| vec![error])?;
    let environment = answers.environment.into_iter().collect();
    let environment = crate::environment_snapshot::EnvironmentSnapshot::from_entries(environment)
        .map_err(|error| vec![guard(format!("declared environment: {error:?}"))])?;
    let mut files = DeclaredFiles {
        files: answers.files,
        written: BTreeSet::new(),
        missing: answers.missing,
        undeclared: None,
    };
    // The record of an observing caller is per thread.
    let observed = crate::interpreter::observation::current();
    let deadline = crate::interpreter::private_deadline::current();
    let (settled, trace) = std::thread::scope(|scope| {
        std::thread::Builder::new()
            .name("semaprax-declared-test".to_owned())
            .stack_size(evaluation_stack_bytes())
            .spawn_scoped(scope, || {
                crate::interpreter::observation::adopt(observed);
                crate::interpreter::private_deadline::adopt(deadline);
                let run = || {
                    crate::interpreter::source_command::evaluate_declared_inputs(
                        program,
                        stable_id,
                        &answers.arguments,
                        &answers.stdin,
                        Some(environment),
                        &mut files,
                        answers.clock_ms,
                        steps,
                    )
                };
                let (settled, trace) = if traced {
                    effect_trace::observe(run)
                } else {
                    (run(), EffectTrace::default())
                };
                settled.map(|settled| (settled, trace))
            })
            .map_err(|error| vec![guard(format!("cannot start the test thread: {error}"))])?
            .join()
            .map_err(|_| vec![guard("the test thread panicked".to_owned())])?
    })?;
    let measured = Measured {
        steps_used: settled.evaluation.steps_used,
        max_steps: settled.evaluation.max_steps,
        status: match &settled.evaluation.outcome {
            ResolvedEvaluationOutcome::LanguageFailure(status) => Some(status.clone()),
            _ => None,
        },
    };
    let outcome = match settled.evaluation.outcome {
        ResolvedEvaluationOutcome::ReturnedI64(value) => TestOutcome::Returned(value),
        ResolvedEvaluationOutcome::LanguageFailure(status) => match &files.undeclared {
            Some(path) => TestOutcome::Undeclared(String::from_utf8_lossy(path).into_owned()),
            None => TestOutcome::LanguageFailure {
                domain: status.domain_id().to_owned(),
                code: status.code(),
            },
        },
        ResolvedEvaluationOutcome::FuelExhausted => TestOutcome::FuelExhausted,
        ResolvedEvaluationOutcome::CallDepthExceeded => TestOutcome::CallDepthExceeded,
        ResolvedEvaluationOutcome::GuardError(detail) => return Err(vec![guard(detail)]),
    };
    let returned = matches!(outcome, TestOutcome::Returned(_));
    let DeclaredFiles {
        mut files, written, ..
    } = files;
    files.retain(|path, _| returned && written.contains(path));
    let run = TestRun {
        outcome,
        stdout: settled.stdout,
        stderr: settled.stderr,
        files,
        calls: Vec::new(),
        more_calls: false,
        detail: settled.evaluation.failure,
        unpublished: settled.output_note,
    };
    Ok((run, trace, measured))
}

fn guard(message: String) -> Diagnostic {
    Diagnostic::io("SPX-F105", message)
}

fn identity(program: &ResolvedProgram, test: &DeclaredTest) -> Result<DeclarationId, Diagnostic> {
    let mut functions = program.functions.iter().map(|function| &function.id);
    functions
        .find(|id| id.as_str() == test.stable_id)
        .cloned()
        .ok_or_else(|| guard(format!("test `{}` is not in the program", test.stable_id)))
}

/// Compiled tests report no host calls.
fn refuse_call_expectations(test: &DeclaredTest) -> Result<(), Diagnostic> {
    if !test.expects_calls() {
        return Ok(());
    }
    Err(Diagnostic::io(
        "SPX-F118",
        format!(
            "`{}` expects host calls, which only the interpreter lists",
            test.stable_id
        ),
    )
    .with_help("run these tests without `--target`, or move the expectations into another file"))
}

/// Emit a Core Wasm module that runs `test` on its declared inputs, which are
/// its data segments. [`wasm_runner`] prints the report [`compiled_run`] reads.
pub fn emit_wasm(program: &ResolvedProgram, test: &DeclaredTest) -> Result<Vec<u8>, Diagnostic> {
    refuse_call_expectations(test)?;
    // The module holds every function, also those no test calls, and has none
    // that gives the time.
    if admit(program)? {
        return Err(Diagnostic::io(
            "SPX-F118",
            "`semaprax test --target wasm` does not cover `clock_read`",
        )
        .with_help("run these tests with `--target native` or on the interpreter"));
    }
    let id = identity(program, test)?;
    // The lowering reserves its scratch locals by permit.
    let mut program = program.clone();
    program.permits = EFFECTS.map(str::to_owned).to_vec();
    program.permits.sort();
    crate::wasm::emit_declared_test(&program, &id, &test.inputs)
}

/// The JavaScript that runs a module from [`emit_wasm`]. It takes the module's
/// path as its argument. The byte, text and collection runtime is the browser
/// package's; the runner has no import for a host input.
pub fn wasm_runner() -> String {
    crate::wasm::declared_io::runner()
}

/// Emit a program whose `main` runs `test` on its declared inputs and prints
/// the report [`compiled_run`] reads.
pub fn emit_native(program: &ResolvedProgram, test: &DeclaredTest) -> Result<String, Diagnostic> {
    admit(program)?;
    refuse_call_expectations(test)?;
    let id = identity(program, test)?;
    let mut program = std::borrow::Cow::Borrowed(program);
    if program.entrypoint != id {
        program.to_mut().entrypoint = id;
    }
    crate::codegen::emit_hir_c_with_declared_inputs(&program, &test.inputs)
}

/// Read the report of a test from [`emit_native`] or [`emit_wasm`]. `ending` describes how
/// the process ended when it printed no complete report.
pub fn compiled_run(report: &[u8], ending: &str) -> TestRun {
    parse_report(report).unwrap_or_else(|| TestRun {
        outcome: TestOutcome::Stopped(ending.to_owned()),
        stdout: Vec::new(),
        stderr: Vec::new(),
        files: BTreeMap::new(),
        calls: Vec::new(),
        more_calls: false,
        detail: None,
        unpublished: None,
    })
}

fn parse_report(report: &[u8]) -> Option<TestRun> {
    let mut outcome = None;
    let (mut stdout, mut stderr, mut files) = (Vec::new(), Vec::new(), BTreeMap::new());
    let mut ended = false;
    for line in std::str::from_utf8(report).ok()?.lines() {
        if ended {
            return None;
        }
        let words: Vec<&str> = line.split(' ').collect();
        match words.as_slice() {
            ["returned", value] => outcome = Some(TestOutcome::Returned(value.parse().ok()?)),
            ["undeclared", path] => {
                outcome = Some(TestOutcome::Undeclared(
                    String::from_utf8_lossy(&hex(path)?).into_owned(),
                ))
            }
            // Wasm gives the statuses of its globals, then of the call depth.
            ["status", numbers @ ..] => {
                let numbers: Vec<i32> = numbers.iter().flat_map(|text| text.parse()).collect();
                let [status, depth, markers @ ..] = numbers.as_slice() else {
                    return None;
                };
                let markers = <[i32; 4]>::try_from(markers).ok()?.map(|code| code as u32);
                outcome = Some(if *depth != 0 {
                    TestOutcome::CallDepthExceeded
                } else {
                    let (domain, code) = crate::wasm::declared_io::failure(*status, markers)?;
                    TestOutcome::LanguageFailure {
                        domain: domain.to_owned(),
                        code,
                    }
                })
            }
            // Native reports the call depth as a status, the interpreter apart.
            ["failed", crate::codegen::CALL_DEPTH_STATUS_DOMAIN, "1"] => {
                outcome = Some(TestOutcome::CallDepthExceeded)
            }
            ["failed", domain, code] => {
                outcome = Some(TestOutcome::LanguageFailure {
                    domain: (*domain).to_owned(),
                    code: code.parse().ok()?,
                })
            }
            ["stdout", bytes] => stdout = hex(bytes)?,
            ["stderr", bytes] => stderr = hex(bytes)?,
            ["file", path, bytes] => {
                files.insert(hex(path)?, hex(bytes)?);
            }
            ["end"] => ended = true,
            _ => return None,
        }
    }
    if !ended {
        return None;
    }
    let outcome = outcome?;
    let mut unpublished = None;
    if !matches!(outcome, TestOutcome::Returned(_)) {
        unpublished = crate::source_command::unpublished_output(&stdout, &stderr);
        stdout.clear();
        stderr.clear();
    }
    Some(TestRun {
        outcome,
        stdout,
        stderr,
        files,
        calls: Vec::new(),
        more_calls: false,
        detail: None,
        unpublished,
    })
}

/// Bytes written as `x` and two lowercase digits each.
fn hex(text: &str) -> Option<Vec<u8>> {
    let digits = text.strip_prefix('x')?.as_bytes();
    if digits.len() % 2 != 0 {
        return None;
    }
    digits
        .chunks(2)
        .map(|pair| {
            let digit = |byte: u8| char::from(byte).to_digit(16);
            Some((digit(pair[0])? * 16 + digit(pair[1])?) as u8)
        })
        .collect()
}
