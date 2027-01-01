//! Every reading of the test clock is one millisecond, so a limit of N ms
//! passes at the Nth counted step of a case.
use super::*;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

const SOURCE: &str = r#"module test.wall;

permit { process.stdout.write }

@id("wall.spin")
fn spin(limit: i64) -> i64
{
    let mut index = 0;
    while index < limit {
        index = index + 1;
        0
    }
    index
}

@id("wall.test_pass")
fn test_pass() -> i64
{
    0
}

@id("wall.test_spin")
fn test_spin() -> i64
    uses { process.stdout.write }
{
    let text = "partial";
    let view = string_as_str(text);
    stdout_write(str_as_bytes(view));
    spin(1000000) - 1000000
}

@id("wall.test_after")
fn test_after() -> i64
{
    0
}

@id("wall.spins")
law spins(limit: i64)
    requires 1000 <= limit && limit <= 2000
{
    spin(limit) == limit
}

@id("wall.empty")
law empty(text: borrow str)
{
    byte_len(str_as_bytes(text)) == 0usize
}

@id("app.main")
fn main() -> i64
{
    0
}
"#;

const AMPLE: u64 = 1 << 40;

fn strings(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| (*value).to_owned()).collect()
}

fn run_within(limit_ms: u64, arguments: &[&str]) -> (Report, u64) {
    let (report, readings) = run_source_within(SOURCE, limit_ms, arguments);
    (report.unwrap(), readings)
}

/// The report of `arguments` and the number of times the clock was read.
fn run_source_within(
    source: &str,
    limit_ms: u64,
    arguments: &[&str],
) -> (Result<Report, Vec<Diagnostic>>, u64) {
    let program = semaprax::check(source, "wall.spx").unwrap();
    let resolved = hir::resolve(&program).unwrap();
    let mut all = vec!["wall.spx"];
    all.extend(arguments);
    let options = cli::execution::parse_test(&strings(&all)).unwrap();
    let readings = Arc::new(AtomicU64::new(0));
    let clock = Arc::clone(&readings);
    let budget = CaseBudget::with_clock(Duration::from_millis(limit_ms), move || {
        Duration::from_millis(clock.fetch_add(1, Ordering::Relaxed))
    });
    let laws = program
        .functions
        .iter()
        .filter(|function| function.is_law());
    let suite = Suite {
        program: &resolved,
        source: Some(&program),
        tests: declared_inputs::tests(&program, false).unwrap(),
        law_ids: laws.map(|law| law.stable_id.clone()).collect(),
        examples: &[],
        laws: &|selected, budget| {
            Ok(semaprax::properties::sample_laws_within(
                &program, selected, budget,
            ))
        },
        prove: &|laws| prove_whole(&resolved, laws),
        detail: &|_| String::new(),
    };
    let report = execute(suite, &options, limit_ms, &budget);
    (report, readings.load(Ordering::Relaxed))
}

fn only(limit_ms: u64, case: &str, more: &[&str]) -> (Row, u64) {
    let mut arguments = vec!["--case", case, "--json"];
    arguments.extend(more);
    let (mut report, readings) = run_within(limit_ms, &arguments);
    assert_eq!(report.rows.len(), 1);
    (report.rows.remove(0), readings)
}

