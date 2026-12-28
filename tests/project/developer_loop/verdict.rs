//! `check <project> --contract-verdict` says what was proved, run or skipped.

use crate::cli_fixture::{cli, Fixture};
use crate::standalone_cli::{stderr, stdout};
use serde_json::{json, Value};
use std::fs;

const MANIFEST: &str = r#"schema = "semaprax.manifest.v1"

[package]
name = "aff"
version = "0.1.0"

[modules]
entry = "aff.app"
sources = ["src/app.spx", "src/core.spx", "src/tests.spx"]
tests = ["aff.tests"]

[exports]
web = ["aff.add"]
"#;
const CORE: &str = r#"module aff.core;

@id("aff.add")
fn add(left: i64, right: i64) -> i64
    requires left >= 0
    ensures result == left + right
{
    left + right
}
"#;
const APP: &str = r#"module aff.app;
use function @id("aff.add") from aff.core as add;

@id("aff.app.main")
fn main() -> i64
{
    add(19, 23)
}
"#;
const TESTS: &str = r#"module aff.tests;
use function @id("aff.add") from aff.core as add;

@id("aff.tests.main")
fn main() -> i64
{
    add(19, 23) - 42
}
"#;

const UNCALLED: &str = r#"
@id("aff.%NAME%")
fn %NAME%(value: i64) -> i64
    %CLAUSE%
{
    value
}
"#;

fn project(label: &str, core: &str, tests: &str) -> Fixture {
    let fixture = Fixture::new(label);
    fs::create_dir(fixture.root.join("src")).unwrap();
    for (path, text) in [
        ("semaprax.toml", MANIFEST),
        ("src/core.spx", core),
        ("src/app.spx", APP),
        ("src/tests.spx", tests),
    ] {
        fs::write(fixture.root.join(path), text).unwrap();
    }
    fixture
}

fn extended(name: &str, clause: &str) -> String {
    let function = UNCALLED.replace("%NAME%", name).replace("%CLAUSE%", clause);
    format!("{CORE}{function}")
}

/// The JSON report and the exit status.
fn verdict(fixture: &Fixture) -> (Value, i32) {
    let output = cli(
        &fixture.root,
        &["check", ".", "--contract-verdict", "--json"],
    );
    assert!(output.stderr.is_empty(), "{output:?}");
    let value: Value = serde_json::from_str(stdout(&output).trim())
        .unwrap_or_else(|error| panic!("{error}: {}", stderr(&output)));
    assert_eq!(value["schema"], "semaprax.project-contract-verdict.v1");
    (value, output.status.code().unwrap())
}

fn lock(fixture: &Fixture) {
    let output = cli(&fixture.root, &["lock", "--write"]);
    assert!(output.status.success(), "{output:?}");
}

fn statuses(value: &Value) -> Vec<(String, String, String)> {
    let text = |row: &Value, key: &str| row[key].as_str().unwrap().to_owned();
    value["clauses"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            (
                text(row, "function"),
                text(row, "phase"),
                text(row, "status"),
            )
        })
        .collect()
}

#[test]
fn a_missing_lock_is_incomplete_and_evaluated_clauses_are_never_called_proved() {
    let fixture = project("verdict-run-time", CORE, TESTS);
    let (value, code) = verdict(&fixture);
    assert_eq!((value["verdict"].clone(), code), (json!("incomplete"), 1));
    assert_eq!(value["lock"], "skipped");
    assert!(!fixture.root.join("semaprax.lock").exists());
    lock(&fixture);
    let (value, code) = verdict(&fixture);
    assert_eq!((value["verdict"].clone(), code), (json!("not_proved"), 0));
    assert_eq!(value["lock"], "verified");
    assert_eq!(value["tests"]["status"], "passed");
    assert_eq!(
        statuses(&value),
        [
            (
                "aff.add".to_owned(),
                "requires".to_owned(),
                "run_time".to_owned()
            ),
            (
                "aff.add".to_owned(),
                "ensures".to_owned(),
                "proved_statically".to_owned()
            ),
        ]
    );
    let output = cli(&fixture.root, &["check", ".", "--contract-verdict"]);
    let text = stdout(&output);
    assert!(text.starts_with("contract verdict: not_proved\n"), "{text}");
    assert!(
        text.contains("sampled, not proved: aff.add requires[0] src/core.spx:5 `left >= 0`"),
        "{text}"
    );

    assert!(
        text.contains("1 proved statically, 1 sampled, not proved,"),
        "{text}"
    );
    assert_eq!(text.matches("\nsampled, not proved: ").count(), 1, "{text}");

    // A drifted lock fails even though nothing else does.
    fs::write(
        fixture.root.join("src/tests.spx"),
        TESTS.replace("add(19, 23) - 42", "add(1, 2) - 3"),
    )
    .unwrap();
    let (value, code) = verdict(&fixture);
    assert_eq!((value["verdict"].clone(), code), (json!("failed"), 1));
    assert_eq!(value["lock"], "mismatch");
}

