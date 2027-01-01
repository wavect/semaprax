//! `semaprax test --case-timeout-ms N`: the tests and laws of a file or a
//! Project on the interpreter, each within one wall-time limit
//! (`docs/TEST-CASE-TIMEOUT-V1.md`).
use super::*;
use semaprax::declared_inputs::{CaseBudget, CaseRun, CommandSteps};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::time::Duration;

#[cfg(test)]
#[path = "case_timeout/tests.rs"]
mod tests;

pub(crate) const OPTION: &str = "--case-timeout-ms";
const MAX_MS: u64 = 300_000;
const SCHEMA: &str = "semaprax.case-timeout-tests.v1";
const LEFT_OUT: &str = "not run: an earlier case exceeded its wall-time limit";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Status {
    Passed,
    Failed,
    TimedOut,
    NotRun,
}

impl Status {
    const ALL: [Self; 4] = [Self::Passed, Self::Failed, Self::TimedOut, Self::NotRun];

    const fn key(self) -> &'static str {
        match self {
            Self::Passed => "passed",
            Self::Failed => "failed",
            Self::TimedOut => "timed_out",
            Self::NotRun => "not_run",
        }
    }

    const fn words(self) -> &'static str {
        match self {
            Self::Passed => "passed",
            Self::Failed => "failed",
            Self::TimedOut => "timed out",
            Self::NotRun => "not run",
        }
    }
}

/// One test run or one law, in the order of the run.
struct Row {
    status: Status,
    id: String,
    /// What a person reads about the case: a held law or the reason it failed.
    line: Option<String>,
    /// Further lines below it, each with its line end.
    detail: String,
    json: Value,
}

type SampleLaws<'a> =
    dyn Fn(&dyn Fn(&str) -> bool, &CaseBudget) -> Result<Vec<LawSample>, Vec<Diagnostic>> + 'a;

/// What a file and both ways to link a Project have in common.
struct Suite<'a> {
    program: &'a ResolvedProgram,
    /// The text of `program`, where a test can run without what it does not
    /// reach. A linked Project has only what its tests reach.
    source: Option<&'a Program>,
    tests: Vec<DeclaredTest>,
    law_ids: Vec<String>,
    examples: &'a [Value],
    laws: &'a SampleLaws<'a>,
    /// Record the static proofs, outside every limit.
    prove: &'a dyn Fn(&mut [LawSample]),
    detail: &'a dyn Fn(&interpreter::FailureDetail) -> String,
}

struct Report {
    limit_ms: u64,
    rows: Vec<Row>,
    /// Tests with more combinations of answers than one test may run.
    incomplete: Vec<(String, usize)>,
}

pub(super) fn run(args: &[String]) -> Result<(), u8> {
    let (limit_ms, rest) = limit("test", args)?;
    let options = cli::execution::parse_test(&rest)?;
    refuse_other_modes(&options)?;
    let budget = CaseBudget::new(Duration::from_millis(limit_ms));
    let finished = match &options.input {
        cli::execution::ExecutionInput::Source(path) => {
            run_file(path, &options, limit_ms, &budget)?
        }
        cli::execution::ExecutionInput::Project(path) => {
            run_project(path, &options, limit_ms, &budget)?
        }
    };
    finished.publish(&options)
}

/// Take the limit out of `args`; the other options are those of `command`.
pub(crate) fn limit(command: &str, args: &[String]) -> Result<(u64, Vec<String>), u8> {
    let mut rest = args.to_vec();
    let refuse = |message: &str| {
        eprintln!("{command} option `{OPTION}` {message}");
        2
    };
    let at = args
        .iter()
        .position(|argument| argument == OPTION)
        .ok_or_else(|| refuse("is required"))?;
    rest.remove(at);
    if rest.iter().any(|argument| argument == OPTION) {
        return Err(refuse("may not be repeated"));
    }
    if at == rest.len() {
        return Err(refuse("requires a value"));
    }
    let text = rest.remove(at);
    let limit = text
        .parse::<u64>()
        .ok()
        .filter(|limit| (1..=MAX_MS).contains(limit) && limit.to_string() == text)
        .ok_or_else(|| refuse("requires an integer from 1 to 300000"))?;
    Ok((limit, rest))
}

