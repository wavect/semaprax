use std::path::Path;
use std::process::Command;

use semaprax::properties::{self, PropertyTestOptions};
use serde_json::Value;
use sha2::{Digest as _, Sha256};

#[path = "support/temp_dir.rs"]
mod temp_dir;
#[path = "support/temp_source.rs"]
mod temp_source;

fn generate_value(source_path: &Path, options: &PropertyTestOptions) -> Value {
    let report = properties::generate(source_path, options).unwrap();
    serde_json::from_str(&report).unwrap()
}

fn function_entry<'a>(report: &'a Value, name: &str) -> &'a Value {
    report["functions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["name"] == name)
        .unwrap_or_else(|| panic!("missing function entry {name}"))
}

#[test]
fn meaning_example_is_deterministic_and_discharges() {
    let source_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/meaning.spx");
    let options = PropertyTestOptions::default();
    let first = properties::generate(&source_path, &options).unwrap();
    let second = properties::generate(&source_path, &options).unwrap();
    assert_eq!(first, second, "repeated generation must be byte-identical");

    let report: Value = serde_json::from_str(&first).unwrap();
    assert_eq!(report["schema"], "semaprax.property-tests.v1");
    assert_eq!(
        report["seed"],
        properties::DEFAULT_SEED.to_string(),
        "the default seed must be serialized as a decimal string"
    );

    let source_bytes = std::fs::read(&source_path).unwrap();
    let mut hasher = Sha256::new();
    hasher.update(b"semaprax.property-tests.source.v1\0");
    hasher.update((source_bytes.len() as u64).to_le_bytes());
    hasher.update(&source_bytes);
    let expected_digest = format!(
        "sha256:{:x}",
        semaprax::digest_hex::LowerHex(hasher.finalize())
    );
    assert_eq!(report["source"]["sha256"], expected_digest.as_str());
    assert!(
        report["source"]["revision"]
            .as_str()
            .unwrap()
            .starts_with("sha256:"),
        "the bound graph revision must be a digest string"
    );
    assert_eq!(report["limits"]["max_cases"], 64);
    assert_eq!(report["limits"]["max_functions"], 64);
    assert_eq!(report["limits"]["max_bytes"], 65536);
    assert_eq!(report["truncation"]["truncated"], false);
    assert_eq!(report["truncation"]["reasons"], serde_json::json!([]));
    assert_eq!(
        report["nonclaims"],
        serde_json::json!([
            "no_symbolic_execution_or_smt",
            "no_static_contract_discharge",
            "no_counterexample_minimization",
            "no_statistical_coverage_guarantee",
            "not_a_test_runner",
            "no_target_execution",
        ])
    );

    let summary = &report["summary"];
    let analyzed = summary["functions_analyzed"].as_u64().unwrap();
    let deferred = summary["functions_deferred"].as_u64().unwrap();
    assert_eq!(summary["functions_total"], analyzed + deferred);
    assert_eq!(
        report["budget"]["used_functions"],
        report["functions"].as_array().unwrap().len()
    );
    assert!(analyzed >= 2, "add and main must both be analyzed");

    let add = function_entry(&report, "add");
    assert_eq!(add["outcome"], "analyzed");
    assert_eq!(
        add["signature"],
        serde_json::json!({
            "params": [
                {"name": "left", "type": "i64"},
                {"name": "right", "type": "i64"},
            ],
            "result": "i64",
        })
    );
    assert_eq!(
        add["requires"],
        serde_json::json!([
            {"index": 0, "text": "left >= 0"},
            {"index": 1, "text": "right >= 0"},
        ])
    );
    assert_eq!(
        add["ensures"],
        serde_json::json!([
            {"index": 0, "text": "result == left + right"},
        ])
    );
    assert!(add["filtered_cases"].as_u64().unwrap() > 0);
    assert!(add["discharged_cases"].as_u64().unwrap() > 0);
    assert_eq!(add["counterexample"], Value::Null);

    let main = function_entry(&report, "main");
    assert_eq!(main["outcome"], "analyzed");
    assert_eq!(
        main["discharged_cases"], main["cases_attempted"],
        "main must discharge every generated case"
    );
}

#[test]
fn ensures_violation_reports_exact_counterexample_and_stops() {
    let source = r#"
module test.probe;

@id("probe.bad")
fn bad(x: i64) -> i64
    ensures result == x + 1
{ x }

@id("app.main")
fn main() -> i64 { 0 }
"#;
    let path = temp_source::write_temp(source);
    let report = generate_value(&path, &PropertyTestOptions::default());
    assert_eq!(report["summary"]["functions_with_counterexamples"], 1);
    let bad = function_entry(&report, "bad");
    assert_eq!(bad["cases_attempted"], 1);
    assert_eq!(
        bad["counterexample"],
        serde_json::json!({
            "index": 0,
            "text": "result == x + 1",
            "arguments": [{"name": "x", "value": "0"}],
            "result": "0",
        })
    );
}

#[test]
fn runtime_failures_report_closed_reasons() {
    let source = r#"
module test.probe;

@id("probe.divide")
fn divide(left: i64, right: i64) -> i64 { left / right }

@id("probe.remainder")
fn remainder(left: i64, right: i64) -> i64 { left % right }

@id("probe.negate")
fn negate(value: i64) -> i64 { -value }

@id("app.main")
fn main() -> i64 { 0 }
"#;
    let path = temp_source::write_temp(source);
    let report = generate_value(&path, &PropertyTestOptions::default());
    for name in ["divide", "remainder", "negate"] {
        let entry = function_entry(&report, name);
        assert!(
            entry["runtime_failures"].as_u64().unwrap() > 0,
            "{name} must observe at least one runtime failure"
        );
        assert_eq!(entry["counterexample"], Value::Null);
    }
    assert!(function_entry(&report, "divide")["runtime_reasons"]
        .as_array()
        .unwrap()
        .iter()
        .any(|reason| reason == "division_by_zero"));
    assert!(function_entry(&report, "remainder")["runtime_reasons"]
        .as_array()
        .unwrap()
        .iter()
        .any(|reason| reason == "remainder_by_zero"));
    assert!(function_entry(&report, "negate")["runtime_reasons"]
        .as_array()
        .unwrap()
        .iter()
        .any(|reason| reason == "negation_overflow"));
}