#[test]
fn an_unevaluated_clause_is_incomplete_and_a_violated_one_is_a_counterexample() {
    // No test calls it and its `requires` admits no sample.
    let core = extended("idle", "requires value == 123456789");
    let fixture = project("verdict-idle", &core, TESTS);
    lock(&fixture);
    let (value, code) = verdict(&fixture);
    assert_eq!((value["verdict"].clone(), code), (json!("incomplete"), 1));
    assert_eq!(value["counts"]["not_checked"], 1, "{value}");

    let core = extended("wrong", "ensures result > 0");
    let fixture = project("verdict-sampled", &core, TESTS);
    lock(&fixture);
    let (value, code) = verdict(&fixture);
    assert_eq!(
        (value["verdict"].clone(), code),
        (json!("counterexample"), 1),
        "{value}"
    );
    assert_eq!(value["counts"]["counterexample"], 1);

    let tests = TESTS.replace("add(19, 23) - 42", "add(0 - 1, 1)");
    let fixture = project("verdict-tested", CORE, &tests);
    lock(&fixture);
    let (value, code) = verdict(&fixture);
    assert_eq!(
        (value["verdict"].clone(), code),
        (json!("counterexample"), 1),
        "{value}"
    );
    assert_eq!(value["tests"]["status"], "failed");
    assert_eq!(statuses(&value)[0].2, "counterexample");
}

#[test]
fn a_project_without_contracts_has_nothing_to_prove() {
    let core = CORE.replace(
        "    requires left >= 0\n    ensures result == left + right\n",
        "",
    );
    let fixture = project("verdict-empty", &core, TESTS);
    lock(&fixture);
    let (value, code) = verdict(&fixture);
    assert_eq!((value["verdict"].clone(), code), (json!("no_contracts"), 0));
}

const BOUNDED: &str = r#"
@id("aff.bounded")
record Bounded {
    @id("aff.bounded.value")
    value: i64,
}
    requires value < 100

@id("aff.make")
fn make(value: i64) -> i64
{
    let item = Bounded { value: value };
    item.value
}
"#;

#[test]
fn a_record_invariant_is_a_row_that_tests_can_hold_or_violate() {
    // A record precedes the functions in canonical source.
    let source = format!("{CORE}{BOUNDED}");
    let parsed = semaprax::parse(&source, std::path::Path::new("core.spx")).unwrap();
    let core = semaprax::format::canonical(&parsed);
    let tests = |argument: &str| {
        TESTS
            .replace(
                "from aff.core as add;\n",
                "from aff.core as add;\nuse function @id(\"aff.make\") from aff.core as make;\n",
            )
            .replace(
                "add(19, 23) - 42",
                &format!("add(19, 23) - 42 + make({argument}) - {argument}"),
            )
    };
    let invariant = |value: &Value| {
        let rows = statuses(value);
        rows.into_iter()
            .find(|row| row.1 == "invariant")
            .unwrap_or_else(|| panic!("{value}"))
    };
    let fixture = project("verdict-invariant", &core, &tests("3"));
    lock(&fixture);
    let (value, code) = verdict(&fixture);
    assert_eq!(
        (value["verdict"].clone(), code),
        (json!("not_proved"), 0),
        "{value}"
    );
    let row = invariant(&value);
    assert_eq!(
        (row.0.as_str(), row.2.as_str()),
        ("aff.bounded#invariant", "run_time"),
        "{value}"
    );
    let output = cli(&fixture.root, &["check", ".", "--contract-verdict"]);
    assert!(
        stdout(&output).contains("sampled, not proved: aff.bounded#invariant invariant[0]"),
        "{}",
        stdout(&output)
    );

    let fixture = project("verdict-invariant-violated", &core, &tests("200"));
    lock(&fixture);
    let (value, code) = verdict(&fixture);
    assert_eq!(
        (value["verdict"].clone(), code),
        (json!("counterexample"), 1),
        "{value}"
    );
    assert_eq!(invariant(&value).2, "counterexample", "{value}");

    // No test builds the record.
    let fixture = project("verdict-invariant-idle", &core, TESTS);
    lock(&fixture);
    let (value, code) = verdict(&fixture);
    assert_eq!((value["verdict"].clone(), code), (json!("incomplete"), 1));
    assert_eq!(invariant(&value).2, "not_checked", "{value}");
}

#[test]
fn a_clause_that_holds_for_every_value_is_counted_apart_with_its_reasoning() {
    let core = CORE.replace(
        "    requires left >= 0\n    ensures result == left + right\n",
        "    requires 1 < 2\n    requires left == left\n    requires left > 0 || left < 5\n    \
         requires left >= 0\n    requires left + 1 > left || true\n",
    );
    let fixture = project("verdict-proved", &core, TESTS);
    lock(&fixture);
    let (value, code) = verdict(&fixture);
    assert_eq!((value["verdict"].clone(), code), (json!("not_proved"), 0));
    assert_eq!(value["counts"]["proved_statically"], 3, "{value}");
    assert_eq!(value["counts"]["run_time"], 2, "{value}");
    let reasoning: Vec<_> = value["clauses"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["reasoning"].clone())
        .collect();
    assert_eq!(
        reasoning,
        [
            json!("constant"),
            json!("identity"),
            json!("interval"),
            Value::Null,
            Value::Null
        ]
    );
}