fn refuse_other_modes(options: &ExecutionOptions) -> Result<(), u8> {
    let selects_otherwise = options.test_selection.as_ref().is_some_and(|selection| {
        selection.cases.is_empty()
            || !selection.affected_by.is_empty()
            || selection.revision.is_some()
            || selection.brief
            || selection.lines
            || selection.decisions
    });
    if options.native_test.is_some()
        || options.coverage
        || options.max_bytes.is_some()
        || selects_otherwise
    {
        eprintln!("test {OPTION} bounds cases on the interpreter; it combines only with --case, --json, --summary, --fail-undecided and --max-steps");
        return Err(2);
    }
    Ok(())
}

fn run_file(
    path: &Path,
    options: &ExecutionOptions,
    limit_ms: u64,
    budget: &CaseBudget,
) -> Result<Report, u8> {
    let refused = |errors: Vec<Diagnostic>| report(&errors, options.json);
    let (mut program, text) = source_execution::checked_with_text(path, options.json)?;
    let (expanded, examples) = examples::checked(&text, &program, path).map_err(refused)?;
    if let Some(expanded) = expanded {
        program = expanded;
    }
    let laws = program
        .functions
        .iter()
        .filter(|function| function.is_law());
    let resolved = hir::resolve(&program).map_err(refused)?;
    let suite = Suite {
        program: &resolved,
        source: Some(&program),
        tests: declared_inputs::tests(&program, false).map_err(refused)?,
        law_ids: laws.map(|law| law.stable_id.clone()).collect(),
        examples: &examples,
        laws: &|selected, budget| {
            Ok(semaprax::properties::sample_laws_within(
                &program, selected, budget,
            ))
        },
        prove: &|laws| prove_whole(&resolved, laws),
        detail: &|failure| contract_detail::single_file(path, &text, Some(failure)),
    };
    execute(suite, options, limit_ms, budget).map_err(refused)
}

fn prove_whole(program: &ResolvedProgram, laws: &mut [LawSample]) {
    let whole = semaprax::project::CheckedModule::from(program);
    lint::prove_laws(vec![whole], laws);
}

/// Load a Project as plain `test` does: through the linker of its profile, or
/// as one program where the scalar profile refuses it.
fn run_project(
    path: &Path,
    options: &ExecutionOptions,
    limit_ms: u64,
    budget: &CaseBudget,
) -> Result<Report, u8> {
    let refused = |errors: Vec<Diagnostic>| report(&errors, options.json);
    let ran = semaprax::project::with_authenticated_project(path, |snapshot| {
        let revision = snapshot.retain_revision();
        let suite = Suite {
            program: revision.test_program(),
            source: None,
            tests: revision.tests_on_declared_answers()?,
            law_ids: revision.law_ids()?,
            examples: &[],
            laws: &|selected, budget| revision.sample_laws_within(selected, budget),
            prove: &|laws| lint::prove_project_laws(&revision, laws),
            detail: &|failure| {
                let (failure, fault) = revision.declared_test_detail(failure);
                cli::project_runtime::failure_text(failure.as_ref(), fault.as_ref())
            },
        };
        execute(suite, options, limit_ms, budget)
    });
    let errors = match ran {
        Ok(finished) => return Ok(finished),
        Err(errors) => cli::manifest_hint::hint_missing_manifest(errors, path),
    };
    // Any other error than a refusal of the scalar profile comes back as it is.
    let linked = semaprax::project::ProjectProgram::after_refusal(path, errors).map_err(refused)?;
    let suite = Suite {
        program: linked.whole(),
        source: Some(linked.joined()),
        tests: linked.tests().map_err(refused)?,
        law_ids: linked.law_ids().into_iter().map(str::to_owned).collect(),
        examples: &[],
        laws: &|selected, budget| Ok(linked.sample_laws_within(selected, budget)),
        prove: &|laws| prove_whole(linked.whole(), laws),
        detail: &|failure| {
            let place = |line| linked.place(line);
            linked.authored(&contract_detail::placed(
                linked.text(),
                Some(failure),
                &place,
            ))
        },
    };
    execute(suite, options, limit_ms, budget).map_err(|errors| refused(linked.locate(errors)))
}