#[test]
fn unsupported_shapes_defer_with_closed_reasons() {
    let source = r#"
module test.probe;

permit { clock.read }

record Pair {
    left: i64,
    right: bool,
}

record Nested { pair: Pair, }
record Nine { a: i64, b: i64, c: i64, d: i64, e: i64, f: i64, g: i64, h: i64, i: i64, }

variant Choice {
    None,
    Number { value: i64, },
}

@id("probe.generic")
fn generic<T>(value: T) -> T { value }

@id("probe.effectful")
fn effectful(value: i64) -> i64
    uses { clock.read }
{ value + 1 }

@id("probe.paired")
fn paired(value: Pair) -> i64 { value.left }

@id("probe.nested")
fn nested(value: Nested) -> i64 { value.pair.left }

@id("probe.nine")
fn nine(value: Nine) -> i64 { value.a }

@id("probe.constructs")
fn constructs(value: i64) -> i64 {
    let pair = Pair { left: value, right: true };
    pair.left
}

@id("probe.maybe")
fn maybe(flag: bool) -> Result<i64, bool> {
    if flag {
        Result<i64, bool>::Ok { value: 7 }
    } else {
        Result<i64, bool>::Err { error: false }
    }
}

@id("probe.branching")
fn branching(value: i64, flag: bool) -> i64 {
    let choice = if flag {
        Choice::None {}
    } else {
        Choice::Number { value: value }
    };
    match choice {
        Choice::None {} => 0,
        Choice::Number { value: number } => number,
    }
}

@id("app.main")
fn main() -> i64 { 0 }
"#;
    let path = temp_source::write_temp(source);
    let report = generate_value(&path, &PropertyTestOptions::default());
    let expected: &[(&str, &str)] = &[
        ("generic", "generic_function"),
        ("effectful", "declared_effects"),
        ("nine", "unsupported_parameter_type"),
        ("constructs", "record_construction"),
    ];
    // A `Result` result and a variant `match` are evaluated by the reference
    // interpreter since #3013; `property_tests_v1/carriers.rs` covers them.
    for name in ["paired", "nested", "maybe", "branching"] {
        assert_eq!(
            function_entry(&report, name)["outcome"],
            "analyzed",
            "{name}"
        );
    }
    assert!(
        function_entry(&report, "nested")["cases_attempted"]
            .as_u64()
            .is_some_and(|count| count > 0),
        "nested records must exercise the sampler"
    );
    for (name, reason) in expected {
        let entry = function_entry(&report, name);
        assert_eq!(entry["outcome"], "deferred", "{name}");
        assert_eq!(entry["reason"], *reason, "{name}");
    }
    assert_eq!(
        report["summary"]["functions_deferred"],
        expected.len(),
        "every unsupported shape must defer"
    );
}

#[test]
fn function_budget_truncates_with_stable_order() {
    let source = r#"
module test.probe;

@id("probe.first")
fn first(value: i64) -> i64 { value }

@id("probe.second")
fn second(value: i64) -> i64 { value }

@id("probe.third")
fn third(value: i64) -> i64 { value }

@id("app.main")
fn main() -> i64 { 0 }
"#;
    let path = temp_source::write_temp(source);
    let options = PropertyTestOptions::new(4, 2, 64 * 1024, 7).unwrap();
    let report = generate_value(&path, &options);
    assert_eq!(options.max_cases, 4);
    assert_eq!(report["budget"]["used_functions"], 2);
    assert_eq!(report["truncation"]["omitted_functions"], 2);
    assert_eq!(report["truncation"]["truncated"], true);
    assert_eq!(
        report["truncation"]["reasons"],
        serde_json::json!(["function_budget"])
    );
    let names: Vec<&str> = report["functions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, vec!["first", "second"]);

    let limited_cases = generate_value(
        &path,
        &PropertyTestOptions::new(1, 64, 64 * 1024, 7).unwrap(),
    );
    for entry in limited_cases["functions"].as_array().unwrap() {
        if entry["outcome"] == "analyzed" {
            assert_eq!(entry["cases_attempted"], 1);
        }
    }
}

#[test]
fn byte_budget_truncates_prefix_without_invalid_json() {
    let source = r#"
module test.probe;

@id("probe.first")
fn first(value: i64) -> i64
    requires value >= 0
{ value }

@id("probe.second")
fn second(value: i64) -> i64
    requires value >= 0
{ value }

@id("probe.third")
fn third(value: i64) -> i64
    requires value >= 0
{ value }

@id("app.main")
fn main() -> i64 { 0 }
"#;
    let path = temp_source::write_temp(source);
    let options = PropertyTestOptions::new(8, 16, 2048, 11).unwrap();
    let report_text = properties::generate(&path, &options).unwrap();
    let report: Value = serde_json::from_str(&report_text)
        .unwrap_or_else(|error| panic!("truncated output must stay valid JSON: {error}"));
    assert_eq!(report["truncation"]["truncated"], true);
    let reasons = report["truncation"]["reasons"].as_array().unwrap();
    assert!(
        reasons.iter().any(|reason| reason == "byte_budget"),
        "byte budget exhaustion must be reported"
    );
    assert_eq!(
        report["truncation"]["omitted_functions"],
        4 - report["functions"].as_array().unwrap().len()
    );
}

#[test]
fn seeds_change_sampled_cases_deterministically() {
    let source = r#"
module test.probe;

@id("probe.positive")
fn positive(value: i64) -> i64
    requires value > 0
{ value }

@id("app.main")
fn main() -> i64 { 0 }
"#;
    let path = temp_source::write_temp(source);
    let baseline = properties::generate(
        &path,
        &PropertyTestOptions::new(64, 8, 64 * 1024, 1000).unwrap(),
    )
    .unwrap();
    let repeat = properties::generate(
        &path,
        &PropertyTestOptions::new(64, 8, 64 * 1024, 1000).unwrap(),
    )
    .unwrap();
    assert_eq!(baseline, repeat, "same seed must reproduce exact bytes");
    let other = properties::generate(
        &path,
        &PropertyTestOptions::new(64, 8, 64 * 1024, 1001).unwrap(),
    )
    .unwrap();
    assert_ne!(baseline, other, "different seeds must sample differently");
}

#[test]
fn cli_rejects_unknown_options_and_missing_paths() {
    let cli = |arguments: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_semaprax"))
            .args(arguments)
            .output()
            .unwrap()
    };
    let missing = cli(&["properties"]);
    assert_eq!(missing.status.code(), Some(2));
    let unknown = cli(&["properties", "examples/meaning.spx", "--wat", "1"]);
    assert_eq!(unknown.status.code(), Some(2));
    let duplicate = cli(&[
        "properties",
        "examples/meaning.spx",
        "--max-cases",
        "2",
        "--max-cases",
        "3",
    ]);
    assert_eq!(duplicate.status.code(), Some(2));
    let noncanonical = cli(&["properties", "examples/meaning.spx", "--max-cases", "02"]);
    assert_eq!(noncanonical.status.code(), Some(2));
}

