//! A test case from a difference between two versions of a program
//! (`docs/PROJECT-TEST-CASES-V1.md`, "Keep a witness as a test").
//!
//! The case repeats one run of an existing test on its declared inputs and
//! states one thing the first version did and the second does not. It is
//! returned only after it passed in the first version and failed in the second.

use std::path::Path;

use super::calls::{self, CallRule};
use super::recorded::{is_test_name, render};
use super::{interpret, interpret_with, DeclaredTest, TestOutcome, TestRun};
use crate::ast::{Function, Program, Span, TestInput, TestInputKind};
use crate::diagnostic::Diagnostic;
use crate::hir::ResolvedProgram;
use crate::interpreter::source_command::CommandSteps;

/// Which run of which test becomes a case, and its name.
#[derive(Clone, Copy, Debug)]
pub struct WitnessCase<'a> {
    pub stable_id: &'a str,
    /// The run of a test whose inputs have several answers, from one.
    pub run: usize,
    /// `None` names it after the test: `test_<name>_witness`.
    pub name: Option<&'a str>,
}

struct Version {
    program: Program,
    resolved: ResolvedProgram,
    test: DeclaredTest,
}

/// What a version did: its run and the names of its calls in order.
struct Seen {
    run: TestRun,
    calls: Vec<String>,
}

/// The case in canonical text, to append to either source.
pub fn case_from_difference(
    before: (&str, &Path),
    after: (&str, &Path),
    wanted: WitnessCase<'_>,
    steps: CommandSteps,
) -> Result<String, Vec<Diagnostic>> {
    let old = version(before, wanted.stable_id, wanted.run)?;
    let new = version(after, wanted.stable_id, wanted.run)?;
    if !old.test.same_inputs(&new.test) {
        return Err(refused("the second version declares other inputs"));
    }
    let (was, is) = (seen(&old, steps)?, seen(&new, steps)?);
    let TestOutcome::Returned(returned) = was.run.outcome else {
        return Err(refused(
            "the first version did not return, and a test passes only by returning",
        ));
    };
    if !matches!(
        is.run.outcome,
        TestOutcome::Returned(_) | TestOutcome::LanguageFailure { .. }
    ) {
        return Err(refused("the second version did not finish the run"));
    }
    let case = named(&old, wanted.stable_id)?;
    let expected = expectation(&was, &is, case.name_span)?;

    let name = match wanted.name {
        Some(name) => name.to_owned(),
        None => format!("{}_witness", case.name),
    };
    if !is_test_name(&name) {
        return Err(refused(format!(
            "`{name}` is not `test_` and then letters, digits or `_`"
        )));
    }
    let id = match case.stable_id.rsplit_once('.') {
        Some((scope, _)) => format!("{scope}.{name}"),
        None => name.clone(),
    };
    let taken = |version: &Version| {
        let mut functions = version.program.functions.iter();
        functions.any(|function| function.name == name || function.stable_id == id)
    };
    if taken(&old) || taken(&new) {
        return Err(refused(format!(
            "a file already has a function `{name}`; choose another name with --name"
        )));
    }
    let mut items = inputs(&old.test, case.name_span);
    items.extend(expected);
    let body = match returned {
        0 => format!("{}()", case.name),
        other => format!("if {}() == {other} {{ 0 }} else {{ 1 }}", case.name),
    };
    let text = render(&id, &name, &items, &case.effects, &body);

    // The case is only text until both versions judged it.
    if let Some(failure) = judge(before, &text, &id, steps)? {
        return Err(refused(format!(
            "the first version does not pass it: {failure}"
        )));
    }
    if judge(after, &text, &id, steps)?.is_none() {
        return Err(refused("the second version passes it"));
    }
    Ok(text)
}

fn refused(message: impl std::fmt::Display) -> Vec<Diagnostic> {
    vec![Diagnostic::io(
        "SPX-F118",
        format!("no test case can state this difference: {message}"),
    )]
}

fn version(
    (source, path): (&str, &Path),
    id: &str,
    run: usize,
) -> Result<Version, Vec<Diagnostic>> {
    let program = crate::check(source, path)?;
    let resolved = crate::hir::resolve(&program)?;
    let mut runs = super::tests(&program, false)?
        .into_iter()
        .filter(|test| test.stable_id() == id);
    let test = run
        .checked_sub(1)
        .and_then(|index| runs.nth(index))
        .ok_or_else(|| {
            refused(format!(
                "`{}` has no run {run} of a test `{id}`",
                path.display()
            ))
        })?;
    Ok(Version {
        program,
        resolved,
        test,
    })
}

fn named<'a>(version: &'a Version, id: &str) -> Result<&'a Function, Vec<Diagnostic>> {
    let mut functions = version.program.functions.iter();
    functions
        .find(|function| function.stable_id == id)
        .ok_or_else(|| refused(format!("the file has no function `{id}`")))
}