/// Run the selected tests, then the selected laws, until one exceeds `budget`.
fn execute(
    mut suite: Suite<'_>,
    options: &ExecutionOptions,
    limit_ms: u64,
    budget: &CaseBudget,
) -> Result<Report, Vec<Diagnostic>> {
    if let Some(selection) = &options.test_selection {
        let known = |id: &String| {
            suite.law_ids.contains(id) || suite.tests.iter().any(|test| test.stable_id() == id)
        };
        if let Some(id) = selection.cases.iter().find(|id| !known(id)) {
            return Err(vec![Diagnostic::io(
                "SPX-P131",
                format!("unknown test case {id}"),
            )]);
        }
        let chosen = |id: &str| selection.cases.iter().any(|case| case == id);
        suite.tests.retain(|test| chosen(test.stable_id()));
        suite.law_ids.retain(|id| chosen(id));
    }
    // Every test is admitted before the first one starts.
    let mut parts: BTreeMap<&str, Option<ResolvedProgram>> = BTreeMap::new();
    for test in &suite.tests {
        if !parts.contains_key(test.stable_id()) {
            let part = suite
                .source
                .and_then(|source| tested_part(source, std::slice::from_ref(test)));
            declared_inputs::refuse_blocking(part.as_ref().unwrap_or(suite.program))
                .map_err(|error| vec![error])?;
            parts.insert(test.stable_id(), part);
        }
    }
    let steps = CommandSteps::named(options.max_steps);
    let mut rows = Vec::new();
    let mut incomplete: Vec<(String, usize)> = Vec::new();
    for test in &suite.tests {
        let id = test.stable_id();
        if test.combinations() > declared_inputs::MAX_RUNS
            && incomplete.last().is_none_or(|(last, _)| last != id)
        {
            incomplete.push((id.to_owned(), test.combinations()));
        }
        let program = parts
            .get(id)
            .and_then(Option::as_ref)
            .unwrap_or(suite.program);
        let run = match budget.run(|| declared_inputs::interpret(program, test, steps)) {
            CaseRun::Finished(run) => CaseRun::Finished(run?),
            CaseRun::TimedOut => CaseRun::TimedOut,
            CaseRun::NotRun => CaseRun::NotRun,
        };
        rows.push(test_row(&suite, test, run, limit_ms));
    }
    if !suite.law_ids.is_empty() {
        let selected = |id: &str| suite.law_ids.iter().any(|law| law == id);
        let mut laws = (suite.laws)(&selected, budget)?;
        (suite.prove)(&mut laws);
        require_decisions(&mut laws, options);
        rows.extend(laws.iter().map(|law| law_row(law, limit_ms)));
    }
    Ok(Report {
        limit_ms,
        rows,
        incomplete,
    })
}

fn exceeded(limit_ms: u64) -> String {
    format!("exceeded its wall-time limit of {limit_ms} ms")
}

/// A case that timed out or never ran has no output, files or calls to show.
fn test_row(suite: &Suite<'_>, test: &DeclaredTest, run: CaseRun<TestRun>, limit_ms: u64) -> Row {
    let id = test.stable_id();
    let mut detail = String::new();
    let (status, outcome, line) = match &run {
        CaseRun::TimedOut => (
            Status::TimedOut,
            "wall_time_exceeded",
            Some(exceeded(limit_ms)),
        ),
        CaseRun::NotRun => (Status::NotRun, "not_run", Some(LEFT_OUT.to_owned())),
        CaseRun::Finished(run) => {
            let failure = test.failure(run);
            if failure.is_some() {
                detail = run.detail.as_ref().map(suite.detail).unwrap_or_default();
                if let Some(line) = &run.unpublished {
                    detail.push_str(&format!("{line}\n"));
                }
            }
            let status = match failure {
                None => Status::Passed,
                Some(_) => Status::Failed,
            };
            (status, run.outcome.kind(), failure)
        }
    };
    let mut json = json!({
        "kind": "test",
        "stable_id": id,
        "name": test.name(),
        "status": status.key(),
        "passed": status == Status::Passed,
        "outcome": outcome,
        "failure": line,
    });
    if !test.given().is_empty() {
        json["given"] = json!(test.given());
        if status != Status::Passed {
            let given = test.given().iter();
            let given: Vec<_> = given.map(|text| declared_inputs::shortened(text)).collect();
            detail.insert_str(0, &format!("  given: {}\n", given.join(" ")));
        }
    }
    if let Some(example) = suite.examples.iter().find(|example| example["id"] == id) {
        json["example"] = example.clone();
    }
    if let CaseRun::Finished(run) = &run {
        if let TestOutcome::Returned(value) = run.outcome {
            json["result"] = json!(value.to_string());
        }
        json["stdout"] = json!(String::from_utf8_lossy(&run.stdout));
        json["stderr"] = json!(String::from_utf8_lossy(&run.stderr));
        let files = run.files.iter().map(|(path, bytes)| {
            json!({
                "path": String::from_utf8_lossy(path),
                "text": String::from_utf8_lossy(bytes),
            })
        });
        json["files"] = files.collect();
        if !run.calls.is_empty() {
            json["calls"] = json!(run.calls);
        }
    }
    Row {
        status,
        id: id.to_owned(),
        line,
        detail,
        json,
    }
}