fn witness_fixture(declaration: &str, probes: usize) -> Value {
    let source = format!("module probe;\n@id(\"probe.target\")\nfn target{declaration}\n@id(\"app.main\") fn main() -> i64 {{ 0 }}\n");
    let path = temp_source::write_temp(&source);
    let run = || properties::reduce_counterexample(&path, "probe.target", 42, 16, probes).unwrap();
    let raw = run();
    assert_eq!(raw, run());
    let report: Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(report["schema"], "semaprax.property-witness.v1");
    assert_eq!(report["authority"], "none");
    let observation = &report["observation"];
    if observation["outcome"] == "counterexample" {
        let v1 = generate_value(&path, &PropertyTestOptions::new(16, 1, 65536, 42).unwrap());
        let target = function_entry(&v1, "target");
        let bad = &target["counterexample"];
        assert_eq!(observation["original"]["arguments"], bad["arguments"]);
        assert_eq!(observation["original"]["result"], bad["result"]);
        assert_eq!(observation["ensures_index"], bad["index"]);
    }
    observation.clone()
}

#[test]
fn witness_reduces_boundaries_and_retains_first_failed_clause() {
    for (declaration, original, reduced) in [
        (
            "(x: i64) -> i64 ensures result == x { if x > 100 { x - 1 } else { x } }",
            "9223372036854775807",
            "101",
        ),
        (
            "(x: i64) -> i64 requires x < -100 ensures result == 0 { x }",
            "-9223372036854775808",
            "-101",
        ),
        (
            "(x: i32) -> i32 requires x > 10i32 ensures result == 0i32 { x }",
            "2147483647i32",
            "11i32",
        ),
        (
            "(x: u8) -> u8 requires x > 10u8 ensures result == 0u8 { x }",
            "255u8",
            "11u8",
        ),
        (
            "(x: bool) -> bool ensures result != x { x }",
            "true",
            "false",
        ),
    ] {
        let obs = witness_fixture(declaration, 256);
        assert_eq!(obs["original"]["arguments"][0]["value"], original, "{obs}");
        assert_eq!(obs["reduced"]["arguments"][0]["value"], reduced, "{obs}");
        assert_eq!(obs["stop"], "pass_complete");
    }
    // Smaller values either trap in the body or would fail an earlier clause.
    let obs = witness_fixture(
        "(x: i64) -> i64 ensures x != 0 ensures result != 0 { 100 / x }",
        256,
    );
    assert_eq!(obs["ensures_index"], 1);
    assert_eq!(obs["reduced"]["arguments"][0]["value"], "-101");
    let obs = witness_fixture(
        "(x: i64) -> i64 ensures x <= 3 || x > 100 ensures x <= 3 { x }",
        256,
    );
    assert_eq!(obs["ensures_index"], 1);
    assert_eq!(obs["reduced"]["arguments"][0]["value"], "101");
}

#[test]
fn witness_budgets_admission_and_source_binding() {
    let fixture = "(x: i64) -> i64 requires x > 5 ensures result == 0 { x }";
    for cap in [0, 1] {
        let obs = witness_fixture(fixture, cap);
        assert_eq!(obs["probes"], cap);
        assert_eq!(obs["stop"], "probe_budget");
        if cap == 0 {
            assert_eq!(obs["original"], obs["reduced"]);
        }
    }
    assert_eq!(
        // All numeric vectors are sampled. Owned text vectors remain deferred.
        witness_fixture("(x: borrow Vec<u8>) -> bool ensures result { true }", 1)["outcome"],
        "no_counterexample_observed"
    );
    assert_eq!(
        witness_fixture("(x: own Vec<string>) -> bool ensures result { true }", 1)["outcome"],
        "deferred"
    );
    assert_eq!(
        witness_fixture("(x: i64) -> i64 ensures result == x { x }", 1)["outcome"],
        "no_counterexample_observed"
    );
    let src = "module probe;\n@id(\"app.main\") fn main() -> i64 { 0 }\n";
    let path = temp_source::write_temp(src);
    let run = |id, cap| properties::reduce_counterexample(&path, id, 42, 16, cap);
    for err in [run("missing", 1), run("app.main", 4097)] {
        assert_eq!(err.unwrap_err()[0].code, "SPX-P101");
    }
    let before = run("app.main", 0).unwrap();
    std::fs::write(&path, format!("{src}\n")).unwrap();
    assert_ne!(before, run("app.main", 0).unwrap());
}