#[test]
fn the_body_proves_and_refutes_comparisons_and_leaves_the_rest_at_run_time() {
    // `value` is in [0, 10], so `result` is in [1, 11].
    let function = r#"
@id("aff.next")
fn next(value: i64) -> i64
    requires value >= 0 && value <= 10
    ensures result > 0
    ensures result <= 11
    ensures result > value
    ensures result > 100
    ensures result * result > value
{
    value + 1
}
"#;
    let core = format!("{CORE}{function}");
    let fixture = project("verdict-body", &core, TESTS);
    lock(&fixture);
    let (value, code) = verdict(&fixture);
    assert_eq!(
        (value["verdict"].clone(), code),
        (json!("counterexample"), 1),
        "{value}"
    );
    let rows: Vec<_> = value["clauses"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| row["function"] == "aff.next" && row["phase"] == "ensures")
        .collect();
    assert_eq!(rows[0]["status"], "proved_statically");
    assert_eq!(rows[0]["reasoning"], "body_interval");
    assert_eq!(rows[0]["derivation"], json!({"result":["1","11"]}));
    assert_eq!(rows[1]["status"], "proved_statically");
    // The intervals do not relate `result` to `value`; the paths do.
    assert_eq!(rows[2]["status"], "proved_statically");
    assert_eq!(rows[2]["reasoning"], "body_paths");
    // True, but no rule relates a product to `value`.
    assert_eq!(rows[4]["status"], "not_checked");
    assert_eq!(rows[3]["status"], "counterexample");
    assert_eq!(
        rows[3]["evidence"],
        "refuted from the body: value = 0 gives result = 1; to reproduce, call `next(0)`"
    );
}

#[test]
fn an_operation_that_can_overflow_is_not_assumed_to_succeed() {
    let function = r#"
@id("aff.twice")
fn twice(value: i64) -> i64
    requires value > 0
    ensures result > 0
    ensures result + 2 > 0
{
    value * 2
}
"#;
    let core = format!("{CORE}{function}");
    let fixture = project("verdict-overflow", &core, TESTS);
    lock(&fixture);
    let (value, _) = verdict(&fixture);
    let rows: Vec<_> = value["clauses"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| row["function"] == "aff.twice" && row["phase"] == "ensures")
        .collect();
    // A body that returns did not overflow, so its result is twice `value`.
    assert_eq!(rows[0]["status"], "proved_statically", "{value}");
    // The clause's own sum stops for the largest even result.
    assert_ne!(rows[1]["status"], "proved_statically", "{value}");
    assert_eq!(value["counts"]["proved_statically"], 2, "{value}");
}

/// `pass_on` proves both its clauses, and a path may walk its body in place.
const PASSED_ON: &str = r#"
@id("aff.pass-on")
fn pass_on(value: i64) -> i64
    requires value >= 0 && value <= 10
    ensures result >= value
    ensures result <= 10
{
    value
}
"#;

#[test]
fn a_call_is_read_through_the_contract_of_the_callee() {
    let caller = r#"
@id("aff.caller")
fn caller(value: i64) -> i64
    requires value >= 0 && value <= 10
    ensures result <= 10
    ensures result >= 0
{
    pass_on(value)
}

@id("aff.hold")
fn hold(value: i64) -> i64
    requires value >= 0 && value <= 10
    ensures result >= value
{
    let mut held = 0;
    held = value % 11;
    held
}

@id("aff.holder")
fn holder(value: i64) -> i64
    requires value >= 0 && value <= 10
    ensures result >= 0
{
    hold(value)
}
"#;
    let core = format!("{CORE}{PASSED_ON}{caller}");
    let fixture = project("verdict-call", &core, TESTS);
    lock(&fixture);
    let (value, _) = verdict(&fixture);
    let rows: Vec<_> = value["clauses"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| row["function"] == "aff.caller" && row["phase"] == "ensures")
        .collect();
    // `result <= 10` needs only the clause of the callee that is proved.
    assert_eq!(rows[0]["status"], "proved_statically", "{value}");
    assert_eq!(rows[0]["reasoning"], "body_interval");
    // `result >= 0` needs `result >= value`, which is proved from the body.
    assert_eq!(rows[1]["status"], "proved_statically", "{value}");
    assert_eq!(rows[1]["reasoning"], "body_interval");
    // `hold` assigns, so it is read by its contract, and no rule shows
    // `result >= value` of a remainder: only the guard checks it.
    let held = value["clauses"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["function"] == "aff.holder" && row["phase"] == "ensures")
        .unwrap();
    assert_ne!(held["status"], "proved_statically", "{value}");
    assert_eq!(held["reasoning"], "body_interval_assuming_callees");
    assert_eq!(held["rests_on"], json!(["aff.hold ensures[0]"]));
}

