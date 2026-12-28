//! A test case from the recording of a command run
//! (`docs/HOSTED-COMMAND-BUDGETS-V1.md`, "Record and replay a run").

use std::collections::BTreeMap;
use std::path::Path;

use super::{interpret_with, ARGUMENTS, CLOCK, STDERR, STDIN, STDOUT};
use crate::ast::{Function, TestInput, TestInputKind, Type};
use crate::diagnostic::Diagnostic;
use crate::interpreter::source_command::CommandSteps;

/// What a recorded run took from its host, wrote and returned.
#[derive(Clone, Debug, Default)]
pub struct RecordedRun {
    /// The stable identity of the function that ran.
    pub entry: String,
    pub arguments: Vec<String>,
    pub stdin: Vec<u8>,
    /// Each successful read with its path, in order.
    pub reads: Vec<(Vec<u8>, Vec<u8>)>,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub returned: bool,
}

/// A test function `name` that repeats `run` on declared inputs, in canonical
/// text to append to `source`.
///
/// The test runs here before it is returned, so a recording that the
/// attributes cannot express, or that the program no longer repeats, is an
/// error and gives no text.
pub fn case_from_recording(
    source: &str,
    path: &Path,
    name: &str,
    run: &RecordedRun,
    max_steps: usize,
) -> Result<String, Vec<Diagnostic>> {
    case_from_recording_with_clock_reads(source, path, name, run, max_steps, &[])
}

/// Like [`case_from_recording`], with one answer per recorded `clock_read`.
/// The caller checks the journal's grants and overall bounds. All recorded
/// times must agree, and the repeated test must make as many clock reads.
/// The answers are input data and never grant access to a live clock.
pub fn case_from_recording_with_clock_reads(
    source: &str,
    path: &Path,
    name: &str,
    run: &RecordedRun,
    max_steps: usize,
    clock_reads: &[i64],
) -> Result<String, Vec<Diagnostic>> {
    if clock_reads.len() > crate::interpreter::command_journal::MAX_JOURNAL_CALLS {
        return Err(refused("too many recorded clock reads".to_owned()));
    }
    let program = crate::check(source, path)?;
    let entry = program
        .functions
        .iter()
        .find(|function| function.stable_id == run.entry)
        .ok_or_else(|| refused(format!("the file has no function `{}`", run.entry)))?;
    if !entry.params.is_empty() || entry.return_type != Type::Bool {
        return Err(refused(format!(
            "`{}` is not a function without parameters that returns `bool`",
            entry.name
        )));
    }
    if !is_test_name(name) {
        return Err(refused(format!(
            "`{name}` is not `test_` and then letters, digits or `_`"
        )));
    }
    let id = match entry.stable_id.rsplit_once('.') {
        Some((scope, _)) => format!("{scope}.{name}"),
        None => name.to_owned(),
    };
    let taken = |function: &Function| function.name == name || function.stable_id == id;
    if program.functions.iter().any(taken) {
        return Err(refused(format!(
            "the file already has a function `{name}`; choose another name with --name"
        )));
    }
    let uses_clock = entry.effects.iter().any(|effect| effect == CLOCK);
    let time = match (uses_clock, clock_reads.first().copied()) {
        (false, None) => None,
        (true, None) => return Err(refused("no recorded time for `clock.read`".to_owned())),
        (false, Some(_)) => return Err(refused("the entry does not use `clock.read`".to_owned())),
        (true, Some(ms)) => {
            crate::clock_ops::bounded(ms).map_err(refused)?;
            if clock_reads.iter().any(|&answer| answer != ms) {
                return Err(refused("recorded clock reads disagree".to_owned()));
            }
            Some(ms)
        }
    };
    let case = case(
        entry,
        &id,
        name,
        attributes(entry, run, time)?,
        run.returned,
    );
    // The case is only text until it passed on the declared inputs.
    let separator = if source.ends_with('\n') { "\n" } else { "\n\n" };
    let whole = format!("{source}{separator}{case}");
    let program = crate::check(&whole, path)?;
    let resolved = crate::hir::resolve(&program)?;
    let tests = super::tests(&program, false)?;
    let test = tests
        .iter()
        .find(|test| test.stable_id() == id)
        .ok_or_else(|| refused(format!("`{name}` is not a test name")))?;
    let (repeated, trace) = interpret_with(
        &resolved,
        test,
        CommandSteps::Exactly(max_steps),
        uses_clock,
    )?;
    if let Some(failure) = test.failure(&repeated) {
        return Err(refused(format!(
            "the program does not repeat the recorded run on these inputs: {failure}"
        )));
    }
    if uses_clock
        && (trace.truncated
            || trace
                .calls
                .iter()
                .filter(|call| call.operation == crate::clock_ops::NAME)
                .count()
                != clock_reads.len())
    {
        return Err(refused(
            "cannot confirm the recorded clock read count".to_owned(),
        ));
    }
    Ok(case)
}