#[test]
fn witness_nested_callee_ensures_matches_interpreter_and_preserves_legacy() {
    let source = r#"module probe;
@id("probe.inner") fn inner(x: i64) -> i64 ensures result == 0 { x + 1 }
@id("probe.target") fn target() -> i64 ensures result == 1 { inner(0) }
@id("app.main") fn main() -> i64 { 0 }
"#;
    let path = temp_source::write_temp(source);
    let old = generate_value(&path, &PropertyTestOptions::new(3, 10, 65536, 42).unwrap());
    let target = function_entry(&old, "target");
    assert_eq!(target["discharged_cases"], 3);
    assert_eq!(target["runtime_failures"], 0);
    let raw = properties::reduce_counterexample(&path, "probe.target", 42, 3, 32).unwrap();
    assert_eq!(
        raw,
        properties::reduce_counterexample(&path, "probe.target", 42, 3, 32).unwrap()
    );
    let report: Value = serde_json::from_str(&raw).unwrap();
    let observation = &report["observation"];
    assert_eq!(observation["outcome"], "no_counterexample_observed");
    assert_eq!(observation["runtime"], 3);
    assert_eq!(observation["passed"], 0);
    assert_eq!(
        observation["first_callee_failure"],
        serde_json::json!({
            "callee_id":"probe.inner", "ensures_index":0, "case_index":0
        })
    );
    let runtime = semaprax::interpreter::interpret(
        &path,
        "probe.target",
        &[],
        &semaprax::interpreter::InterpreterOptions::default(),
    )
    .unwrap();
    let envelope: Value = serde_json::from_str(&runtime.envelope).unwrap();
    assert!(!runtime.returned);
    assert_eq!(
        envelope["payload"]["outcome"]["status"]["domain_id"],
        "semaprax.contract.v1"
    );
    assert_eq!(envelope["payload"]["outcome"]["status"]["code"], 2);
}

#[test]
fn witness_nested_failure_is_sticky_and_never_accepted_as_reduction() {
    let source = r#"module probe;
@id("probe.inner") fn inner() -> i64 ensures false ensures false { 1 }
@id("probe.target") fn target(x: i64) -> i64 requires x >= 0 ensures result == 0 {
    if x == 1 { inner() } else { x }
}
@id("app.main") fn main() -> i64 { 0 }
"#;
    let path = temp_source::write_temp(source);
    let raw = properties::reduce_counterexample(&path, "probe.target", 42, 8, 128).unwrap();
    let report: Value = serde_json::from_str(&raw).unwrap();
    let obs = &report["observation"];
    assert_eq!(obs["outcome"], "counterexample");
    assert_eq!(obs["case_index"], 3);
    assert_eq!(
        obs["first_callee_failure"],
        serde_json::json!({
            "callee_id":"probe.inner", "ensures_index":0, "case_index":1
        })
    );
    assert_eq!(obs["reduced"]["arguments"][0]["value"], "2");
}

#[test]
fn witness_nested_short_circuit_does_not_invent_failure() {
    let source = r#"module probe;
@id("probe.inner") fn inner() -> bool ensures false { true }
@id("probe.target") fn target() -> bool ensures result == true { true || inner() }
@id("app.main") fn main() -> i64 { 0 }
"#;
    let path = temp_source::write_temp(source);
    let raw = properties::reduce_counterexample(&path, "probe.target", 42, 2, 0).unwrap();
    let report: Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(report["observation"]["passed"], 2);
    assert!(report["observation"].get("first_callee_failure").is_none());
}

#[test]
fn witness_nested_guards_and_call_limits_do_not_manufacture_a_clause() {
    for inner in [
        "requires false ensures false { 1 }",
        "ensures false { 9223372036854775807 + x }",
        "ensures (result + 9223372036854775807) == 0 ensures false { x }",
        "ensures inner(x) == result { x }",
    ] {
        let path = temp_source::write_temp(&format!(
            r#"module probe;
@id("probe.inner") fn inner(x:i64)->i64 {inner}
@id("probe.target") fn target()->i64 ensures false {{ inner(1) }}
@id("app.main") fn main()->i64 {{ 0 }}
"#
        ));
        let raw = properties::reduce_counterexample(&path, "probe.target", 42, 1, 1).unwrap();
        let report: Value = serde_json::from_str(&raw).unwrap();
        let observation = &report["observation"];
        assert_eq!(observation["runtime"], 1, "{inner}: {observation}");
        assert_eq!(observation["passed"], 0);
        assert!(observation.get("first_callee_failure").is_none());
    }
}

#[test]
fn witness_nested_probe_does_not_pollute_observed_search_failures() {
    // The first generated boolean is true. Only the attempted reduction
    // executes the failing callee, so this is not a search runtime failure.
    let path = temp_source::write_temp(
        r#"module probe;
@id("probe.inner") fn inner()->i64 ensures false { 1 }
@id("probe.target") fn target(x:bool)->i64 ensures result == 0 { if x { 1 } else { inner() } }
@id("app.main") fn main()->i64 { 0 }
"#,
    );
    let raw = properties::reduce_counterexample(&path, "probe.target", 42, 1, 1).unwrap();
    let report: Value = serde_json::from_str(&raw).unwrap();
    let obs = &report["observation"];
    assert_eq!(obs["outcome"], "counterexample");
    assert_eq!(obs["probes"], 1);
    assert_eq!(obs["accepted"], 0);
    assert_eq!(obs["original"], obs["reduced"]);
    assert!(obs.get("first_callee_failure").is_none());
}