#[test]
fn a_call_that_the_requires_of_the_callee_refuses_is_a_counterexample() {
    let caller = r#"
@id("aff.caller")
fn caller(value: i64) -> i64
    requires value >= -1 && value <= 10
{
    pass_on(value)
}
"#;
    let core = format!("{CORE}{PASSED_ON}{caller}");
    let fixture = project("verdict-refused-call", &core, TESTS);
    lock(&fixture);
    let (value, code) = verdict(&fixture);
    assert_eq!(
        (value["verdict"].clone(), code),
        (json!("counterexample"), 1),
        "{value}"
    );
    let row = value["clauses"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["function"] == "aff.pass-on" && row["phase"] == "requires")
        .unwrap();
    assert_eq!(row["status"], "counterexample");
    assert_eq!(
        row["evidence"],
        "refuted from the body: `aff.caller` with value = -1 calls `aff.pass-on` with value = -1; to reproduce, call `caller(-1)`"
    );
}

#[test]
fn the_body_decides_the_other_integer_types_and_compound_comparisons() {
    let functions = r#"
@id("aff.digit")
fn digit(byte: u8) -> i64
    ensures result >= -1 && result <= 9
{
    if byte == 48u8 { 0 } else { if byte == 57u8 { 9 } else { -1 } }
}

@id("aff.width")
fn width(scalar: i32) -> u8
    ensures result <= 4u8
    ensures result > 4u8
{
    let bytes: usize = if scalar < 128i32 { 1usize } else { 4usize };
    u8_from_i64(i64_from_usize(bytes))
}

@id("aff.next")
fn next(value: u8) -> u8
    ensures result >= 1u8
    ensures result + 200u8 > 0u8
{
    value + 1u8
}
"#;
    let core = format!("{CORE}{functions}");
    let fixture = project("verdict-integers", &core, TESTS);
    lock(&fixture);
    let (value, _) = verdict(&fixture);
    let status = |function: &str, index: u64| {
        value["clauses"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["function"] == function && row["index"] == index)
            .unwrap()["status"]
            .clone()
    };
    assert_eq!(status("aff.digit", 0), "proved_statically", "{value}");
    assert_eq!(status("aff.width", 0), "proved_statically", "{value}");
    assert_eq!(status("aff.width", 1), "counterexample", "{value}");
    // A body that returns did not overflow, so the sum is at least 1.
    assert_eq!(status("aff.next", 0), "proved_statically", "{value}");
    // The clause's own sum stops from `value` = 55 on.
    assert_ne!(status("aff.next", 1), "proved_statically", "{value}");
}

/// A record parameter is outside every Project profile, and a single file
/// takes it.
const ALONE: &str = r#"module one.file;

@id("one.pair")
record Pair {
    @id("one.pair.left")
    left: i64,
}

@id("one.left")
fn left_of(pair: Pair) -> i64
    ensures result == pair.left
    ensures result + 1 > pair.left
{
    pair.left
}

@id("one.half")
fn half(value: i64) -> i64
    requires value >= 0
    ensures result >= 0
{
    value / 2
}

@id("one.test-half")
fn test_half() -> i64 {
    half(4) - 2
}

@id("one.main")
fn main() -> i64 {
    0
}
"#;

#[test]
fn a_single_file_gets_a_verdict_without_a_manifest() {
    let fixture = Fixture::new("verdict-single");
    fs::write(fixture.root.join("one.spx"), ALONE).unwrap();
    let output = cli(
        &fixture.root,
        &["check", "one.spx", "--contract-verdict", "--json"],
    );
    assert!(output.stderr.is_empty(), "{output:?}");
    let value: Value = serde_json::from_str(stdout(&output).trim()).unwrap();
    assert_eq!(value["lock"], "not_applicable", "{value}");
    assert_eq!(value["tests"]["status"], "passed", "{value}");
    let row = |function: &str, phase: &str| {
        value["clauses"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["function"] == function && row["phase"] == phase)
            .unwrap()
            .clone()
    };
    assert_eq!(row("one.half", "ensures")["status"], "proved_statically");
    assert_eq!(row("one.half", "requires")["status"], "run_time");
    assert_eq!(row("one.left", "ensures")["status"], "proved_statically");
    // The clause's own sum stops for the largest `left`.
    let second = value["clauses"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["function"] == "one.left" && row["index"] == 1)
        .unwrap();
    assert_ne!(second["status"], "proved_statically", "{value}");
}

const PATHS: &str = r#"module path.file;

@id("path.span")
record Span {
    @id("path.span.low")
    low: i64,
    @id("path.span.high")
    high: i64,
}