pub(super) fn is_test_name(name: &str) -> bool {
    name.starts_with(crate::project::TEST_CASE_PREFIX)
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

fn refused(message: String) -> Vec<Diagnostic> {
    vec![Diagnostic::io(
        "SPX-F118",
        format!("no test case can state this recording: {message}"),
    )]
}

fn attributes(
    entry: &Function,
    run: &RecordedRun,
    time: Option<i64>,
) -> Result<Vec<TestInput>, Vec<Diagnostic>> {
    let uses = |effect: &str| entry.effects.iter().any(|used| used == effect);
    let text = |bytes: &[u8], what: &str| {
        String::from_utf8(bytes.to_vec()).map_err(|_| {
            refused(format!(
                "{what} is not UTF-8, and the attributes take only text"
            ))
        })
    };
    let mut items = Vec::new();
    let mut add = |kind, values| {
        items.push(TestInput {
            kind,
            values,
            span: entry.span,
        })
    };
    if uses(ARGUMENTS) {
        add(TestInputKind::GivenArgs, run.arguments.clone());
    }
    if uses(STDIN) {
        add(TestInputKind::GivenStdin, vec![text(&run.stdin, "stdin")?]);
    }
    if let Some(ms) = time {
        add(TestInputKind::GivenClock, vec![ms.to_string()]);
    }
    let mut files = BTreeMap::new();
    for (path, bytes) in &run.reads {
        let path = text(path, "a path")?;
        if files
            .insert(path.clone(), bytes)
            .is_some_and(|earlier| earlier != bytes)
        {
            return Err(refused(format!(
                "`{path}` changed between two reads, and a declared file has one text"
            )));
        }
    }
    for (path, bytes) in files {
        let contents = text(bytes, &format!("the file `{path}`"))?;
        add(TestInputKind::GivenFile, vec![path, contents]);
    }
    if uses(STDOUT) {
        add(
            TestInputKind::ExpectStdout,
            vec![text(&run.stdout, "stdout")?],
        );
    }
    if uses(STDERR) {
        add(
            TestInputKind::ExpectStderr,
            vec![text(&run.stderr, "stderr")?],
        );
    }
    Ok(items)
}

fn case(entry: &Function, id: &str, name: &str, items: Vec<TestInput>, returned: bool) -> String {
    let (yes, no) = if returned { (0, 1) } else { (1, 0) };
    let body = format!("if {}() {{ {yes} }} else {{ {no} }}", entry.name);
    render(id, name, &items, &entry.effects, &body)
}

/// A test function in canonical text.
pub(super) fn render(
    id: &str,
    name: &str,
    items: &[TestInput],
    effects: &[String],
    body: &str,
) -> String {
    let mut case = format!("@id(\"{id}\")\n");
    for item in items {
        crate::format::write_test_input(&mut case, item);
        case.push('\n');
    }
    case.push_str(&format!("fn {name}() -> i64\n"));
    if !effects.is_empty() {
        case.push_str(&format!("    uses {{ {} }}\n", effects.join(", ")));
    }
    case.push_str(&format!("{{\n    {body}\n}}\n"));
    case
}