#[test]
fn a_pass_an_overrun_and_the_cases_left_out_keep_their_identities() {
    let (report, _) = run_within(200, &[]);
    assert!(!report.passed());
    let json = report.json();
    assert_eq!(json["schema"], SCHEMA);
    assert_eq!(json["passed"], false);
    assert_eq!(json["case_timeout_ms"], 200);
    assert_eq!(
        json["totals"],
        json!({"cases": 5, "passed": 1, "failed": 0, "timed_out": 1, "not_run": 3})
    );
    let rows: Vec<_> = json["cases"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            (
                row["stable_id"].as_str().unwrap(),
                row["status"].as_str().unwrap(),
                row["passed"].as_bool().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        rows,
        [
            ("wall.test_pass", "passed", true),
            ("wall.test_spin", "timed_out", false),
            ("wall.test_after", "not_run", false),
            ("wall.spins", "not_run", false),
            ("wall.empty", "not_run", false),
        ]
    );
    assert_eq!(json["cases"][1]["outcome"], "wall_time_exceeded");
    assert!(json["cases"][1].get("stdout").is_none());
    let (held, failures) = report.text();
    assert_eq!(held, "");
    assert!(
        failures.contains("timed out wall.test_spin: exceeded its wall-time limit of 200 ms\n"),
        "{failures}"
    );
    assert!(failures.contains("not run wall.test_after: "), "{failures}");
    assert!(
        failures.ends_with("tests: 1 passed, 0 failed, 1 timed out, 3 not run of 5 cases\n"),
        "{failures}"
    );
    // What the stopped case had printed is nowhere in either report.
    assert!(!failures.contains("partial") && !json.to_string().contains("partial"));
    // The next budget on this thread starts without the one that passed.
    assert_eq!(only(200, "wall.test_after", &[]).0.status, Status::Passed);
}

#[test]
fn steps_and_wall_time_stay_apart_and_the_deadline_wins_a_tie() {
    let steps = ["--max-steps", "50"];
    let (row, readings) = only(AMPLE, "wall.test_spin", &steps);
    assert_eq!(row.status, Status::Failed);
    assert_eq!(row.json["outcome"], "fuel_exhausted");
    // One reading starts the case and one ends it. The one before the last is
    // at the step that the budget refused, where this limit passes too.
    let (row, _) = only(readings - 2, "wall.test_spin", &steps);
    assert_eq!(row.status, Status::TimedOut);
    assert_eq!(row.json["outcome"], "wall_time_exceeded");
}

#[test]
fn a_law_is_one_case_and_its_reduction_is_bounded() {
    let (row, _) = only(5_000, "wall.spins", &[]);
    assert_eq!(row.status, Status::TimedOut);
    assert_eq!(row.json["decision"], "not_evaluated");
    assert_eq!(row.json["proof"], Value::Null);

    let (row, readings) = only(AMPLE, "wall.empty", &[]);
    assert_eq!(row.status, Status::Failed);
    assert_eq!(row.json["decision"], "refuted");
    // The last steps of this law are those of the reduction.
    let (row, _) = only(readings - 2, "wall.empty", &[]);
    assert_eq!(row.status, Status::TimedOut);
    assert_eq!(row.json["counterexample"], Value::Null);
}

#[test]
fn an_operation_that_can_block_is_refused_before_any_case_starts() {
    let source = r#"module test.blocking;

permit { fs.read }

@id("blocking.first")
fn test_first() -> i64
{
    0
}

@id("blocking.list")
fn test_list() -> i64
    uses { fs.read }
{
    let root = [0u8];
    let listed = file_list(array_as_slice(root), 0usize, 64usize);
    if byte_len(bytes_as_slice(listed)) == 0usize { 0 } else { 1 }
}

@id("app.main")
fn main() -> i64
{
    0
}
"#;
    let (report, readings) = run_source_within(source, AMPLE, &[]);
    assert_eq!(report.err().unwrap()[0].code, "SPX-F118");
    // No case had started: not even the first one read the clock.
    assert_eq!(readings, 0);
}

#[test]
fn the_limit_is_canonical_and_refuses_what_it_cannot_bound() {
    let accepted = limit("test", &strings(&["a.spx", OPTION, "300000", "--json"])).unwrap();
    assert_eq!(accepted, (300_000, strings(&["a.spx", "--json"])));
    for refused in [
        &["a.spx", OPTION][..],
        &["a.spx", OPTION, "0"],
        &["a.spx", OPTION, "01"],
        &["a.spx", OPTION, "+1"],
        &["a.spx", OPTION, "300001"],
        &["a.spx", OPTION, "--json"],
        &["a.spx", OPTION, "5", OPTION, "5"],
    ] {
        assert_eq!(limit("test", &strings(refused)), Err(2), "{refused:?}");
    }
    for refused in [
        &["--target", "native"][..],
        &["--target", "wasm"],
        &["--private-files", "/tmp"],
        &["--boundary-answers"],
        &["--list", "--json"],
    ] {
        let mut arguments = vec!["a.spx", OPTION, "5"];
        arguments.extend(refused);
        assert_eq!(run(&strings(&arguments)), Err(2), "{refused:?}");
    }
    for refused in [
        &["--coverage"][..],
        &["--max-bytes", "4096"],
        &["--affected-by", "a"],
        &["--case", "a", "--lines"],
    ] {
        let mut arguments = vec!["semaprax.toml", OPTION, "5"];
        arguments.extend(refused);
        assert_eq!(run(&strings(&arguments)), Err(2), "{refused:?}");
    }
}