#[test]
fn targeted_witness_ranges_and_hostile_domains() {
    use properties::{reduce_targeted, TargetedMode, TargetedOptions, WitnessRange};
    let source = "module probe; @id(\"probe.target\") fn target(x: i64) -> i64 ensures result == 0 { x } @id(\"app.main\") fn main() -> i64 { 0 }";
    let path = temp_source::write_temp(source);
    let range = WitnessRange {
        parameter: "x".into(),
        min: 100,
        max: 102,
    };
    let run = || {
        reduce_targeted(
            &path,
            "probe.target",
            TargetedOptions {
                seed: 42,
                max_cases: 16,
                max_probes: 256,
                ranges: std::slice::from_ref(&range),
                mode: TargetedMode::Range,
                coupled: false,
            },
        )
        .unwrap()
    };
    let raw = run();
    assert_eq!(raw, run());
    let report: Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(report["schema"], "semaprax.property-witness-targeted.v1");
    assert_eq!(
        report["observation"]["original"]["arguments"][0]["value"],
        "100"
    );
    assert_eq!(
        report["observation"]["reduced"]["arguments"][0]["value"],
        "100"
    );
    assert_eq!(report["attempted"], 1);
    for invalid in [
        WitnessRange {
            parameter: "x".into(),
            min: 3,
            max: 2,
        },
        WitnessRange {
            parameter: "missing".into(),
            min: 0,
            max: 1,
        },
    ] {
        assert!(reduce_targeted(
            &path,
            "probe.target",
            TargetedOptions {
                seed: 0,
                max_cases: 4,
                max_probes: 4,
                ranges: &[invalid],
                mode: TargetedMode::Range,
                coupled: false
            }
        )
        .is_err());
    }
    assert!(reduce_targeted(
        &path,
        "probe.target",
        TargetedOptions {
            seed: 0,
            max_cases: 4,
            max_probes: 4,
            ranges: &[range.clone(), range],
            mode: TargetedMode::Product,
            coupled: false
        }
    )
    .is_err());
    let extreme = WitnessRange {
        parameter: "x".into(),
        min: i64::MIN,
        max: i64::MAX,
    };
    assert!(reduce_targeted(
        &path,
        "probe.target",
        TargetedOptions {
            seed: 0,
            max_cases: 4,
            max_probes: 4,
            ranges: std::slice::from_ref(&extreme),
            mode: TargetedMode::Range,
            coupled: false
        }
    )
    .is_ok());
    assert!(reduce_targeted(
        &path,
        "probe.target",
        TargetedOptions {
            seed: 0,
            max_cases: 4,
            max_probes: 4,
            ranges: &[extreme],
            mode: TargetedMode::Product,
            coupled: false
        }
    )
    .is_err());
}

#[test]
fn targeted_witness_product_and_coupled_shrink() {
    use properties::{reduce_targeted, TargetedMode, TargetedOptions, WitnessRange};
    let source = "module probe; @id(\"probe.target\") fn target(a: i64, b: i64) -> i64 requires a == b requires a > 5 ensures result == 0 { a } @id(\"app.main\") fn main() -> i64 { 0 }";
    let path = temp_source::write_temp(source);
    let ranges: Vec<_> = ["a", "b"]
        .iter()
        .map(|name| WitnessRange {
            parameter: (*name).into(),
            min: 6,
            max: 10,
        })
        .collect();
    let make = |coupled| -> Value {
        serde_json::from_str(
            &reduce_targeted(
                &path,
                "probe.target",
                TargetedOptions {
                    seed: 1,
                    max_cases: 25,
                    max_probes: 256,
                    ranges: &ranges,
                    mode: TargetedMode::Product,
                    coupled,
                },
            )
            .unwrap(),
        )
        .unwrap()
    };
    let plain = make(false);
    let paired = make(true);
    assert_eq!(paired["total"], "25");
    assert_eq!(paired["attempted"], 1);
    assert_eq!(paired["truncated"], true);
    assert_eq!(
        plain["observation"]["reduced"]["arguments"][0]["value"],
        "10"
    );
    assert_eq!(
        paired["observation"]["reduced"]["arguments"][0]["value"],
        "6"
    );
    assert_eq!(
        paired["observation"]["reduced"]["arguments"][1]["value"],
        "6"
    );
    assert!(paired["observation"]["probes"].as_u64().unwrap() <= 256);
}

#[test]
fn targeted_witness_product_bool_coverage_and_truncation() {
    use properties::{reduce_targeted, TargetedMode, TargetedOptions};
    let source = "module probe; @id(\"probe.target\") fn target(a: bool, b: bool) -> bool requires a && !b ensures result == true { true } @id(\"app.main\") fn main() -> i64 { 0 }";
    let path = temp_source::write_temp(source);
    let run = |cases| -> Value {
        serde_json::from_str(
            &reduce_targeted(
                &path,
                "probe.target",
                TargetedOptions {
                    seed: 1,
                    max_cases: cases,
                    max_probes: 0,
                    ranges: &[],
                    mode: TargetedMode::Product,
                    coupled: false,
                },
            )
            .unwrap(),
        )
        .unwrap()
    };
    let full = run(4);
    assert_eq!(full["total"], "4");
    assert_eq!(full["attempted"], 4);
    assert_eq!(full["truncated"], false);
    assert_eq!(full["observation"]["passed"], 1);
    assert_eq!(full["observation"]["filtered"], 3);
    assert_eq!(run(3)["observation"]["passed"], 1);
    assert_eq!(run(3)["observation"]["filtered"], 2);
    assert_eq!(run(3)["truncated"], true);
}