@id("path.clamp")
fn clamp(value: i64, low: i64, high: i64) -> i64
    requires low <= high
    ensures result >= low && result <= high
{
    if value < low { low } else { if value > high { high } else { value } }
}

@id("path.add")
fn add(left: i64, right: i64) -> i64
    ensures result == left + right
{
    left + right
}

@id("path.width")
fn width(span: Span) -> i64
    requires span.low >= 0 && span.high >= span.low && span.high <= 100
    ensures result >= 0 && result <= 100
{
    span.high - span.low
}

@id("path.unit")
fn unit(at: i64) -> Span
    requires at >= 0 && at < 100
    ensures result.high == at + 1
{
    Span { low: at, high: at + 1 }
}

@id("path.open")
fn open(value: i64) -> i64
    ensures result > value
{
    value
}

@id("path.main")
fn main() -> i64 {
    0
}
"#;

#[test]
fn paths_prove_relations_and_record_fields() {
    let fixture = Fixture::new("verdict-paths");
    fs::write(fixture.root.join("path.spx"), PATHS).unwrap();
    let output = cli(
        &fixture.root,
        &["check", "path.spx", "--contract-verdict", "--json"],
    );
    let value: Value = serde_json::from_str(stdout(&output).trim()).unwrap();
    let status = |function: &str| {
        value["clauses"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["function"] == function && row["phase"] == "ensures")
            .unwrap()["status"]
            .clone()
    };
    for function in ["path.clamp", "path.add", "path.width", "path.unit"] {
        assert_eq!(status(function), "proved_statically", "{function}: {value}");
    }
    assert_ne!(status("path.open"), "proved_statically", "{value}");
}

const MATCHES: &str = r#"module arm.file;

@id("arm.shape")
variant Shape {
    @id("arm.shape.dot")
    Dot {},
    @id("arm.shape.line")
    Line { @id("arm.shape.line.length") length: i64 },
}

@id("arm.status")
fn status_for(route: i64) -> i64
    ensures result >= 200 && result <= 405
{
    match route { 0 => 200, 1 | 2 => 404, n if n > 10 => 405, _ => 400, }
}

@id("arm.keep")
fn keep(length: i64) -> Shape
    ensures match result { Shape::Dot {} => false, Shape::Line { length: seen } => seen == length, }
{
    Shape::Line { length: length }
}

@id("arm.zero")
fn zero(shape: Shape) -> i64
    ensures result == 0
{
    match shape { Shape::Dot {} => 0, Shape::Line { length } => length - length, }
}

@id("arm.open")
fn open(shape: Shape) -> i64
    ensures result == 0
{
    match shape { Shape::Dot {} => 0, Shape::Line { length } => length, }
}

@id("arm.main")
fn main() -> i64 {
    0
}
"#;

#[test]
fn paths_follow_match_arms() {
    let fixture = Fixture::new("verdict-match");
    fs::write(fixture.root.join("arm.spx"), MATCHES).unwrap();
    let output = cli(
        &fixture.root,
        &["check", "arm.spx", "--contract-verdict", "--json"],
    );
    let value: Value = serde_json::from_str(stdout(&output).trim()).unwrap();
    let status = |function: &str| {
        value["clauses"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["function"] == function && row["phase"] == "ensures")
            .unwrap()["status"]
            .clone()
    };
    for function in ["arm.status", "arm.keep", "arm.zero"] {
        assert_eq!(status(function), "proved_statically", "{function}: {value}");
    }
    assert_ne!(status("arm.open"), "proved_statically", "{value}");
}

#[test]
fn a_main_without_effects_evaluates_clauses_of_a_single_file() {
    let fixture = Fixture::new("verdict-observed-main");
    let source = "module seen.file;\n\n@id(\"seen.pick\")\nfn pick(value: i64) -> i64\n    requires value != 0\n{\n    value\n}\n\n@id(\"seen.main\")\nfn main() -> i64 {\n    pick(3)\n}\n";
    fs::write(fixture.root.join("seen.spx"), source).unwrap();
    let output = cli(
        &fixture.root,
        &["check", "seen.spx", "--contract-verdict", "--json"],
    );
    let value: Value = serde_json::from_str(stdout(&output).trim()).unwrap();
    assert_eq!(value["clauses"][0]["status"], "run_time", "{value}");
    assert_eq!(value["tests"]["status"], "none", "{value}");
}

#[test]
fn a_failing_callee_postcondition_is_no_counterexample_of_its_caller() {
    let fixture = Fixture::new("verdict-callee-postcondition");
    let source = "module nest.file;\n\n@id(\"nest.inner\")\nfn inner() -> i64\n    ensures result == 0\n{\n    1\n}\n\n@id(\"nest.target\")\nfn target(x: i64) -> i64\n    requires x >= 0 && x < 2\n    ensures result == 0\n{\n    if x == 1 { inner() } else { x }\n}\n\n@id(\"nest.main\")\nfn main() -> i64 {\n    0\n}\n";
    fs::write(fixture.root.join("nest.spx"), source).unwrap();
    let output = cli(
        &fixture.root,
        &["check", "nest.spx", "--contract-verdict", "--json"],
    );
    let value: Value = serde_json::from_str(stdout(&output).trim()).unwrap();
    let target = value["clauses"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["function"] == "nest.target" && row["phase"] == "ensures")
        .unwrap();
    assert_ne!(target["status"], "counterexample", "{value}");
}