fn seen(version: &Version, steps: CommandSteps) -> Result<Seen, Vec<Diagnostic>> {
    let (run, trace) = interpret_with(&version.resolved, &version.test, steps, true)?;
    if trace.truncated {
        return Err(refused("a version made more effect calls than are kept"));
    }
    let calls = trace.calls.iter().map(calls::made).collect();
    Ok(Seen { run, calls })
}

/// One thing that holds for `was` and not for `is`, the plainest first. Empty
/// when the result alone differs.
fn expectation(was: &Seen, is: &Seen, span: Span) -> Result<Option<TestInput>, Vec<Diagnostic>> {
    if was.run.outcome != is.run.outcome {
        return Ok(None);
    }
    let item = |kind, values: Vec<String>| TestInput { kind, values, span };
    let text = |bytes: &[u8]| String::from_utf8(bytes.to_vec()).ok();
    for (kind, old, new) in [
        (TestInputKind::ExpectStdout, &was.run.stdout, &is.run.stdout),
        (TestInputKind::ExpectStderr, &was.run.stderr, &is.run.stderr),
    ] {
        if let Some(old) = text(old).filter(|old| old.as_bytes() != new.as_slice()) {
            return Ok(Some(item(kind, vec![old])));
        }
    }
    for (path, old) in &was.run.files {
        if is.run.files.get(path) != Some(old) {
            if let (Some(path), Some(old)) = (text(path), text(old)) {
                return Ok(Some(item(TestInputKind::ExpectFile, vec![path, old])));
            }
        }
    }
    let known = |call: &String| calls::effect(call).is_ok();
    let pairs = was.calls.windows(2).filter(|pair| pair[0] != pair[1]);
    let orders = pairs.map(|pair| item(TestInputKind::ExpectFollowedBy, pair.to_vec()));
    let counts = was.calls.iter().map(|call| {
        let count = was.calls.iter().filter(|other| *other == call).count();
        let values = vec![call.clone(), count.to_string()];
        item(TestInputKind::ExpectCallCount, values)
    });
    let absent = is.calls.iter().filter(|call| !was.calls.contains(call));
    let absent = absent.map(|call| item(TestInputKind::ExpectNotCalled, vec![call.clone()]));
    for candidate in orders.chain(counts).chain(absent) {
        if !calls::named(&candidate).iter().all(known) {
            continue;
        }
        let rule = CallRule::of(&candidate).map_err(refused)?;
        if rule.failure(&was.calls).is_none() && rule.failure(&is.calls).is_some() {
            return Ok(Some(candidate));
        }
    }
    Err(refused(
        "the versions agree, or they differ in what no attribute names, such as the limit of a read or bytes that are not UTF-8",
    ))
}

/// The chosen answers of one run as attributes.
fn inputs(test: &DeclaredTest, span: Span) -> Vec<TestInput> {
    let inputs = &test.inputs;
    let mut items = Vec::new();
    let mut add = |kind, values| items.push(TestInput { kind, values, span });
    if let Some(time) = inputs.clock_ms {
        add(TestInputKind::GivenClock, vec![time.to_string()]);
    }
    if let Some(arguments) = &inputs.arguments {
        add(TestInputKind::GivenArgs, arguments.clone());
    }
    if let Some(stdin) = &inputs.stdin {
        add(TestInputKind::GivenStdin, vec![stdin.clone()]);
    }
    for (name, value) in &inputs.environment {
        add(TestInputKind::GivenEnv, vec![name.clone(), value.clone()]);
    }
    for (path, contents) in &inputs.files {
        add(
            TestInputKind::GivenFile,
            vec![path.clone(), contents.clone()],
        );
    }
    items
}

/// Why the appended case `id` fails; `None` when it passes.
fn judge(
    (source, path): (&str, &Path),
    text: &str,
    id: &str,
    steps: CommandSteps,
) -> Result<Option<String>, Vec<Diagnostic>> {
    let separator = if source.ends_with('\n') { "\n" } else { "\n\n" };
    let whole = format!("{source}{separator}{text}");
    let whole = version((whole.as_str(), path), id, 1)?;
    let run = interpret(&whole.resolved, &whole.test, steps)?;
    Ok(whole.test.failure(&run))
}

#[test]
fn clock_witness_preserves_the_time_and_refuses_changed_inputs() {
    let source = r#"module witness;
permit { clock.read }
@id("w.main") fn main() -> i64 { 0 }
@id("w.fixed") @given_clock("123")
fn test_fixed() -> i64 uses { clock.read } { clock_read() - 123 }
"#;
    let compare = |after: &str| {
        case_from_difference(
            (source, Path::new("before.spx")),
            (after, Path::new("after.spx")),
            WitnessCase {
                stable_id: "w.fixed",
                run: 1,
                name: None,
            },
            CommandSteps::Exactly(10_000),
        )
    };
    let changed = source.replace("- 123", "- 122");
    let case = compare(&changed).unwrap();
    assert!(case.contains("@given_clock(\"123\")\n"), "{case}");
    let errors = compare(&changed.replace("\"123\"", "\"124\"")).unwrap_err();
    assert_eq!(errors[0].code, "SPX-F118");
    assert!(errors[0].message.contains("declares other inputs"));
}
