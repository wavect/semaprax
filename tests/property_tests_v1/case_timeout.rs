//! Every reading of the test clock is one millisecond, so a limit of N ms
//! passes at the Nth counted step of a case.
use semaprax::declared_inputs::CaseBudget;
use semaprax::properties::*;
use serde_json::Value as Json;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

const SOURCE: &str = r#"module test.timed;

@id("timed.quick")
fn quick(value: i64) -> bool
    ensures result == true
{
    true
}

@id("timed.slow")
fn slow(value: i64) -> i64
    ensures result == 1000
{
    let mut index = 0;
    while index < 1000 {
        index = index + 1;
        0
    }
    index
}

@id("timed.small")
fn small(value: i64) -> i64
    requires 0 <= value && value <= 1000000
    ensures result < 10
{
    value
}

@id("timed.first")
fn first<T, U>(a: T, b: U) -> T
    ensures result == a
{
    a
}

@id("app.main")
fn main() -> i64
{
    0
}
"#;

const AMPLE: u64 = 1 << 40;

/// A budget on a clock that counts its own readings.
fn budget(limit_ms: u64) -> (CaseBudget, Arc<AtomicU64>) {
    let readings = Arc::new(AtomicU64::new(0));
    let clock = Arc::clone(&readings);
    let budget = CaseBudget::with_clock(Duration::from_millis(limit_ms), move || {
        Duration::from_millis(clock.fetch_add(1, Ordering::Relaxed))
    });
    (budget, readings)
}

fn source() -> super::temp_source::TempSource {
    super::temp_source::write_temp(SOURCE)
}

fn parsed(report: &str) -> Json {
    serde_json::from_str(report).unwrap()
}

#[test]
fn a_bulk_report_counts_the_function_that_overran_and_those_left_out() {
    let path = source();
    let options = PropertyTestOptions::new(2, 64, 64 * 1024, DEFAULT_SEED).unwrap();
    let text = generate_within(&path, &options, &budget(200).0).unwrap();
    let report = parsed(&text);
    let rows: Vec<_> = report["functions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            (
                row["stable_id"].as_str().unwrap(),
                row["outcome"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        rows,
        [
            ("timed.quick", "analyzed"),
            ("timed.slow", "timed_out"),
            ("timed.small", "not_run"),
            ("timed.first", "not_run"),
            ("app.main", "not_run"),
        ]
    );
    assert_eq!(report["functions"][1]["reason"], "wall_time_exceeded");
    assert!(report["functions"][1].get("counterexample").is_none());
    assert_eq!(report["limits"]["case_timeout_ms"], 200);
    let summary = &report["summary"];
    assert_eq!(summary["functions_total"], 5);
    assert_eq!(summary["functions_analyzed"], 1);
    assert_eq!(summary["functions_timed_out"], 1);
    assert_eq!(summary["functions_not_run"], 3);
    // Only the cases of the function that finished.
    assert_eq!(summary["cases_attempted"], 2);
    assert_eq!(summary["discharged_cases"], 2);

    let lines = timeout_failures(&text);
    assert_eq!(
        lines[0],
        "timed out timed.slow: exceeded its wall-time limit of 200 ms"
    );
    assert_eq!(
        lines.last().unwrap(),
        "1 analyzed, 0 deferred, 1 timed out, 3 not run of 5 functions"
    );
    assert!(strict_failures(&text).starts_with(&lines));

    // A limit that no function reaches leaves no trace in the report.
    let ample = generate_within(&path, &options, &budget(AMPLE).0).unwrap();
    assert_eq!(ample, generate(&path, &options).unwrap());
    assert!(timeout_failures(&ample).is_empty());
}

#[test]
fn the_reduction_of_a_counterexample_is_inside_the_limit() {
    let path = source();
    let search = |limit_ms: u64, probes: usize| {
        let (budget, readings) = budget(limit_ms);
        let report =
            guided_within(&path, "timed.small", 7, 8, probes, false, Some(&budget)).unwrap();
        (parsed(&report), readings.load(Ordering::Relaxed))
    };
    let (_, unreduced) = search(AMPLE, 0);
    let (report, readings) = search(AMPLE, MAX_PROBES);
    assert_eq!(report["observation"]["outcome"], "counterexample");
    assert!(report["observation"]["probes"].as_u64().unwrap() > 0);
    // One reading ends the case, so the one before it is the last step, which
    // belongs to the reduction.
    assert!(unreduced + 2 < readings);
    let (report, _) = search(readings - 2, MAX_PROBES);
    assert_eq!(report["observation"]["outcome"], "timed_out");
    assert_eq!(report["observation"]["reason"], "wall_time_exceeded");
    assert!(report["observation"].get("reduced").is_none());
    assert_eq!(report["attempted"], Json::Null);
    assert_eq!(report["complete"], false);
}

#[test]
fn instances_after_the_one_that_overran_are_not_run() {
    let path = source();
    let requests = ["i64,bool", "bool,i64", "u8,i64"]
        .map(|types| ("timed.first".to_owned(), types.to_owned()));
    let sample = |count: usize, limit_ms: u64| {
        let (budget, readings) = budget(limit_ms);
        let report =
            sample_instances_within(&path, &requests[..count], 4, 7, Some(&budget)).unwrap();
        (parsed(&report), readings.load(Ordering::Relaxed))
    };
    let (report, readings) = sample(1, AMPLE);
    assert_eq!(report["status"], "passed");
    assert!(report.get("totals").is_none());
    let (report, _) = sample(3, readings - 2);
    assert_eq!(report["status"], "timed_out");
    let statuses: Vec<_> = (0..3)
        .map(|at| report["instances"][at]["status"].as_str().unwrap())
        .collect();
    assert_eq!(statuses, ["timed_out", "not_run", "not_run"]);
    assert_eq!(
        report["totals"],
        serde_json::json!({"instances": 3, "passed": 0, "failed": 0, "incomplete": 0,
            "timed_out": 1, "not_run": 2})
    );
}
