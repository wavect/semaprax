//! `test --affected-by` runs the named cases that can reach a declaration.

use crate::cli_fixture::{cli, replace_exactly_once, Fixture};
use crate::standalone_cli::{stderr, stdout};
use serde_json::Value;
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

@id("aff.pair")
record Pair {
    @id("aff.pair.left")
    left: i64,
}

@id("aff.bounded")
record Bounded {
    @id("aff.bounded.value")
    value: i64,
}
    requires small(value)

@id("aff.counter")
class Counter {
    @id("aff.counter.value")
    value: i64,

    @id("aff.counter.get")
    fn get(self: Counter) -> i64
{
        self.value
    }
}

@id("aff.limit")
fn LIMIT() -> i64
{
    3
}

@id("aff.add")
fn add(left: i64, right: i64) -> i64
{
    left + right
}

@id("aff.sum")
fn sum(value: i64) -> i64
{
    add(value, LIMIT())
}

@id("aff.first")
fn first(value: i64) -> i64
{
    let pair = Pair { left: value };
    pair.left
}

@id("aff.positive")
fn positive(value: i64) -> bool
{
    value > 0
}

@id("aff.guarded")
fn guarded(value: i64) -> i64
    requires positive(value)
{
    value
}

@id("aff.double")
fn double(value: i32) -> i32
{
    value * 2i32
}

@id("aff.apply")
fn apply(value: i32) -> i32
{
    let callback: fn(i32) -> i32 = double;
    callback(value)
}

@id("aff.unused")
fn unused(value: i64) -> i64
{
    value
}

@id("aff.identity")
fn identity<T>(value: T) -> T
{
    value
}

@id("aff.generic")
fn generic(value: i64) -> i64
{
    identity<i64>(value)
}

@id("aff.count")
fn count(value: i64) -> i64
{
    let counter = Counter { value: value };
    counter.get()
}

@id("aff.small")
fn small(value: i64) -> bool
{
    value < 100
}