#[test]
fn targeted_witness_singleton_extreme_seed_and_probe_cap() {
    use properties::{reduce_targeted, TargetedMode, TargetedOptions, WitnessRange};
    let source = "module probe; @id(\"probe.target\") fn target(x: i64) -> i64 ensures result == 0 { x } @id(\"app.main\") fn main() -> i64 { 0 }";
    let path = temp_source::write_temp(source);
    for (min, max, expected) in [(7, 7, "7"), (i64::MIN, i64::MAX, "-9223372036854775808")] {
        let ranges = [WitnessRange {
            parameter: "x".into(),
            min,
            max,
        }];
        let run = || {
            reduce_targeted(
                &path,
                "probe.target",
                TargetedOptions {
                    seed: 0,
                    max_cases: 4,
                    max_probes: 0,
                    ranges: &ranges,
                    mode: TargetedMode::Range,
                    coupled: true,
                },
            )
            .unwrap()
        };
        let raw = run();
        assert_eq!(raw, run());
        let report: Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(
            report["observation"]["original"]["arguments"][0]["value"],
            expected
        );
        assert_eq!(
            report["observation"]["reduced"],
            report["observation"]["original"]
        );
        assert_eq!(report["observation"]["probes"], 0);
        assert_eq!(report["observation"]["stop"], "probe_budget");
    }
}

#[test]
fn targeted_witness_coupled_rejects_nested_contract_failure() {
    use properties::{reduce_targeted, TargetedMode, TargetedOptions, WitnessRange};
    let source = r#"module probe;
@id("probe.inner") fn inner() -> i64 ensures false { 8 }
@id("probe.target") fn target(a: i64, b: i64) -> i64 requires a == b requires a > 5 ensures result == 0 {
    if a == 8 { inner() } else { a }
}
@id("app.main") fn main() -> i64 { 0 }
"#;
    let path = temp_source::write_temp(source);
    let ranges: Vec<_> = ["a", "b"]
        .iter()
        .map(|name| WitnessRange {
            parameter: (*name).into(),
            min: 6,
            max: 10,
        })
        .collect();
    let raw = reduce_targeted(
        &path,
        "probe.target",
        TargetedOptions {
            seed: 0,
            max_cases: 25,
            max_probes: 256,
            ranges: &ranges,
            mode: TargetedMode::Product,
            coupled: true,
        },
    )
    .unwrap();
    let report: Value = serde_json::from_str(&raw).unwrap();
    let obs = &report["observation"];
    assert_eq!(obs["outcome"], "counterexample");
    assert_ne!(obs["reduced"]["arguments"][0]["value"], "8");
    assert!(obs.get("first_callee_failure").is_none());
}

#[test]
fn targeted_witness_product_rejects_wrong_missing_wide_and_overflow_domains() {
    use properties::{reduce_targeted, TargetedMode, TargetedOptions, WitnessRange};
    let source = "module probe; @id(\"probe.target\") fn target(x: i64, b: bool) -> i64 ensures result == 0 { x } @id(\"app.main\") fn main() -> i64 { 0 }";
    let path = temp_source::write_temp(source);
    let invalid_sets = [
        vec![],
        vec![WitnessRange {
            parameter: "b".into(),
            min: 0,
            max: 1,
        }],
        vec![WitnessRange {
            parameter: "x".into(),
            min: 0,
            max: 256,
        }],
    ];
    for ranges in &invalid_sets {
        assert!(reduce_targeted(
            &path,
            "probe.target",
            TargetedOptions {
                seed: 0,
                max_cases: 4,
                max_probes: 4,
                ranges,
                mode: TargetedMode::Product,
                coupled: false
            }
        )
        .is_err());
    }
    let params = (0..9)
        .map(|i| format!("p{i}: i64"))
        .collect::<Vec<_>>()
        .join(", ");
    let source = format!("module probe; @id(\"probe.target\") fn target({params}) -> i64 ensures result == 0 {{ 0 }} @id(\"app.main\") fn main() -> i64 {{ 0 }}");
    let path = temp_source::write_temp(&source);
    let ranges: Vec<_> = (0..9)
        .map(|i| WitnessRange {
            parameter: format!("p{i}"),
            min: 0,
            max: 255,
        })
        .collect();
    assert!(reduce_targeted(
        &path,
        "probe.target",
        TargetedOptions {
            seed: 0,
            max_cases: 4,
            max_probes: 4,
            ranges: &ranges,
            mode: TargetedMode::Product,
            coupled: false
        }
    )
    .is_err());
}

fn guided_source(declaration: &str) -> temp_source::TempSource {
    temp_source::write_temp(&format!("module probe;\n@id(\"probe.target\")\nfn target{declaration}\n@id(\"app.main\") fn main() -> i64 {{ 0 }}\n"))
}

fn guided_cli(path: &Path, flags: &[&str], status: i32) -> std::process::Output {
    let output = Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .arg("properties")
        .arg(path)
        .args(["--guided", "probe.target"])
        .args(flags)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(status), "{output:?}");
    output
}

fn guided(path: &Path, cases: usize, status: i32) -> Value {
    let flags = ["--max-cases", &cases.to_string(), "--strict"];
    let bytes = guided_cli(path, &flags, status).stdout;
    assert_eq!(bytes.last(), Some(&b'\n'));
    let report: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(report["schema"], "semaprax.property-guided.v1");
    assert_eq!(report["authority"], "none");
    report
}