const LENGTHS: &str = r#"module len.file;

@id("len.header")
fn header_end(response: borrow Slice<u8>) -> usize
    ensures result <= byte_len(response)
{
    if byte_len(response) >= 4usize { 4usize } else { byte_len(response) }
}

@id("len.body")
fn body_len(response: borrow Slice<u8>) -> usize
    ensures result <= byte_len(response)
{
    byte_len(response) - header_end(response)
}

@id("len.pair")
fn pair(value: i64) -> Vec<i64>
    ensures vec_len<i64>(result) == 2usize
{
    vec_push<i64>(vec_push<i64>(vec_with_capacity<i64>(4usize), value), value)
}

@id("len.first")
fn first(view: borrow Slice<u8>) -> i64
    ensures result >= 0 && result <= 255
{
    match byte_get(view, 0usize) { Option::Some { value: byte } => i64_from_u8(byte), Option::None {} => 0, }
}

@id("len.open")
fn open(view: borrow Slice<u8>) -> usize
    ensures result < byte_len(view)
{
    byte_len(view)
}

@id("len.main")
fn main() -> i64 {
    0
}
"#;

#[test]
fn paths_follow_vector_and_byte_lengths() {
    let fixture = Fixture::new("verdict-lengths");
    fs::write(fixture.root.join("len.spx"), LENGTHS).unwrap();
    let output = cli(
        &fixture.root,
        &["check", "len.spx", "--contract-verdict", "--json"],
    );
    let value: Value = serde_json::from_str(stdout(&output).trim()).unwrap();
    let status = |function: &str| {
        value["clauses"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["function"] == function && row["phase"] == "ensures")
            .unwrap()["status"]
            .clone()
    };
    for function in ["len.header", "len.body", "len.pair", "len.first"] {
        assert_eq!(status(function), "proved_statically", "{function}: {value}");
    }
    assert_ne!(status("len.open"), "proved_statically", "{value}");
}

const LOOPS: &str = r#"module loop.file;

@id("loop.scan")
fn skip(view: borrow Slice<u8>, start: usize) -> usize
    requires start <= byte_len(view)
    ensures result >= start && result <= byte_len(view)
{
    let length = byte_len(view);
    let mut index = start;
    let mut scanning = index < length;
    while scanning {
        let space = match byte_get(view, index) { Option::Some { value: byte } => byte == 32u8, Option::None {} => false, };
        index = if space { index + 1usize } else { index };
        scanning = space && index < length;
        scanning
    }
    index
}

@id("loop.fill")
fn fill(count: usize) -> Vec<i64>
    requires count <= 8usize
    ensures vec_len<i64>(result) == count
{
    let mut values = vec_with_capacity<i64>(count);
    let mut index = 0usize;
    while index < count {
        values = vec_push<i64>(values, 0);
        index = index + 1usize;
        index < count
    }
    values
}

@id("loop.past")
fn past(limit: usize) -> usize
    ensures result == limit
{
    let mut index = 0usize;
    while index < limit {
        index = index + 2usize;
        index < limit
    }
    index
}

@id("loop.range")
fn range(count: usize) -> usize
    ensures result <= count
{
    let mut hits = 0usize;
    for index in 0usize..count {
        hits = if index % 2usize == 0usize { hits + 1usize } else { hits };
    }
    hits
}

@id("loop.stop")
fn stop(limit: usize, at: usize) -> usize
    ensures result <= limit
{
    let mut index = 0usize;
    while index < limit {
        if index == at { break; }
        index = index + 1usize;
        if index == 3usize { continue; }
        index < limit
    }
    index
}

@id("loop.short")
fn short(limit: usize, at: usize) -> usize
    ensures result == limit
{
    let mut index = 0usize;
    while index < limit {
        if index == at { break; }
        index = index + 1usize;
        index < limit
    }
    index
}

@id("loop.find")
fn find(limit: i64, at: i64) -> i64
    requires limit >= 0
    ensures result >= -1 && result < limit
{
    let mut index = 0;
    while index < limit {
        if index == at { return index; }
        index = index + 1;
        index < limit
    }
    -1
}

@id("loop.over")
fn over(limit: i64, at: i64) -> i64
    requires limit >= 0
    ensures result < limit
{
    let mut index = 0;
    while index < limit {
        if index == at { return limit; }
        index = index + 1;
        index < limit
    }
    -1
}

@id("loop.main")
fn main() -> i64 {
    0
}
"#;