fn law_row(law: &LawSample, limit_ms: u64) -> Row {
    let (status, line) = match law.interruption() {
        CaseRun::TimedOut => (Status::TimedOut, exceeded(limit_ms)),
        CaseRun::NotRun => (Status::NotRun, LEFT_OUT.to_owned()),
        CaseRun::Finished(()) => match law.failure() {
            Some(failure) => (Status::Failed, failure),
            None => (Status::Passed, law.held_text()),
        },
    };
    let mut json = law.json();
    json["kind"] = json!("law");
    json["status"] = json!(status.key());
    if matches!(status, Status::TimedOut | Status::NotRun) {
        json["failure"] = json!(line);
    }
    Row {
        status,
        id: law.stable_id().to_owned(),
        line: Some(line),
        detail: String::new(),
        json,
    }
}

impl Report {
    fn count(&self, status: Status) -> usize {
        self.rows.iter().filter(|row| row.status == status).count()
    }

    fn passed(&self) -> bool {
        !self.rows.is_empty()
            && self.incomplete.is_empty()
            && self.count(Status::Passed) == self.rows.len()
    }

    fn totals(&self) -> String {
        let counts = Status::ALL.map(|status| format!("{} {}", self.count(status), status.words()));
        format!("{} of {} cases", counts.join(", "), self.rows.len())
    }

    fn json(&self) -> Value {
        let mut totals = json!({"cases": self.rows.len()});
        for status in Status::ALL {
            totals[status.key()] = json!(self.count(status));
        }
        let incomplete = self.incomplete.iter().map(|(id, combinations)| {
            json!({
                "stable_id": id,
                "admitted": declared_inputs::MAX_RUNS,
                "combinations": combinations,
            })
        });
        json!({
            "schema": SCHEMA,
            "target": "interpreter",
            "case_timeout_ms": self.limit_ms,
            "passed": self.passed(),
            "totals": totals,
            "cases": self.rows.iter().map(|row| &row.json).collect::<Vec<_>>(),
            "incomplete": incomplete.collect::<Vec<_>>(),
        })
    }

    /// The lines for stdout and those for stderr.
    fn text(&self) -> (String, String) {
        let (mut held, mut failures) = (String::new(), String::new());
        for row in &self.rows {
            match (row.status, &row.line) {
                (Status::Passed, Some(line)) => held.push_str(&format!("{line}\n")),
                (Status::Passed, None) => {}
                (status, line) => {
                    let reason = line.as_deref().unwrap_or_default();
                    let words = status.words();
                    failures.push_str(&format!("{words} {}: {reason}\n{}", row.id, row.detail));
                }
            }
        }
        for (id, combinations) in &self.incomplete {
            failures.push_str(&format!(
                "incomplete {id}: at most {} of {combinations} combinations of its answers run; give fewer answers, or split the test\n",
                declared_inputs::MAX_RUNS
            ));
        }
        let totals = format!("tests: {}\n", self.totals());
        if self.passed() {
            held.push_str(&totals);
        } else {
            failures.push_str(&totals);
        }
        (held, failures)
    }

    fn publish(&self, options: &ExecutionOptions) -> Result<(), u8> {
        if options.json {
            println!("{}", self.json());
        } else if options.summary {
            println!("suite {}", self.totals());
        } else {
            let (held, failures) = self.text();
            print!("{held}");
            eprint!("{failures}");
        }
        if self.rows.is_empty() {
            eprintln!("no `fn test_<name>()` without parameters and no `law` to run");
        }
        if self.passed() {
            Ok(())
        } else {
            Err(1)
        }
    }
}