@id("aff.make")
fn make(value: i64) -> i64
{
    let item = Bounded { value: value };
    item.value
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
use function @id("aff.sum") from aff.core as sum;
use function @id("aff.first") from aff.core as first;
use function @id("aff.guarded") from aff.core as guarded;
use function @id("aff.generic") from aff.core as generic;
use function @id("aff.count") from aff.core as count;
use function @id("aff.make") from aff.core as make;
use function @id("aff.apply") from aff.core as apply;

@id("aff.tests.test_add")
fn test_add() -> i64
{
    add(1, 2) - 3
}

@id("aff.tests.test_apply")
fn test_apply() -> i64
{
    if apply(2i32) == 4i32 { 0 } else { 1 }
}

@id("aff.tests.test_first")
fn test_first() -> i64
{
    first(5) - 5
}

@id("aff.tests.test_guarded")
fn test_guarded() -> i64
{
    guarded(1) - 1
}

@id("aff.tests.test_sum")
fn test_sum() -> i64
{
    sum(1) - 4
}

@id("aff.tests.test_generic")
fn test_generic() -> i64
{
    generic(3) - 3
}

@id("aff.tests.test_count")
fn test_count() -> i64
{
    count(3) - 3
}

@id("aff.tests.test_make")
fn test_make() -> i64
{
    make(3) - 3
}

@id("aff.tests.main")
fn main() -> i64
{
    test_add() + test_apply() + test_first() + test_guarded() + test_sum() + test_generic() + test_count() + test_make()
}
"#;

fn project(label: &str) -> Fixture {
    let fixture = Fixture::new(label);
    fs::create_dir(fixture.root.join("src")).unwrap();
    for (path, text) in [
        ("semaprax.toml", MANIFEST),
        ("src/core.spx", CORE),
        ("src/app.spx", APP),
        ("src/tests.spx", TESTS),
    ] {
        fs::write(fixture.root.join(path), text).unwrap();
    }
    fixture
}

/// The `--lines` rows and the stderr count of one successful request.
fn affected(fixture: &Fixture, ids: &[&str]) -> (Vec<String>, String) {
    let mut arguments = vec!["test"];
    for id in ids {
        arguments.extend(["--affected-by", id]);
    }
    let output = cli(&fixture.root, &arguments);
    assert!(output.status.success(), "{ids:?}: {output:?}");
    let mut rows: Vec<String> = stdout(&output).lines().map(str::to_owned).collect();
    rows.sort();
    (rows, stderr(&output).to_owned())
}

#[test]
fn affected_by_follows_calls_types_constants_contracts_and_function_values() {
    let fixture = project("affected");
    for (ids, cases) in [
        // Direct and transitive callers in another module.
        (&["aff.add"][..], &["test_add", "test_sum"][..]),
        (&["aff.limit"], &["test_sum"]),
        (&["aff.positive"], &["test_guarded"]),
        (&["aff.double"], &["test_apply"]),
        (&["aff.pair"], &["test_first"]),
        (&["aff.pair.left"], &["test_first"]),
        (&["aff.tests.test_add"], &["test_add"]),
        (&["aff.double", "aff.limit"], &["test_apply", "test_sum"]),
        // A class, its method and a generic function.
        (&["aff.counter"], &["test_count"]),
        (&["aff.counter.get"], &["test_count"]),
        (&["aff.identity"], &["test_generic"]),
        // A record invariant: the record and the function its clause calls.
        (&["aff.bounded"], &["test_make"]),
        (&["aff.small"], &["test_make"]),
        (&["aff.unused"], &[]),
    ] {
        let (rows, note) = affected(&fixture, ids);
        let expected: Vec<String> = cases
            .iter()
            .map(|case| format!("PASS aff.tests.{case}"))
            .collect();
        assert_eq!(rows, expected, "{ids:?}");
        assert_eq!(
            note,
            format!(
                "affected: {} of 8 test cases selected, {} left out\n",
                cases.len(),
                8 - cases.len()
            ),
            "{ids:?}"
        );
    }
}

#[test]
fn affected_by_keeps_the_summary_and_json_shapes() {
    let fixture = project("affected-shapes");
    let run = |flags: &[&str]| {
        let output = cli(&fixture.root, &[&["test"][..], flags].concat());
        assert!(output.status.success(), "{flags:?}: {output:?}");
        stdout(&output).to_owned()
    };
    assert_eq!(
        run(&["--affected-by", "aff.add", "--summary"]),
        "selected 2 passed 0 failed\n"
    );
    let selected: Value =
        serde_json::from_str(&run(&["--affected-by", "aff.add", "--json"])).unwrap();
    let explicit: Value = serde_json::from_str(&run(&[
        "--case",
        "aff.tests.test_add",
        "--case",
        "aff.tests.test_sum",
        "--json",
    ]))
    .unwrap();
    assert_eq!(selected, explicit);
    let none: Value =
        serde_json::from_str(&run(&["--affected-by", "aff.unused", "--json"])).unwrap();
    assert_eq!(none["mode"], "selected");
    assert_eq!(none["selected"], 0);
    assert_eq!(none["passed"], true);
}

#[test]
fn affected_by_runs_the_whole_suite_when_the_entry_reaches_the_target() {
    let fixture = project("affected-entry");
    let path = fixture.root.join("src/tests.spx");
    let source = replace_exactly_once(TESTS, "test_add() + ", "add(0, 0) + ");
    fs::write(&path, source).unwrap();
    let output = cli(
        &fixture.root,
        &["test", "--affected-by", "aff.add", "--summary"],
    );
    assert!(output.status.success(), "{output:?}");
    assert_eq!(stdout(&output), "suite 9 passed 0 failed 0 skipped\n");
    assert_eq!(
        stderr(&output),
        "affected: the whole suite runs and 0 test cases are left out: \
         the suite entry reaches it outside the named cases\n"
    );
}

#[test]
fn affected_by_an_unknown_id_names_the_nearest_one() {
    let fixture = project("affected-unknown");
    let output = cli(&fixture.root, &["test", "--affected-by", "aff.ad"]);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    let error = stderr(&output);
    assert!(error.contains("SPX-F117"), "{error}");
    assert!(error.contains("nearest stable ID is `aff.add`"), "{error}");
    let both = cli(
        &fixture.root,
        &["test", "--affected-by", "aff.add", "--case", "aff.add"],
    );
    assert_eq!(both.status.code(), Some(2), "{both:?}");
}

/// A law is a case with its own identity: one in an ordinary module that holds,
/// one in the test module that does not.
#[test]
fn laws_are_listed_selected_and_followed_like_cases() {
    let fixture = project("affected-laws");
    let guard = "    requires 0 <= left && left <= 9 && 0 <= right && right <= 9\n";
    let law = |id: &str, name: &str, proposition: &str| {
        format!(
            "\n@id(\"{id}\")\nlaw {name}(left: i64, right: i64)\n{guard}{{\n    {proposition}\n}}\n"
        )
    };
    let holds = law(
        "aff.add.commutes",
        "add_commutes",
        "add(left, right) == add(right, left)",
    );
    let fails = law("aff.tests.keeps", "keeps", "add(left, right) == left");
    fs::write(fixture.root.join("src/core.spx"), format!("{CORE}{holds}")).unwrap();
    fs::write(
        fixture.root.join("src/tests.spx"),
        format!("{TESTS}{fails}"),
    )
    .unwrap();
    let run = |flags: &[&str], code: i32| {
        let output = cli(&fixture.root, &[&["test"][..], flags].concat());
        assert_eq!(output.status.code(), Some(code), "{flags:?}: {output:?}");
        (stdout(&output).to_owned(), stderr(&output).to_owned())
    };

    let list: Value = serde_json::from_str(&run(&["--list", "--json"], 0).0).unwrap();
    assert_eq!(list["available"], 10);
    let rows = list["cases"].as_array().unwrap();
    assert_eq!(rows.len(), 10);
    assert_eq!(
        rows[0],
        serde_json::json!({"stable_id":"aff.add.commutes","name":"add_commutes","kind":"law"})
    );
    assert_eq!(rows[1]["stable_id"], "aff.tests.keeps");
    assert!(rows[2].get("kind").is_none());

    let failure =
        "FAIL aff.tests.keeps `add(left, right) == left` is false for left = 1, right = 1\n";
    let both = ["--case", "aff.tests.keeps", "--case", "aff.add.commutes"];
    let lines = run(&[&both[..], &["--lines"]].concat(), 1).0;
    assert_eq!(lines, format!("PASS aff.add.commutes\n{failure}"));
    let one: Value =
        serde_json::from_str(&run(&["--case", "aff.add.commutes", "--json"], 0).0).unwrap();
    let outcome = &one["cases"][0]["outcome"];
    assert_eq!(outcome["kind"], "law_held");
    assert_eq!(outcome["held"], 64);
    // The guard names 0 and 9, and values beside them meet it.
    assert!(
        outcome["held_at_constants"].as_u64() >= Some(4),
        "{outcome}"
    );
    // The selected law has the decision that the whole suite prints (#3072).
    let whole = run(&[], 1).0;
    let proved = whole.contains("law aff.add.commutes proved (");
    assert!(
        proved || whole.contains("law aff.add.commutes held on"),
        "{whole}"
    );
    assert_eq!(
        outcome["decision"],
        if proved { "proved" } else { "undecided" }
    );
    assert_eq!(one["passed"], true);
    let brief: Value =
        serde_json::from_str(&run(&[&both[..], &["--json", "--brief"]].concat(), 1).0).unwrap();
    assert_eq!(brief["failures"][0]["index"], 1);
    assert_eq!(brief["failures"][0]["kind"], "law_failed");

    let label = if proved { "PROVED" } else { "UNDECIDED" };
    let failed = failure.replacen("FAIL ", "REFUTED ", 1);
    let compact = run(&[&both[..], &["--decisions"]].concat(), 1).0;
    assert_eq!(compact, format!("{label} aff.add.commutes\n{failed}"));
    let full = run(&[&both[..], &["--json"]].concat(), 1).0;
    assert!(compact.len() < full.len());
    let affected = run(&["--affected-by", "aff.add", "--decisions"], 1).0;
    assert_eq!(
        affected,
        format!("{compact}PASS aff.tests.test_add\nPASS aff.tests.test_sum\n")
    );
    let (_, refusal) = run(&["--list", "--decisions"], 2);
    assert!(refusal.contains("--decisions"));
    let (_, refusal) = run(&["--case", "aff.add.commutes", "--decisions", "--json"], 2);
    assert!(refusal.contains("--decisions"));

    let (lines, note) = run(&["--affected-by", "aff.add"], 1);
    assert_eq!(
        lines,
        format!(
            "PASS aff.add.commutes\n{failure}PASS aff.tests.test_add\nPASS aff.tests.test_sum\n"
        )
    );
    assert_eq!(note, "affected: 4 of 10 test cases selected, 6 left out\n");
    let (lines, _) = run(&["--affected-by", "aff.double"], 0);
    assert_eq!(lines, "PASS aff.tests.test_apply\n");
    let (lines, _) = run(&["--affected-by", "aff.add.commutes", "--summary"], 0);
    assert_eq!(lines, "selected 1 passed 0 failed\n");
}

#[test]
fn affected_laws_keep_the_proof_and_reject_whole_suite_flags() {
    let fixture = project("affected-law-decision");
    let law = r#"
@id("aff.add.zero")
law add_zero(a: i64)
    requires 0 <= a && a <= 9
{
    add(a, 0) == a
}
"#;
    fs::write(fixture.root.join("src/core.spx"), format!("{CORE}{law}")).unwrap();
    let decision = |selector| {
        let output = cli(&fixture.root, &["test", selector, "aff.add.zero", "--json"]);
        assert!(output.status.success(), "{output:?}");
        let report: Value = serde_json::from_str(stdout(&output)).unwrap();
        assert_eq!(report["selected"], 1);
        report["cases"][0]["outcome"].clone()
    };
    let direct = decision("--case");
    assert_eq!(direct["decision"], "proved", "{direct}");
    assert_eq!(decision("--affected-by"), direct);
    let refused = cli(
        &fixture.root,
        &["test", "--affected-by", "aff.add.zero", "--fail-undecided"],
    );
    assert_eq!(refused.status.code(), Some(2), "{refused:?}");
    assert!(stderr(&refused).contains("--affected-by"));
    assert!(stdout(&refused).is_empty());
}

#[test]
fn a_selected_proof_cannot_reach_another_law_with_the_same_id() {
    use semaprax::project::{with_authenticated_project, ProjectExecutionOptions};
    let fixture = project("local-law-proof");
    let law = r#"
@id("aff.same")
law same(a: i64)
{
    add(a, 0) == a
}
"#;
    fs::write(fixture.root.join("src/core.spx"), format!("{CORE}{law}")).unwrap();
    let unrelated = semaprax::parse(
        "module other; @id(\"aff.same\") law same(a: i64) { a == a }",
        "other.spx",
    )
    .unwrap();
    let independent = || {
        let samples = semaprax::properties::sample_laws(&unrelated, &[]);
        assert_eq!(samples[0].decision(), "undecided");
    };
    with_authenticated_project(&fixture.root.join("semaprax.toml"), |snapshot| {
        let options = ProjectExecutionOptions::default();
        let ids = ["aff.same".to_owned()];
        let (report, _) =
            snapshot.select_test_cases_with_laws(&ids, None, &options, |_, laws| {
                assert_eq!(laws.len(), 1);
                laws[0].prove("body_paths");
                independent();
            })?;
        let report: Value = serde_json::from_str(&report).unwrap();
        assert_eq!(report["cases"][0]["outcome"]["decision"], "proved");
        independent();
        let (plain, _) = snapshot.select_test_cases(&ids, None, &options)?;
        let plain: Value = serde_json::from_str(&plain).unwrap();
        assert_eq!(plain["cases"][0]["outcome"]["decision"], "undecided");
        Ok(())
    })
    .unwrap();
}

#[test]
fn compact_decisions_keep_the_complete_report_byte_boundary() {
    let fixture = project("selected-decision-boundary");
    let mut source = TESTS.to_owned();
    for index in 0..24 {
        source.push_str(&format!(
            "\n@id(\"aff.tests.extra{index}\")\nfn test_extra{index}() -> i64\n{{\n    add(0, 0)\n}}\n"
        ));
    }
    fs::write(fixture.root.join("src/tests.spx"), source).unwrap();
    let run = |flags: &[&str]| {
        cli(
            &fixture.root,
            &[&["test", "--affected-by", "aff.add"][..], flags].concat(),
        )
    };
    let full = run(&["--json"]);
    assert!(full.status.success(), "{full:?}");
    // The byte ledger charges every rendered string, including the
    // individual fields, rows and undigested payload. Count these from
    // the independent JSON run. All cases here return an integer.
    let mut payload: Value = serde_json::from_slice(&full.stdout).unwrap();
    let digest = payload
        .as_object_mut()
        .unwrap()
        .remove("payload_digest")
        .unwrap();
    let mut size = full.stdout.len() - 1 + payload.to_string().len() + digest.to_string().len();
    for field in ["project_revision", "module", "main"] {
        size += payload[field].to_string().len();
    }
    for case in payload["cases"].as_array().unwrap() {
        assert_eq!(case["outcome"]["kind"], "returned");
        size += case.to_string().len()
            + case["stable_id"].to_string().len()
            + case["name"].to_string().len()
            + case["outcome"].to_string().len()
            + case["outcome"]["value"].to_string().len();
    }
    assert!(full.stdout.len() > 2048);
    let exact = run(&["--decisions", "--max-bytes", &size.to_string()]);
    assert!(exact.status.success(), "{exact:?}");
    assert_eq!(stdout(&exact).lines().count(), 26);
    assert!(exact.stdout.len() < full.stdout.len());
    let short = run(&["--decisions", "--max-bytes", &(size - 1).to_string()]);
    assert_eq!(short.status.code(), Some(1), "{short:?}");
    assert!(short.stdout.is_empty());
    assert!(stderr(&short).contains("SPX-F104"));
}