#[test]
fn paths_find_what_holds_at_a_while_head() {
    let fixture = Fixture::new("verdict-loops");
    fs::write(fixture.root.join("loop.spx"), LOOPS).unwrap();
    let output = cli(
        &fixture.root,
        &["check", "loop.spx", "--contract-verdict", "--json"],
    );
    let value: Value = serde_json::from_str(stdout(&output).trim()).unwrap();
    let status = |function: &str| {
        value["clauses"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["function"] == function && row["phase"] == "ensures")
            .unwrap()["status"]
            .clone()
    };
    for function in [
        "loop.scan",
        "loop.fill",
        "loop.range",
        "loop.stop",
        "loop.find",
    ] {
        assert_eq!(status(function), "proved_statically", "{function}: {value}");
    }
    for function in ["loop.past", "loop.short", "loop.over"] {
        assert_ne!(status(function), "proved_statically", "{function}: {value}");
    }
}

const HELD: &str = r#"module held.file;

@id("held.range")
record Range {
    @id("held.range.lo")
    lo: i64,
    @id("held.range.hi")
    hi: i64,
}
    requires lo <= hi

@id("held.main")
fn main() -> i64 {
    let range = Range { lo: 1, hi: 2 };
    range.hi - range.lo - 1
}
"#;

#[test]
fn a_main_that_returns_speaks_for_a_record_invariant() {
    let fixture = Fixture::new("verdict-held");
    fs::write(fixture.root.join("held.spx"), HELD).unwrap();
    let output = cli(
        &fixture.root,
        &["check", "held.spx", "--contract-verdict", "--json"],
    );
    let value: Value = serde_json::from_str(stdout(&output).trim()).unwrap();
    let clause = &value["clauses"][0];
    assert_eq!(clause["phase"], "invariant", "{value}");
    assert_eq!(clause["status"], "run_time", "{value}");
    assert_eq!(clause["evidence"], "held when main ran", "{value}");
}

// Compare both projections byte for byte. Only the exit policy may change.
fn proof_policy(fixture: &Fixture, options: &[&str], expected: &str, default_code: i32) -> Value {
    let compare = |json: bool| {
        let mut args = vec!["check", ".", "--contract-verdict"];
        args.extend_from_slice(options);
        if json {
            args.push("--json");
        }
        let ordinary = cli(&fixture.root, &args);
        assert_eq!(ordinary.status.code(), Some(default_code), "{ordinary:?}");
        assert!(ordinary.stderr.is_empty(), "{ordinary:?}");
        args.push("--require-proof");
        let strict = cli(&fixture.root, &args);
        let code = if expected == "proved" { 0 } else { 1 };
        assert_eq!(strict.status.code(), Some(code), "{strict:?}");
        assert_eq!(strict.stderr, ordinary.stderr);
        assert_eq!(strict.stdout, ordinary.stdout);
        ordinary
    };
    let human = compare(false);
    assert!(stdout(&human).starts_with(&format!("contract verdict: {expected}\n")));
    let report: Value = serde_json::from_slice(&compare(true).stdout).unwrap();
    assert_eq!(report["schema"], "semaprax.project-contract-verdict.v1");
    assert_eq!(report["verdict"], expected, "{report}");
    report
}

#[test]
fn require_proof_needs_a_verified_lock_even_when_every_clause_is_proved() {
    let core = CORE.replace(
        "    requires left >= 0\n    ensures result == left + right\n",
        "    requires left == left\n",
    );
    let fixture = project("strict-lock", &core, TESTS);
    let path = fixture.root.join("semaprax.lock");
    let missing = proof_policy(&fixture, &[], "incomplete", 1);
    assert_eq!(missing["counts"]["proved_statically"], 1);
    assert_eq!(missing["lock"], "skipped");
    assert!(!path.exists());

    lock(&fixture);
    let bytes = fs::read(&path).unwrap();
    let proved = proof_policy(&fixture, &[], "proved", 0);
    assert_eq!(proved["lock"], "verified");
    assert_eq!(proved["clauses"], missing["clauses"]);
    proof_policy(&fixture, &["--include-dependencies"], "proved", 0);

    fs::write(
        fixture.root.join("src/tests.spx"),
        TESTS.replace("add(19, 23) - 42", "add(1, 2) - 3"),
    )
    .unwrap();
    let failed = proof_policy(&fixture, &[], "failed", 1);
    assert_eq!(failed["lock"], "mismatch");
    assert_eq!(fs::read(path).unwrap(), bytes);
}

#[test]
fn require_proof_rejects_empty_sampled_and_unobserved_project_contracts() {
    let empty = CORE.replace(
        "    requires left >= 0\n    ensures result == left + right\n",
        "",
    );
    let idle = extended("idle", "requires value == 123456789");
    for (core, expected, code) in [
        (empty.as_str(), "no_contracts", 0),
        (CORE, "not_proved", 0),
        (idle.as_str(), "incomplete", 1),
    ] {
        let fixture = project("strict-clauses", core, TESTS);
        lock(&fixture);
        let report = proof_policy(&fixture, &[], expected, code);
        assert_eq!(report["lock"], "verified");
    }
}