#[test]
fn guided_intersects_reversed_bounds_and_exclusions_to_find_rare_failure() {
    let path = guided_source(
        "(x: i64, flag: bool, enabled: bool) -> i64
        requires 10000 <= x && 10005 > x
        requires x >= 500 && x != 10002 && 10002 != x && x != 2
        requires !flag && enabled
        ensures result >= 10000
        ensures result != 10003 { x }",
    );
    let v1 = generate_value(&path, &PropertyTestOptions::new(4, 1, 65536, 42).unwrap());
    // Sampling now places integers inside stated bounds. One case
    // passes the remaining guards, but only the guided domain finds 10003.
    let sampled = function_entry(&v1, "target");
    assert_eq!(sampled["filtered_cases"], 3);
    assert_eq!(sampled["discharged_cases"], 1);
    let r = guided(&path, 4, 3);
    assert_eq!(r["mode"], "product");
    assert_eq!(r["total"], "4");
    assert_eq!(r["residual_guards"], 0);
    assert_eq!(
        r["domains"][0],
        serde_json::json!({"parameter":"x","type":"i64","min":"10000","max":"10004","excluded":["10002"],"size":"4"})
    );
    assert_eq!(r["domains"][1]["max"], "false");
    assert_eq!(r["domains"][2]["min"], "true");
    assert_eq!(r["attempted"], 3);
    assert_eq!(r["passed"], 2);
    assert_eq!(r["complete"], false);
    let o = &r["observation"];
    assert_eq!(o["ensures_index"], 1);
    assert_eq!(o["case_index"], 2);
    assert_eq!(o["original"]["result"], "10003");
    assert_eq!(o["original"], o["reduced"]);
}

#[test]
fn guided_product_keeps_residual_guards_and_reports_exact_coverage() {
    let path = guided_source(
        "(x: i64, y: bool) -> i64 requires x >= -2 && x < 2 && x % 2 == 0
        ensures result == x { x }",
    );
    let r = guided(&path, 8, 0);
    assert_eq!(r["total"], "8");
    assert_eq!(r["passed"], 4);
    assert_eq!(r["filtered"], 4);
    assert_eq!(r["residual_guards"], 1);
    assert_eq!(r["complete"], true);
    let path = guided_source(
        "(x: i64) -> i64 requires x < -9223372036854775807 ensures result == x { x }",
    );
    let r = guided(&path, 1, 0);
    assert_eq!(r["total"], "1");
    assert_eq!(r["domains"][0]["max"], i64::MIN.to_string());
}

#[test]
fn guided_empty_intersections_never_widen_or_claim_a_pass() {
    for guard in [
        "x > 9223372036854775807",
        "x >= 4 && x <= 3",
        "x >= 7 && x <= 8 && x != 8 && x != 7",
        "x == 7 && x == 9",
    ] {
        let path = guided_source(&format!(
            "(x: i64) -> i64 requires {guard} ensures result == x {{ x }}"
        ));
        let r = guided(&path, 4, 4);
        assert_eq!(r["mode"], "empty");
        assert_eq!(r["total"], "0");
        assert_eq!(r["attempted"], 0);
        assert_eq!(r["domains"][0]["min"], Value::Null);
        assert_eq!(r["observation"]["outcome"], "empty_domain");
    }
}

#[test]
fn guided_sampler_visits_neighbors_and_mixed_corners_without_overflow() {
    let path = guided_source(
        "(x: i64) -> i64 requires x != 8000 && x != 8001 ensures result != 8002 { x }",
    );
    let r = guided(&path, 4, 3);
    assert_eq!(r["mode"], "sample");
    assert_eq!(r["total"], "18446744073709551614");
    assert_eq!(r["observation"]["case_index"], 3);
    assert_eq!(r["observation"]["original"]["result"], "8002");
    let path = guided_source("(x: i64, y: i64) -> i64 ensures x <= y { x }");
    let r = guided(&path, 3, 3);
    assert_eq!(r["total"], Value::Null);
    assert_eq!(r["domains"][1]["size"], "18446744073709551616");
    assert_eq!(r["observation"]["case_index"], 2);
    assert_eq!(r["observation"]["original"]["result"], i64::MAX.to_string());
    let path = guided_source(
        "(x: i64) -> i64 requires x > 10000 && x <= 10100 && x != 10034 ensures result == x { x }",
    );
    let r = guided(&path, 64, 4);
    assert_eq!(r, guided(&path, 64, 4));
    assert_eq!(r["passed"], 64);
    assert_eq!(r["filtered"], 0);
    assert_eq!(r["complete"], false);
}

#[test]
fn guided_runtime_nested_failures_and_vacuity_stay_inconclusive() {
    let path = guided_source("(x: i64) -> i64 requires x == 0 ensures result == 0 { 1 / x }");
    let r = guided(&path, 1, 4);
    assert_eq!(r["runtime"], 1);
    assert_eq!(r["first_runtime"]["reason"], "division_by_zero");
    let path = temp_source::write_temp(
        r#"module probe;
@id("probe.inner") fn inner(x: i64) -> i64 ensures result == 0 { x + 1 }
@id("probe.target") fn target() -> i64 ensures result == 1 { inner(0) }
@id("app.main") fn main() -> i64 { 0 }
"#,
    );
    let r = guided(&path, 8, 4);
    assert_eq!(r["total"], "1");
    assert_eq!(
        r["observation"]["first_callee_failure"]["callee_id"],
        "probe.inner"
    );
    assert_eq!(r["first_runtime"]["reason"], "callee_ensures_violated");
    let path = guided_source("(x: bool) -> bool { x }");
    assert_eq!(guided(&path, 2, 4)["ensures"], 0);
    let path =
        guided_source("(x: i64) -> i64 requires x == 4 && x % 2 == 1 ensures result == x { x }");
    assert_eq!(guided(&path, 1, 4)["filtered"], 1);
    // `u8` has a domain since #3013; a float has none.
    let path = guided_source("(x: u8) -> u8 ensures result == x { x }");
    assert_eq!(guided(&path, 1, 4)["mode"], "sample");
    let path = guided_source("(x: f64) -> f64 ensures result == x { x }");
    assert_eq!(guided(&path, 1, 4)["mode"], "deferred");
}

#[test]
fn guided_replay_binds_bytes_limits_and_source_before_strict_decision() {
    let path = guided_source("(x: i64) -> i64 requires x > 1000 ensures result == 0 { x }");
    let receipt = path.with_file_name("receipt.json");
    let name = receipt.to_str().unwrap();
    let output = guided_cli(&path, &["--max-probes", "0"], 0);
    let value: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["observation"]["stop"], "probe_budget");
    std::fs::write(&receipt, &output.stdout).unwrap();
    let replay = ["--max-probes", "0", "--strict", "--verify", name];
    assert_eq!(guided_cli(&path, &replay, 3).stdout, output.stdout);
    assert!(guided_cli(&path, &["--verify", name], 1).stdout.is_empty());
    assert!(guided_cli(
        &path,
        &["--verify", name, "--max-probes", "0", "--seed", "0"],
        1
    )
    .stdout
    .is_empty());
    std::fs::write(&receipt, &output.stdout[..output.stdout.len() - 1]).unwrap();
    assert!(guided_cli(&path, &replay, 1).stdout.is_empty());
    std::fs::write(&receipt, &output.stdout).unwrap();
    let changed = format!("{}\n", std::fs::read_to_string(&path).unwrap());
    std::fs::write(&path, &changed).unwrap();
    assert!(guided_cli(&path, &replay, 1).stdout.is_empty());
    assert_eq!(std::fs::read(&receipt).unwrap(), output.stdout);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), changed);
    std::fs::write(&receipt, vec![0; 65537]).unwrap();
    assert!(guided_cli(&path, &replay, 2).stdout.is_empty());
    for flags in [
        ["--max-cases", "0"],
        ["--max-probes", "4097"],
        ["--max-cases", "02"],
        ["--strict", "--strict"],
        ["--max-functions", "1"],
    ] {
        assert!(guided_cli(&path, &flags, 2).stdout.is_empty());
    }
}

#[test]
fn guided_brief_decisions_expand_only_the_exact_full_receipt() {
    for (decl, reason, code) in [
        (
            "(x: i64) -> i64 requires x == 42 ensures result == 0 { x }",
            "counterexample",
            3,
        ),
        (
            "(x: i64) -> i64 requires x == 42 ensures result == 42 { x }",
            "complete",
            0,
        ),
        (
            "(x: i64) -> i64 requires x < 42 requires x > 44 ensures result == 0 { x }",
            "empty_domain",
            4,
        ),
        ("(x: i64) -> i64 ensures result == x { x }", "sampled", 4),
        (
            "(x: i64) -> i64 requires x == 0 ensures result == 1 { 1 / x }",
            "runtime_failure",
            4,
        ),
        (
            "(x: i64) -> i64 requires x == 0 { x }",
            "no_postconditions",
            4,
        ),
    ] {
        let path = guided_source(decl);
        let full = guided_cli(&path, &["--strict"], code).stdout;
        let summary = guided_cli(&path, &["--brief", "--strict"], code).stdout;
        assert!(summary.len() < full.len());
        let brief: Value = serde_json::from_slice(&summary).unwrap();
        let digest = semaprax::audit_capsule::sha256_digest(&full);
        assert_eq!(brief["evidence"], digest);
        assert_eq!(brief["outcome"], reason);
        if code == 3 {
            assert_eq!(brief["clause"], 0);
            assert_eq!(brief["witness"]["arguments"][0]["value"], "42");
        }
        assert_eq!(
            guided_cli(&path, &["--expand", &digest, "--strict"], code).stdout,
            full
        );
        assert!(guided_cli(&path, &["--expand", &digest, "--seed", "12"], 1)
            .stdout
            .is_empty());
    }
}

#[test]
fn guided_brief_never_substitutes_for_full_verification() {
    let path = guided_source("(x: i64) -> i64 requires x == 42 ensures result == 0 { x }");
    let full = guided_cli(&path, &[], 0).stdout;
    let digest = semaprax::audit_capsule::sha256_digest(&full);
    let summary = guided_cli(&path, &["--brief"], 0).stdout;
    let receipt = temp_source::write_temp(std::str::from_utf8(&summary).unwrap());
    assert!(guided_cli(
        &path,
        &["--verify", receipt.to_str().unwrap(), "--brief"],
        1
    )
    .stdout
    .is_empty());
    assert!(guided_cli(&path, &["--brief", "--expand", &digest], 2)
        .stdout
        .is_empty());
    assert!(guided_cli(&path, &["--expand", "bogus"], 2)
        .stdout
        .is_empty());
    assert!(guided_cli(&path, &["--brief", "--brief"], 2)
        .stdout
        .is_empty());
    let changed = format!("{}\n", std::fs::read_to_string(&path).unwrap());
    std::fs::write(&path, changed).unwrap();
    assert!(guided_cli(&path, &["--expand", &digest], 1)
        .stdout
        .is_empty());
}

#[path = "property_tests_v1/carriers.rs"]
mod carriers;
#[path = "property_tests_v1/law_constants.rs"]
mod law_constants;
#[path = "property_tests_v1/laws.rs"]
mod laws;
#[path = "property_tests_v1/measures.rs"]
mod measures;
#[path = "property_tests_v1/mutations.rs"]
mod mutations;

#[path = "property_tests_v1/bool_vectors.rs"]
mod bool_vectors;

#[path = "property_tests_v1/case_timeout.rs"]
mod case_timeout;