#[test]
fn require_proof_keeps_dependency_proofs_and_project_counterexamples() {
    let tests = TESTS.replace("add(19, 23) - 42", "add(0 - 1, 1)");
    let fixture = project("strict-dependency", CORE, &tests);
    fs::write(
        fixture.root.join("semaprax.toml"),
        format!("{MANIFEST}\n[dependencies]\nstd.core = \"=0.1.0\"\n"),
    )
    .unwrap();
    let app = APP
        .replace(
            "module aff.app;",
            "module aff.app;\nuse function @id(\"std.core.ordering.equal\") from std.core as ordering_equal;",
        )
        .replace("add(19, 23)", "add(19, 23) + ordering_equal()");
    fs::write(fixture.root.join("src/app.spx"), app).unwrap();
    lock(&fixture);
    let report = proof_policy(&fixture, &["--include-dependencies"], "counterexample", 1);
    let rows = statuses(&report);
    assert!(rows.iter().any(|(id, _, status)| {
        id == "std.core.ordering.equal" && status == "proved_statically"
    }));
    assert!(rows
        .iter()
        .any(|(id, _, status)| id == "aff.add" && status == "counterexample"));
}

#[test]
fn sampled_vector_suggestions_check_and_replay_the_same_postcondition() {
    // The sample0 function name must survive introduction of the first owner.
    let source = r#"module witness.file;

@id("witness.empty")
fn sample0(values: own Vec<i64>) -> i64
    ensures result == 0
{
    if values.len() == 0usize { 1 } else { 0 }
}

@id("witness.nul")
fn nul(paths: borrow Vec<string>) -> i64
    ensures result == 0
{
    let bad = exists p in paths: str_contains(p, str"a\u{0}b");
    if bad { 1 } else { 0 }
}

@id("witness.unicode")
fn unicode(paths: borrow Vec<string>) -> i64
    ensures result == 0
{
    let bad = exists p in paths: str_contains(p, str"日本");
    if bad { 1 } else { 0 }
}

@id("witness.scalar")
fn same(x: i64) -> i64
    ensures result > x
{
    x
}

@id("witness.view")
fn width(text: borrow str) -> i64
    ensures result < 2
{
    str_len_bytes(text)
}

@id("witness.main")
fn main() -> i64
"#;
    let fixture = Fixture::new("verdict-replay");
    let file = fixture.root.join("witness.spx");
    fs::write(&file, format!("{source}{{ 0 }}\n")).unwrap();
    let output = cli(
        &fixture.root,
        &["check", "witness.spx", "--contract-verdict", "--json"],
    );
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["verdict"], "counterexample", "{report}");
    let evidence = |id: &str| {
        let row = report["clauses"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["function"] == id && row["phase"] == "ensures")
            .unwrap();
        assert_eq!(row["status"], "counterexample", "{row}");
        row["evidence"].as_str().unwrap()
    };

    // The unsupported borrowed view still carries evidence, without a call.
    assert_eq!(
        evidence("witness.view"),
        r#"property sample with text = "é""#
    );
    for (id, arguments, owner) in [
        ("witness.empty", "values = []", ": Vec<i64> = []"),
        (
            "witness.nul",
            r#"paths = ["a\u0000b"]"#,
            r#": Vec<string> = ["a\u{0}b"]"#,
        ),
        (
            "witness.unicode",
            r#"paths = ["日本"]"#,
            r#": Vec<string> = ["日本"]"#,
        ),
        ("witness.scalar", "x = 0", ""),
    ] {
        let text = evidence(id);
        let prefix = format!("property sample with {arguments}; to reproduce, call `");
        let call = text
            .strip_prefix(&prefix)
            .and_then(|call| call.strip_suffix('`'))
            .unwrap_or_else(|| panic!("{id}: {text}"));
        let body = if owner.is_empty() {
            assert_eq!(call, "same(0)");
            format!("{{ {call} }}")
        } else {
            assert!(call.contains(owner), "{text}");
            call.to_owned()
        };
        // Use the actual suggested block as main's body, without fixing up
        // declarations, arguments or escapes before the compiler sees it.
        fs::write(&file, format!("{source}{body}\n")).unwrap();
        let checked = cli(&fixture.root, &["check", "witness.spx"]);
        assert!(checked.status.success(), "{text}: {checked:?}");
        let ran = cli(&fixture.root, &["run", "witness.spx"]);
        assert!(!ran.status.success(), "{text}: {ran:?}");
        let actual = stderr(&ran);
        let owner = format!(" in {id}");
        assert!(
            actual
                .lines()
                .any(|line| line.starts_with("  contract: ensures ") && line.ends_with(&owner)),
            "{text}: {actual}"
        );
    }
}
